use crate::config::{ComputedRatioConfig, TableConfigFile};
use sqlx::any::{AnyPoolOptions, AnyRow};
use sqlx::{AnyPool, Row};
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Instant;
use tracing::info;
use veloxtablegrid_core::{
    CellValue, ColumnSchema, ColumnType, QueryRequest, QueryResponse, SqlDialect, SqlParam,
    SqlQueryBuilder, TotalsSummary, VeloxError, MAX_BLOCK_SIZE,
};

const ANCHOR_STRIDE: usize = 10_000;

/// Production async SQL data source supporting PostgreSQL, MySQL/MariaDB, and SQLite
/// via a single `DATABASE_URL` and declarative JSON table configuration.
pub struct SqlxDataSource {
    pool: AnyPool,
    dialect: SqlDialect,
    schema: Vec<ColumnSchema>,
    col_types: HashMap<String, ColumnType>,
    sum_columns: Vec<String>,
    computed_totals: Vec<ComputedRatioConfig>,
    primary_key_name: String,
    primary_key_expr: String,
    from_clause: String,
    base_table: Option<String>,
    base_where: Option<String>,
    builder: SqlQueryBuilder,
    cached_total_rows: AtomicUsize,
    cached_base_totals: Arc<tokio::sync::RwLock<Option<TotalsSummary>>>,
    cached_filtered_totals: Arc<tokio::sync::RwLock<HashMap<String, TotalsSummary>>>,
    /// Sparse PK anchors every ANCHOR_STRIDE (10,000) rows in DESC order (~2.4 KB for 3M rows).
    /// Turns `OFFSET 2,536,107` into `WHERE id <= anchor AND OFFSET 6,107` (~3ms instead of 1,100ms!).
    pk_anchors_desc: Arc<tokio::sync::RwLock<Vec<i64>>>,
}

impl SqlxDataSource {
    pub async fn connect(
        database_url: &str,
        config: TableConfigFile,
        max_connections: u32,
    ) -> Result<Self, VeloxError> {
        sqlx::any::install_default_drivers();

        let dialect = detect_dialect(database_url)?;
        info!(
            "Connecting VeloxTableGrid SQLx pool (dialect: {:?}, max_connections: {})...",
            dialect, max_connections
        );

        let pool = AnyPoolOptions::new()
            .max_connections(max_connections.max(2))
            .connect(database_url)
            .await
            .map_err(|e| VeloxError::Backend(format!("database connection failed: {e}")))?;

        let schema = config.to_schema();
        let sql_config = config.to_sql_table_config();
        let col_types: HashMap<String, ColumnType> =
            schema.iter().map(|c| (c.name.clone(), c.col_type)).collect();
        let sum_columns = sql_config.sum_columns.clone();

        // Pick logical primary key column name (defaults to "id" or first column)
        let primary_key_name = config
            .columns
            .iter()
            .find(|c| c.sql_expr == config.primary_key || c.name == "id")
            .map(|c| c.name.clone())
            .unwrap_or_else(|| {
                config
                    .columns
                    .first()
                    .map(|c| c.name.clone())
                    .unwrap_or_else(|| "id".to_string())
            });

        let builder = SqlQueryBuilder::new(dialect, sql_config);

        let ds = Self {
            pool,
            dialect,
            schema,
            col_types,
            sum_columns,
            computed_totals: config.computed_totals,
            primary_key_name,
            primary_key_expr: config.primary_key,
            from_clause: config.from_clause,
            base_table: config.base_table,
            base_where: config.base_where,
            builder,
            cached_total_rows: AtomicUsize::new(0),
            cached_base_totals: Arc::new(tokio::sync::RwLock::new(None)),
            cached_filtered_totals: Arc::new(tokio::sync::RwLock::new(HashMap::new())),
            pk_anchors_desc: Arc::new(tokio::sync::RwLock::new(Vec::new())),
        };

        // Prime total_rows counter once on startup, then warm sparse PK anchors & base totals
        // sequentially in ONE background task so they never compete for MySQL disk I/O.
        if let Ok(count) = ds.count_all_rows().await {
            ds.cached_total_rows.store(count, Ordering::Relaxed);
            info!("SQLx table ready: {} total rows", count);
            ds.spawn_background_warmup();
        }

        Ok(ds)
    }

