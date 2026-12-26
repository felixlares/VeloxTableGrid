use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use veloxtablegrid_core::{ColumnAlign, ColumnSchema, ColumnType, SqlTableConfig, VeloxError};

/// Declarative JSON configuration describing how a SQL table/view maps to VeloxTableGrid.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TableConfigFile {
    /// SQL FROM clause (supports table name + optional JOINs)
    pub from_clause: String,
    /// Optional base table name (e.g. "guild_quests") for fast deferred joins & join-free totals
    #[serde(default)]
    pub base_table: Option<String>,
    /// Optional base WHERE condition (e.g. "guild_quests.archived_at IS NULL")
    #[serde(default)]
    pub base_where: Option<String>,
    /// Primary key SQL expression used for COUNT and O(log N) keyset pagination
    pub primary_key: String,
    /// Logical column definitions + their safe allow-listed SQL expressions
    pub columns: Vec<SqlColumnConfig>,
    /// Optional computed ratio totals (e.g. roi_pct = net_gold / gold_bounty * 100)
    #[serde(default)]
    pub computed_totals: Vec<ComputedRatioConfig>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SqlColumnConfig {
    pub name: String,
    /// Safe SQL expression for SELECT / WHERE / ORDER BY (e.g. "kingdoms.name")
    pub sql_expr: String,
    /// Optional safe SQL expression used specifically for ORDER BY (e.g. indexed base-table column
    /// like "guild_quests.status_id" or raw "guild_quests.posted_on" instead of DATE_FORMAT)
    #[serde(default)]
    pub sort_expr: Option<String>,
    /// Optional safe SQL expression used specifically for WHERE filters (e.g. raw indexed column
    /// when `sqlExpr` uses `CAST(...)` or `DATE_FORMAT(...)` for sqlx::Any decoding)
    #[serde(default)]
    pub filter_expr: Option<String>,
    pub label: String,
    pub col_type: ColumnType,
    pub align: ColumnAlign,
    #[serde(default = "default_true")]
    pub sortable: bool,
    #[serde(default = "default_true")]
    pub filterable: bool,
    #[serde(default)]
    pub searchable: bool,
    #[serde(default = "default_true")]
    pub visible: bool,
    #[serde(default = "default_min_width")]
    pub min_width: u16,
    #[serde(default = "default_width")]
    pub default_width: u16,
    /// If true, included in SUM(...) aggregate totals
    #[serde(default)]
    pub aggregatable: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ComputedRatioConfig {
    pub name: String,
    pub numerator: String,
    pub denominator: String,
    #[serde(default = "default_scale")]
    pub scale: f64,
}

fn default_true() -> bool {
    true
}
fn default_min_width() -> u16 {
    60
}
fn default_width() -> u16 {
    120
}
fn default_scale() -> f64 {
    100.0
}

impl TableConfigFile {
    pub fn from_file(path: impl AsRef<Path>) -> Result<Self, VeloxError> {
        let raw = std::fs::read_to_string(path.as_ref())
            .map_err(|e| VeloxError::Backend(format!("failed to read table config: {e}")))?;
        serde_json::from_str(&raw)
            .map_err(|e| VeloxError::Backend(format!("invalid table config JSON: {e}")))
    }

    pub fn to_schema(&self) -> Vec<ColumnSchema> {
        self.columns
            .iter()
            .map(|c| ColumnSchema {
                name: c.name.clone(),
                label: c.label.clone(),
                col_type: c.col_type,
                align: c.align,
                sortable: c.sortable,
                filterable: c.filterable,
                searchable: c.searchable,
                visible: c.visible,
                min_width: c.min_width,
                default_width: c.default_width,
                aggregatable: c.aggregatable,
            })
            .collect()
    }

    pub fn to_sql_table_config(&self) -> SqlTableConfig {
        let mut column_map = HashMap::with_capacity(self.columns.len());
        let mut sort_column_map = HashMap::new();
        let mut filter_column_map = HashMap::new();
        let mut int_columns = HashSet::new();
        let mut searchable_columns = Vec::new();
        let mut sum_columns = Vec::new();

        for c in &self.columns {
            column_map.insert(c.name.clone(), c.sql_expr.clone());
            if matches!(c.col_type, ColumnType::Int64) {
                int_columns.insert(c.name.clone());
            }
            if let Some(sort_expr) = c.sort_expr.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                sort_column_map.insert(c.name.clone(), sort_expr.to_string());
            }
            if let Some(filter_expr) = c.filter_expr.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                filter_column_map.insert(c.name.clone(), filter_expr.to_string());
            }
            if c.searchable {
                searchable_columns.push(c.name.clone());
            }
            if c.aggregatable {
                sum_columns.push(c.name.clone());
            }
        }

        SqlTableConfig {
            from_clause: self.from_clause.clone(),
            base_table: self.base_table.clone(),
            base_where: self.base_where.clone(),
            primary_key_col: self.primary_key.clone(),
            column_map,
            sort_column_map,
            filter_column_map,
            int_columns,
            searchable_columns,
            sum_columns,
        }
    }
}
