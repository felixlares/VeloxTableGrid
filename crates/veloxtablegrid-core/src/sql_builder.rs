use crate::datasource::VeloxError;
use crate::protocol::{FilterOp, QueryRequest, MAX_BLOCK_SIZE};
use std::collections::{HashMap, HashSet};

/// Target SQL dialect for parameter placeholders and identifier quoting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SqlDialect {
    Postgres,
    MySql,
    Sqlite,
}

/// Typed SQL parameter value ready to bind to sqlx, tokio-postgres, mysql_async, rusqlite, etc.
#[derive(Debug, Clone, PartialEq)]
pub enum SqlParam {
    Int(i64),
    Float(f64),
    Text(String),
}

/// Safe allow-list mapping from logical grid columns to real SQL expressions.
/// Prevents any SQL injection on dynamic filters, search, or multi-column sort.
#[derive(Debug, Clone)]
pub struct SqlTableConfig {
    pub from_clause: String,
    /// Optional base table name (e.g. "guild_quests") to enable fast Deferred Join
    /// and join-free totals when no joined column is filtered/sorted.
    pub base_table: Option<String>,
    pub base_where: Option<String>,
    pub primary_key_col: String,
    pub column_map: HashMap<String, String>,
    /// Optional override SQL expressions used for ORDER BY (e.g. indexed base-table FK or raw DATE
    /// instead of a joined text column or DATE_FORMAT), enabling fast Deferred Join sorts.
    pub sort_column_map: HashMap<String, String>,
    /// Optional override SQL expressions used for WHERE filters (e.g. raw indexed column when
    /// `sqlExpr` uses `CAST(...)` or `DATE_FORMAT(...)` for sqlx::Any decoding).
    pub filter_column_map: HashMap<String, String>,
    /// Logical column names backed by integer SQL columns (binds SqlParam::Int in Eq/Neq/In)
    pub int_columns: HashSet<String>,
    pub searchable_columns: Vec<String>,
    pub sum_columns: Vec<String>,
}

/// Parameterized SQL statements generated for a single VeloxTableGrid query.
#[derive(Debug, Clone)]
pub struct BuiltSqlQuery {
    pub data_sql: String,
    pub data_params: Vec<SqlParam>,
    pub totals_sql: Option<String>,
    pub totals_params: Vec<SqlParam>,
}

/// Dialect-aware parameterized SQL query builder supporting PostgreSQL, MySQL/MariaDB, and SQLite.
/// Uses keyset/cursor pagination when `req.cursor` is provided for O(log N) deep paging on millions of rows.
pub struct SqlQueryBuilder {
    dialect: SqlDialect,
    config: SqlTableConfig,
}

impl SqlQueryBuilder {
    pub fn new(dialect: SqlDialect, config: SqlTableConfig) -> Self {
        Self { dialect, config }
    }

    fn placeholder(&self, index_1_based: usize) -> String {
        match self.dialect {
            SqlDialect::Postgres => format!("${index_1_based}"),
            SqlDialect::MySql | SqlDialect::Sqlite => "?".to_string(),
        }
    }