    /// Sequentially builds sparse PK anchors (stride 10,000) and pre-warms unfiltered totals
    /// in a single background task without blocking incoming page requests.
    fn spawn_background_warmup(&self) {
        let pool = self.pool.clone();
        let anchors_lock = Arc::clone(&self.pk_anchors_desc);
        let totals_lock = Arc::clone(&self.cached_base_totals);
        let pk_expr = self.primary_key_expr.clone();
        let from_src = self
            .base_table
            .clone()
            .unwrap_or_else(|| self.from_clause.clone());
        let base_where = self.base_where.clone();
        let sum_columns = self.sum_columns.clone();
        let computed_totals = self.computed_totals.clone();
        let totals_sql = self
            .builder
            .build(&QueryRequest {
                offset: 0,
                limit: 1,
                include_totals: true,
                ..QueryRequest::default()
            })
            .ok()
            .and_then(|b| b.totals_sql);

        tokio::spawn(async move {
            // 1. Build sparse PK anchors first
            let t0 = Instant::now();
            let where_sql = match &base_where {
                Some(w) if !w.trim().is_empty() => format!(" WHERE ({w})"),
                _ => String::new(),
            };
            let anchor_sql = format!(
                "SELECT _pk FROM (SELECT {pk_expr} AS _pk, ROW_NUMBER() OVER (ORDER BY {pk_expr} DESC) AS _rn FROM {from_src}{where_sql}) AS _vtg_a WHERE ((_rn - 1) % {ANCHOR_STRIDE}) = 0 ORDER BY _rn ASC"
            );
            match sqlx::query(&anchor_sql).fetch_all(&pool).await {
                Ok(rows) => {
                    let anchors: Vec<i64> = rows
                        .iter()
                        .filter_map(|r| r.try_get::<i64, _>(0).ok())
                        .collect();
                    let n = anchors.len();
                    *anchors_lock.write().await = anchors;
                    info!(
                        "Built {} sparse PK anchors (stride {}) in {:.2}s — deep random jumps accelerated!",
                        n,
                        ANCHOR_STRIDE,
                        t0.elapsed().as_secs_f64()
                    );
                }
                Err(e) => {
                    info!("Sparse PK anchor build skipped (falling back to OFFSET): {e}");
                }
            }

            // 2. Then pre-warm unfiltered SUM/COUNT totals (never fighting anchor scan)
            if let Some(sql) = totals_sql {
                let t1 = Instant::now();
                match sqlx::query(&sql).fetch_one(&pool).await {
                    Ok(t_row) => {
                        let count = t_row.try_get::<i64, _>(0).unwrap_or(0).max(0) as usize;
                        let mut sums = HashMap::new();
                        for (i, col_name) in sum_columns.iter().enumerate() {
                            let val = extract_f64_lossy(&t_row, i + 1);
                            sums.insert(col_name.clone(), (val * 100.0).round() / 100.0);
                        }
                        let mut computed = HashMap::new();
                        for ratio in &computed_totals {
                            let num = sums.get(&ratio.numerator).copied().unwrap_or(0.0);
                            let den = sums.get(&ratio.denominator).copied().unwrap_or(0.0);
                            let val = if den.abs() > f64::EPSILON {
                                ((num / den) * ratio.scale * 10.0).round() / 10.0
                            } else {
                                0.0
                            };
                            computed.insert(ratio.name.clone(), val);
                        }
                        *totals_lock.write().await = Some(TotalsSummary { count, sums, computed });
                        info!(
                            "Pre-warmed base totals for {} rows in {:.2}s — initial totals cached!",
                            count,
                            t1.elapsed().as_secs_f64()
                        );
                    }
                    Err(e) => {
                        info!("Background base totals pre-warm skipped: {e}");
                    }
                }
            }
        });
    }

