use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ColumnType {
    Int64,
    Float64,
    Money,
    Percent,
    Date,
    Text,
    Badge,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ColumnAlign {
    Left,
    Center,
    Right,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ColumnSchema {
    pub name: String,
    pub label: String,
    pub col_type: ColumnType,
    pub align: ColumnAlign,
    pub sortable: bool,
    pub filterable: bool,
    pub searchable: bool,
    pub visible: bool,
    pub min_width: u16,
    pub default_width: u16,
    pub aggregatable: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FilterOp {
    Eq,
    Neq,
    In,
    Contains,
    Gt,
    Gte,
    Lt,
    Lte,
    Between,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FilterClause {
    pub column: String,
    pub op: FilterOp,
    pub values: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SortSpec {
    pub column: String,
    #[serde(default)]
    pub desc: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueryRequest {
    #[serde(default)]
    pub offset: usize,
    #[serde(default = "default_limit")]
    pub limit: usize,
    #[serde(default)]
    pub cursor: Option<String>,
    #[serde(default)]
    pub search: Option<String>,
    #[serde(default)]
    pub smart_match: bool,
    #[serde(default)]
    pub search_columns: Option<Vec<String>>,
    #[serde(default)]
    pub filters: Vec<FilterClause>,
    #[serde(default)]
    pub sort: Vec<SortSpec>,
    #[serde(default)]
    pub columns: Option<Vec<String>>,
    #[serde(default = "default_true")]
    pub include_totals: bool,
}

fn default_limit() -> usize {
    200
}

fn default_true() -> bool {
    true
}

impl Default for QueryRequest {
    fn default() -> Self {
        Self {
            offset: 0,
            limit: default_limit(),
            cursor: None,
            search: None,
            smart_match: false,
            search_columns: None,
            filters: Vec::new(),
            sort: Vec::new(),
            columns: None,
            include_totals: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum CellValue {
    Null,
    Int(i64),
    Float(f64),
    Text(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TotalsSummary {
    pub count: usize,
    pub sums: HashMap<String, f64>,
    pub computed: HashMap<String, f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueryResponse {
    pub offset: usize,
    pub limit: usize,
    pub total_rows: usize,
    pub filtered_rows: usize,
    pub query_time_us: u64,
    pub columns: Vec<String>,
    pub rows: Vec<Vec<CellValue>>,
    pub totals: Option<TotalsSummary>,
    pub next_cursor: Option<String>,
}

pub const MAX_BLOCK_SIZE: usize = 2_000;