    fn like_op(&self) -> &'static str {
        match self.dialect {
            SqlDialect::Postgres => "ILIKE",
            SqlDialect::MySql | SqlDialect::Sqlite => "LIKE",
        }
    }

    fn resolve_col(&self, logical: &str) -> Result<&str, VeloxError> {
        self.config
            .column_map
            .get(logical)
            .map(String::as_str)
            .ok_or_else(|| VeloxError::UnknownColumn(logical.to_string()))
    }

    fn resolve_sort_col(&self, logical: &str) -> Result<&str, VeloxError> {
        if let Some(expr) = self.config.sort_column_map.get(logical) {
            return Ok(expr.as_str());
        }
        self.resolve_col(logical)
    }

    fn resolve_filter_col(&self, logical: &str) -> Result<&str, VeloxError> {
        if let Some(expr) = self.config.filter_column_map.get(logical) {
            return Ok(expr.as_str());
        }
        self.resolve_col(logical)
    }

    fn bind_filter_val(&self, logical_col: &str, raw: &str) -> SqlParam {
        if self.config.int_columns.contains(logical_col) {
            if let Ok(n) = raw.trim().parse::<i64>() {
                return SqlParam::Int(n);
            }
        }
        SqlParam::Text(raw.to_string())
    }

    pub fn build(&self, req: &QueryRequest) -> Result<BuiltSqlQuery, VeloxError> {
        let limit = req.limit.clamp(1, MAX_BLOCK_SIZE) as i64;

        // 1. SELECT projection (only allow-listed columns)
        let select_cols: Vec<String> = match &req.columns {
            Some(cols) if !cols.is_empty() => cols
                .iter()
                .map(|c| Ok(format!("{} AS {}", self.resolve_col(c)?, c)))
                .collect::<Result<_, VeloxError>>()?,
            _ => {
                let mut pairs: Vec<(&String, &String)> = self.config.column_map.iter().collect();
                pairs.sort_by(|a, b| a.0.cmp(b.0));
                pairs
                    .into_iter()
                    .map(|(alias, expr)| format!("{expr} AS {alias}"))
                    .collect()
            }
        };

        // 2. Shared WHERE clauses (base + filters + search)
        let mut where_parts: Vec<String> = Vec::new();
        let mut shared_params: Vec<SqlParam> = Vec::new();

        if let Some(base) = &self.config.base_where {
            if !base.trim().is_empty() {
                where_parts.push(format!("({base})"));
            }
        }

        for f in &req.filters {
            if f.values.is_empty() || (f.values.len() == 1 && f.values[0].is_empty()) {
                continue;
            }
            let expr = self.resolve_filter_col(&f.column)?;
            match f.op {
                FilterOp::Eq => {
                    shared_params.push(self.bind_filter_val(&f.column, &f.values[0]));
                    let ph = self.placeholder(shared_params.len());
                    where_parts.push(format!("{expr} = {ph}"));
                }
                FilterOp::Neq => {
                    shared_params.push(self.bind_filter_val(&f.column, &f.values[0]));
                    let ph = self.placeholder(shared_params.len());
                    where_parts.push(format!("{expr} <> {ph}"));
                }
                FilterOp::In => {
                    let mut phs = Vec::with_capacity(f.values.len());
                    for v in &f.values {
                        shared_params.push(self.bind_filter_val(&f.column, v));
                        phs.push(self.placeholder(shared_params.len()));
                    }
                    where_parts.push(format!("{expr} IN ({})", phs.join(", ")));
                }
                FilterOp::Contains => {
                    shared_params.push(SqlParam::Text(format!("%{}%", f.values[0])));
                    let ph = self.placeholder(shared_params.len());
                    where_parts.push(format!("{expr} {} {ph}", self.like_op()));
                }
                FilterOp::Gt | FilterOp::Gte | FilterOp::Lt | FilterOp::Lte => {
                    let op = match f.op {
                        FilterOp::Gt => ">",
                        FilterOp::Gte => ">=",
                        FilterOp::Lt => "<",
                        FilterOp::Lte => "<=",
                        _ => unreachable!(),
                    };
                    if let Ok(num) = f.values[0].parse::<f64>() {
                        shared_params.push(SqlParam::Float(num));
                    } else {
                        shared_params.push(SqlParam::Text(f.values[0].clone()));
                    }
                    let ph = self.placeholder(shared_params.len());
                    where_parts.push(format!("{expr} {op} {ph}"));
                }
                FilterOp::Between => {
                    if f.values.len() >= 2 {
                        shared_params.push(SqlParam::Text(f.values[0].clone()));
                        let ph1 = self.placeholder(shared_params.len());
                        shared_params.push(SqlParam::Text(f.values[1].clone()));
                        let ph2 = self.placeholder(shared_params.len());
                        where_parts.push(format!("{expr} BETWEEN {ph1} AND {ph2}"));
                    }
                }
            }
        }

        // Global search / smart match
        if let Some(raw) = req.search.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            let search_cols: Vec<&str> = match &req.search_columns {
                Some(cols) if !cols.is_empty() => cols
                    .iter()
                    .map(|c| self.resolve_col(c))
                    .collect::<Result<_, _>>()?,
                _ => self
                    .config
                    .searchable_columns
                    .iter()
                    .filter_map(|c| self.config.column_map.get(c).map(String::as_str))
                    .collect(),
            };

            if !search_cols.is_empty() {
                let tokens: Vec<&str> = if req.smart_match {
                    raw.split_whitespace().collect()
                } else {
                    vec![raw]
                };

                let like = self.like_op();
                for tok in tokens {
                    let mut or_parts = Vec::with_capacity(search_cols.len());
                    for col_expr in &search_cols {
                        shared_params.push(SqlParam::Text(format!("%{tok}%")));
                        let ph = self.placeholder(shared_params.len());
                        or_parts.push(format!("{col_expr} {like} {ph}"));
                    }
                    where_parts.push(format!("({})", or_parts.join(" OR ")));
                }
            }
        }

        let shared_where_sql = if where_parts.is_empty() {
            String::new()
        } else {
            format!(" WHERE {}", where_parts.join(" AND "))
        };

        // 3. Totals SQL (runs without LIMIT/OFFSET/ORDER BY; skips JOINs when base_table is set and no filter/search uses joined cols)
        let uses_only_base_table = self.config.base_table.as_deref().map_or(false, |base| {
            let prefix = format!("{base}.");
            let filters_ok = req.filters.iter().all(|f| {
                self.config
                    .filter_column_map
                    .get(&f.column)
                    .or_else(|| self.config.column_map.get(&f.column))
                    .map_or(false, |expr| expr.starts_with(&prefix))
            });
            let search_ok = req.search.as_deref().map_or(true, |s| s.trim().is_empty());
            let sort_ok = req.sort.iter().all(|s| {
                self.config
                    .sort_column_map
                    .get(&s.column)
                    .or_else(|| self.config.column_map.get(&s.column))
                    .map_or(false, |expr| expr.starts_with(&prefix))
            });
            filters_ok && search_ok && sort_ok
        });

        let (totals_sql, totals_params) = if req.include_totals {
            let totals_from = if uses_only_base_table {
                self.config.base_table.as_deref().unwrap_or(&self.config.from_clause)
            } else {
                &self.config.from_clause
            };
            let mut agg_parts = vec![format!("COUNT({}) AS total_count", self.config.primary_key_col)];
            for sum_col in &self.config.sum_columns {
                if let Some(expr) = self.config.column_map.get(sum_col) {
                    let sum_expr = match self.dialect {
                        SqlDialect::MySql => format!("CAST(COALESCE(SUM({expr}), 0) AS DOUBLE) AS sum_{sum_col}"),
                        SqlDialect::Postgres => format!("CAST(COALESCE(SUM({expr}), 0) AS DOUBLE PRECISION) AS sum_{sum_col}"),
                        SqlDialect::Sqlite => format!("CAST(COALESCE(SUM({expr}), 0) AS REAL) AS sum_{sum_col}"),
                    };
                    agg_parts.push(sum_expr);
                }
            }
            (
                Some(format!(
                    "SELECT {} FROM {}{}",
                    agg_parts.join(", "),
                    totals_from,
                    shared_where_sql
                )),
                shared_params.clone(),
            )
        } else {
            (None, Vec::new())
        };

        // 4. ORDER BY + Keyset Cursor or Deferred Join / OFFSET pagination
        let mut order_parts: Vec<String> = Vec::new();
        let mut primary_desc = true;
        if req.sort.is_empty() {
            order_parts.push(format!("{} DESC", self.config.primary_key_col));
        } else {
            for (i, s) in req.sort.iter().enumerate() {
                let expr = self.resolve_sort_col(&s.column)?;
                let dir = if s.desc { "DESC" } else { "ASC" };
                if i == 0 {
                    primary_desc = s.desc;
                }
                order_parts.push(format!("{expr} {dir}"));
            }
        }

        let mut data_params = shared_params;
        let mut data_where_parts = where_parts;

        // Support optional keyset anchor (anchor_pk + delta_offset) for O(1) random jumps on millions of rows
        let pagination_sql = if let Some(cursor_val) = req.cursor.as_deref().filter(|c| !c.is_empty()) {
            // If cursor has format "<pk>:<delta_offset>", use keyset anchor + tiny offset (<= 9,999)!
            let (pk_str, delta_offset) = match cursor_val.split_once(':') {
                Some((pk, off)) => (pk, off.parse::<i64>().unwrap_or(0)),
                None => (cursor_val, 0),
            };
            if let Ok(id_num) = pk_str.parse::<i64>() {
                data_params.push(SqlParam::Int(id_num));
            } else {
                data_params.push(SqlParam::Text(pk_str.to_string()));
            }
            let ph = self.placeholder(data_params.len());
            let cmp = if delta_offset > 0 {
                if primary_desc { "<=" } else { ">=" }
            } else if primary_desc {
                "<"
            } else {
                ">"
            };
            data_where_parts.push(format!("{} {cmp} {ph}", self.config.primary_key_col));

            data_params.push(SqlParam::Int(limit));
            let lim_ph = self.placeholder(data_params.len());
            if delta_offset > 0 {
                data_params.push(SqlParam::Int(delta_offset));
                let off_ph = self.placeholder(data_params.len());
                format!(" LIMIT {lim_ph} OFFSET {off_ph}")
            } else {
                format!(" LIMIT {lim_ph}")
            }
        } else {
            data_params.push(SqlParam::Int(limit));
            let lim_ph = self.placeholder(data_params.len());
            data_params.push(SqlParam::Int(req.offset as i64));
            let off_ph = self.placeholder(data_params.len());
            format!(" LIMIT {lim_ph} OFFSET {off_ph}")
        };

        let data_where_sql = if data_where_parts.is_empty() {
            String::new()
        } else {
            format!(" WHERE {}", data_where_parts.join(" AND "))
        };

        // Deferred Join: when querying with JOINs on millions of rows, fetch ONLY the page's PKs
        // from base_table first using the B-Tree index, then join the 500 matching rows!
        let data_sql = if uses_only_base_table && self.config.from_clause.to_ascii_uppercase().contains("JOIN") {
            let base = self.config.base_table.as_deref().unwrap();
            let pk_col = &self.config.primary_key_col;
            format!(
                "SELECT {} FROM (SELECT {} AS _vtg_pk FROM {}{} ORDER BY {}{}) AS _vtg_page INNER JOIN {} ON {} = _vtg_page._vtg_pk ORDER BY {}",
                select_cols.join(", "),
                pk_col,
                base,
                data_where_sql,
                order_parts.join(", "),
                pagination_sql,
                self.config.from_clause,
                pk_col,
                order_parts.join(", ")
            )
        } else {
            format!(
                "SELECT {} FROM {}{} ORDER BY {}{}",
                select_cols.join(", "),
                self.config.from_clause,
                data_where_sql,
                order_parts.join(", "),
                pagination_sql
            )
        };

        Ok(BuiltSqlQuery {
            data_sql,
            data_params,
            totals_sql,
            totals_params,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{FilterClause, SortSpec};

    fn sample_config() -> SqlTableConfig {
        let mut column_map = HashMap::new();
        column_map.insert("id".into(), "orders.id".into());
        column_map.insert("customer_name".into(), "customers.name".into());
        column_map.insert("status_code".into(), "orders.status_code".into());
        column_map.insert("price_total".into(), "orders.price_total".into());
        column_map.insert("created_on".into(), "orders.created_on".into());

        SqlTableConfig {
            from_clause: "orders LEFT JOIN customers ON orders.customer_id = customers.id".into(),
            base_table: Some("orders".into()),
            base_where: Some("orders.deleted_at IS NULL".into()),
            primary_key_col: "orders.id".into(),
            column_map,
            sort_column_map: HashMap::new(),
            filter_column_map: HashMap::new(),
            int_columns: HashSet::new(),
            searchable_columns: vec!["id".into(), "customer_name".into()],
            sum_columns: vec!["price_total".into()],
        }
    }

    #[test]
    fn mysql_uses_deferred_join_and_join_free_totals_when_base_only() {
        let builder = SqlQueryBuilder::new(SqlDialect::MySql, sample_config());
        let req = QueryRequest {
            offset: 0,
            limit: 500,
            columns: Some(vec!["id".into(), "customer_name".into(), "price_total".into()]),
            include_totals: true,
            ..QueryRequest::default()
        };

        let built = builder.build(&req).unwrap();
        assert!(built.data_sql.contains("AS _vtg_page INNER JOIN"));
        assert!(built.data_sql.contains("LIMIT ? OFFSET ?"));
        let totals_sql = built.totals_sql.unwrap();
        assert!(totals_sql.contains("FROM orders WHERE"));
        assert!(!totals_sql.contains("LEFT JOIN"));
        assert!(totals_sql.contains("CAST(COALESCE(SUM(orders.price_total), 0) AS DOUBLE)"));
    }

    #[test]
    fn postgres_uses_numbered_placeholders_ilike_and_double_precision() {
        let builder = SqlQueryBuilder::new(SqlDialect::Postgres, sample_config());
        let req = QueryRequest {
            offset: 100,
            limit: 50,
            search: Some("apex nord".into()),
            smart_match: true,
            filters: vec![FilterClause {
                column: "status_code".into(),
                op: FilterOp::In,
                values: vec!["OPN".into(), "WON".into()],
            }],
            columns: Some(vec!["id".into(), "customer_name".into()]),
            include_totals: true,
            ..QueryRequest::default()
        };

        let built = builder.build(&req).unwrap();
        assert!(built.data_sql.contains("ILIKE"));
        assert!(built.data_sql.contains("$1"));
        assert!(built.data_sql.contains("LIMIT $7 OFFSET $8"));
        let totals_sql = built.totals_sql.unwrap();
        assert!(totals_sql.contains("DOUBLE PRECISION"));
    }

    #[test]
    fn sqlite_uses_real_cast_and_keyset_anchor_cursor() {
        let builder = SqlQueryBuilder::new(SqlDialect::Sqlite, sample_config());
        let req = QueryRequest {
            offset: 2_536_107,
            limit: 200,
            cursor: Some("470000:6107".into()),
            columns: Some(vec!["id".into()]),
            include_totals: true,
            ..QueryRequest::default()
        };

        let built = builder.build(&req).unwrap();
        assert!(built.data_sql.contains("orders.id <= ?"));
        assert!(built.data_sql.contains("LIMIT ? OFFSET ?"));
        assert_eq!(
            built.data_params,
            vec![SqlParam::Int(470_000), SqlParam::Int(200), SqlParam::Int(6_107)]
        );
        assert!(built.totals_sql.unwrap().contains("AS REAL"));
    }

    #[test]
    fn keyset_cursor_without_delta_uses_strict_less_than_and_no_offset() {
        let builder = SqlQueryBuilder::new(SqlDialect::MySql, sample_config());
        let req = QueryRequest {
            limit: 100,
            cursor: Some("99500".into()),
            include_totals: false,
            ..QueryRequest::default()
        };

        let built = builder.build(&req).unwrap();
        assert!(built.data_sql.contains("orders.id < ?"));
        assert!(!built.data_sql.contains("OFFSET"));
        assert_eq!(built.data_params, vec![SqlParam::Int(99_500), SqlParam::Int(100)]);
    }

    #[test]
    fn rejects_unknown_columns_to_prevent_sql_injection() {
        let builder = SqlQueryBuilder::new(SqlDialect::Postgres, sample_config());
        let bad_sort = QueryRequest {
            sort: vec![SortSpec {
                column: "id; DROP TABLE orders; --".into(),
                desc: true,
            }],
            ..QueryRequest::default()
        };
        assert!(matches!(builder.build(&bad_sort), Err(VeloxError::UnknownColumn(_))));

        let bad_filter = QueryRequest {
            filters: vec![FilterClause {
                column: "nonexistent_col".into(),
                op: FilterOp::Eq,
                values: vec!["x".into()],
            }],
            ..QueryRequest::default()
        };
        assert!(matches!(builder.build(&bad_filter), Err(VeloxError::UnknownColumn(_))));
    }
}