    pub fn schema(&self) -> &[ColumnSchema] {
        &self.schema
    }

    pub fn dialect(&self) -> SqlDialect {
        self.dialect
    }

    pub fn cached_total_rows(&self) -> usize {
        self.cached_total_rows.load(Ordering::Relaxed)
    }

    async fn count_all_rows(&self) -> Result<usize, VeloxError> {
        let from_src = self.base_table.as_deref().unwrap_or(&self.from_clause);
        let where_sql = match &self.base_where {
            Some(w) if !w.trim().is_empty() => format!(" WHERE ({w})"),
            _ => String::new(),
        };
        let sql = format!(
            "SELECT COUNT({}) AS total_count FROM {}{}",
            self.primary_key_expr, from_src, where_sql
        );
        let row = sqlx::query(&sql)
            .fetch_one(&self.pool)
            .await
            .map_err(|e| VeloxError::Backend(format!("count query failed: {e}")))?;

        let count: i64 = row.try_get(0).unwrap_or(0);
        Ok(count.max(0) as usize)
    }

    pub async fn query(&self, req: &QueryRequest) -> Result<QueryResponse, VeloxError> {
        let start = Instant::now();
        let limit = req.limit.clamp(1, MAX_BLOCK_SIZE);

        let is_unfiltered =
            req.filters.is_empty() && req.search.as_deref().unwrap_or("").trim().is_empty();
        let is_default_pk_desc = req.sort.is_empty()
            || (req.sort.len() == 1 && req.sort[0].column == self.primary_key_name && req.sort[0].desc);

        // Accelerate deep OFFSET jumps using the sparse PK anchor table (max OFFSET becomes < 10,000!)
        let mut effective_req = req.clone();
        if is_unfiltered
            && is_default_pk_desc
            && effective_req.cursor.is_none()
            && effective_req.offset >= ANCHOR_STRIDE
        {
            let anchors = self.pk_anchors_desc.read().await;
            let anchor_idx = effective_req.offset / ANCHOR_STRIDE;
            if let Some(&anchor_pk) = anchors.get(anchor_idx) {
                let delta_offset = effective_req.offset % ANCHOR_STRIDE;
                effective_req.cursor = Some(format!("{anchor_pk}:{delta_offset}"));
            }
        }

        let built = self.builder.build(&effective_req)?;

        let projected_cols: Vec<String> = match &req.columns {
            Some(cols) if !cols.is_empty() => cols.clone(),
            _ => {
                let mut names: Vec<String> = self.schema.iter().map(|c| c.name.clone()).collect();
                names.sort();
                names
            }
        };

        // Check cached base or filtered totals first; if unfiltered and still warming in background,
        // NEVER launch a duplicate 3M-row SUM scan blocking the rows!
        let totals_cache_key = if req.include_totals && !is_unfiltered {
            built
                .totals_sql
                .as_ref()
                .map(|sql| format!("{sql}|{:?}", built.totals_params))
        } else {
            None
        };

        let cached_totals = if req.include_totals && is_unfiltered {
            self.cached_base_totals.read().await.clone()
        } else if let Some(ref key) = totals_cache_key {
            self.cached_filtered_totals.read().await.get(key).cloned()
        } else {
            None
        };
        let should_run_totals_sql =
            req.include_totals && cached_totals.is_none() && !is_unfiltered;

        // Run data query and optional filtered totals query concurrently!
        let data_fut = async {
            let t_data = Instant::now();
            let mut q = sqlx::query(&built.data_sql);
            for p in &built.data_params {
                q = bind_param(q, p);
            }
            let res = q
                .fetch_all(&self.pool)
                .await
                .map_err(|e| VeloxError::Backend(format!("data query failed: {e}")))?;
            Ok::<(Vec<AnyRow>, f64), VeloxError>((res, t_data.elapsed().as_secs_f64() * 1000.0))
        };

        let totals_fut = async {
            if !should_run_totals_sql {
                return Ok::<(Option<AnyRow>, f64), VeloxError>((None, 0.0));
            }
            if let Some(totals_sql) = &built.totals_sql {
                let t_tot = Instant::now();
                let mut q = sqlx::query(totals_sql);
                for p in &built.totals_params {
                    q = bind_param(q, p);
                }
                let row = q
                    .fetch_one(&self.pool)
                    .await
                    .map_err(|e| VeloxError::Backend(format!("totals query failed: {e}")))?;
                Ok((Some(row), t_tot.elapsed().as_secs_f64() * 1000.0))
            } else {
                Ok((None, 0.0))
            }
        };

        let ((raw_rows, data_ms), (totals_row, totals_ms)) =
            tokio::try_join!(data_fut, totals_fut)?;

        info!(
            "SQL query offset={} limit={} anchor={} | data={:.2}ms totals={:.2}ms rows={}",
            req.offset,
            limit,
            effective_req.cursor.as_deref().unwrap_or("none"),
            data_ms,
            totals_ms,
            raw_rows.len()
        );

        let mut rows: Vec<Vec<CellValue>> = Vec::with_capacity(raw_rows.len());
        let pk_pos = projected_cols
            .iter()
            .position(|c| c == &self.primary_key_name);

        for r in &raw_rows {
            let mut vals = Vec::with_capacity(projected_cols.len());
            for (idx, col_name) in projected_cols.iter().enumerate() {
                let col_type = self
                    .col_types
                    .get(col_name)
                    .copied()
                    .unwrap_or(ColumnType::Text);
                vals.push(extract_cell(r, idx, col_type));
            }
            rows.push(vals);
        }

        let next_cursor = pk_pos.and_then(|pos| {
            rows.last().and_then(|last_row| match &last_row[pos] {
                CellValue::Int(v) => Some(v.to_string()),
                CellValue::Text(s) => Some(s.clone()),
                _ => None,
            })
        });

        let (totals, filtered_rows) = if let Some(cached) = cached_totals {
            let count = cached.count;
            (Some(cached), count)
        } else if let Some(t_row) = totals_row {
            let count = t_row.try_get::<i64, _>(0).unwrap_or(0).max(0) as usize;
            let mut sums = HashMap::new();
            for (i, col_name) in self.sum_columns.iter().enumerate() {
                let val = extract_f64_lossy(&t_row, i + 1);
                sums.insert(col_name.clone(), (val * 100.0).round() / 100.0);
            }

            let mut computed = HashMap::new();
            for ratio in &self.computed_totals {
                let num = sums.get(&ratio.numerator).copied().unwrap_or(0.0);
                let den = sums.get(&ratio.denominator).copied().unwrap_or(0.0);
                let val = if den.abs() > f64::EPSILON {
                    ((num / den) * ratio.scale * 10.0).round() / 10.0
                } else {
                    0.0
                };
                computed.insert(ratio.name.clone(), val);
            }

            let summary = TotalsSummary { count, sums, computed };

            // Cache totals so future page/filter loads are 0ms
            if is_unfiltered {
                self.cached_total_rows.store(count, Ordering::Relaxed);
                *self.cached_base_totals.write().await = Some(summary.clone());
            } else if let Some(key) = totals_cache_key {
                let mut cache = self.cached_filtered_totals.write().await;
                if cache.len() >= 128 {
                    cache.clear();
                }
                cache.insert(key, summary.clone());
            }

            (Some(summary), count)
        } else {
            let fallback_count = self.cached_total_rows.load(Ordering::Relaxed);
            (None, fallback_count)
        };

        let total_rows = self.cached_total_rows.load(Ordering::Relaxed).max(filtered_rows);

        Ok(QueryResponse {
            offset: req.offset,
            limit,
            total_rows,
            filtered_rows,
            query_time_us: start.elapsed().as_micros() as u64,
            columns: projected_cols,
            rows,
            totals,
            next_cursor,
        })
    }

    pub async fn get_row_by_id(&self, id: i64) -> Result<Option<Vec<CellValue>>, VeloxError> {
        let mut req = QueryRequest::default();
        req.limit = 1;
        req.include_totals = false;
        req.columns = Some(self.schema.iter().map(|c| c.name.clone()).collect());
        req.filters.push(veloxtablegrid_core::FilterClause {
            column: self.primary_key_name.clone(),
            op: veloxtablegrid_core::FilterOp::Eq,
            values: vec![id.to_string()],
        });

        let resp = self.query(&req).await?;
        Ok(resp.rows.into_iter().next())
    }
}

fn detect_dialect(url: &str) -> Result<SqlDialect, VeloxError> {
    let lower = url.trim().to_ascii_lowercase();
    if lower.starts_with("postgres://") || lower.starts_with("postgresql://") {
        Ok(SqlDialect::Postgres)
    } else if lower.starts_with("mysql://") || lower.starts_with("mariadb://") {
        Ok(SqlDialect::MySql)
    } else if lower.starts_with("sqlite:") {
        Ok(SqlDialect::Sqlite)
    } else {
        Err(VeloxError::Backend(
            "unsupported DATABASE_URL scheme (expected postgres://, mysql://, or sqlite://)".into(),
        ))
    }
}

fn bind_param<'q>(
    q: sqlx::query::Query<'q, sqlx::Any, sqlx::any::AnyArguments<'q>>,
    param: &'q SqlParam,
) -> sqlx::query::Query<'q, sqlx::Any, sqlx::any::AnyArguments<'q>> {
    match param {
        SqlParam::Int(v) => q.bind(*v),
        SqlParam::Float(v) => q.bind(*v),
        SqlParam::Text(s) => q.bind(s.as_str()),
    }
}

fn extract_f64_lossy(row: &AnyRow, idx: usize) -> f64 {
    if let Ok(Some(v)) = row.try_get::<Option<f64>, _>(idx) {
        return v;
    }
    if let Ok(Some(v)) = row.try_get::<Option<i64>, _>(idx) {
        return v as f64;
    }
    if let Ok(Some(s)) = row.try_get::<Option<String>, _>(idx) {
        return s.parse::<f64>().unwrap_or(0.0);
    }
    0.0
}

fn extract_cell(row: &AnyRow, idx: usize, col_type: ColumnType) -> CellValue {
    match col_type {
        ColumnType::Int64 => {
            if let Ok(opt) = row.try_get::<Option<i64>, _>(idx) {
                return opt.map(CellValue::Int).unwrap_or(CellValue::Null);
            }
            if let Ok(opt) = row.try_get::<Option<i32>, _>(idx) {
                return opt.map(|v| CellValue::Int(v as i64)).unwrap_or(CellValue::Null);
            }
            CellValue::Null
        }
        ColumnType::Float64 | ColumnType::Money | ColumnType::Percent => {
            if let Ok(opt) = row.try_get::<Option<f64>, _>(idx) {
                return opt.map(CellValue::Float).unwrap_or(CellValue::Null);
            }
            if let Ok(opt) = row.try_get::<Option<i64>, _>(idx) {
                return opt.map(|v| CellValue::Float(v as f64)).unwrap_or(CellValue::Null);
            }
            if let Ok(Some(s)) = row.try_get::<Option<String>, _>(idx) {
                return s
                    .parse::<f64>()
                    .map(CellValue::Float)
                    .unwrap_or(CellValue::Text(s));
            }
            CellValue::Null
        }
        ColumnType::Text | ColumnType::Date | ColumnType::Badge => {
            if let Ok(opt) = row.try_get::<Option<String>, _>(idx) {
                return opt.map(CellValue::Text).unwrap_or(CellValue::Null);
            }
            if let Ok(Some(v)) = row.try_get::<Option<i64>, _>(idx) {
                return CellValue::Text(v.to_string());
            }
            CellValue::Null
        }
    }
}
