use crate::protocol::{CellValue, ColumnSchema, QueryRequest, QueryResponse};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum VeloxError {
    #[error("unknown column: {0}")]
    UnknownColumn(String),
    #[error("invalid filter value for column {column}: {reason}")]
    InvalidFilter { column: String, reason: String },
    #[error("row not found: {0}")]
    RowNotFound(i64),
    #[error("data source error: {0}")]
    Backend(String),
}

/// Universal adapter trait so VeloxTableGrid can sit in front of any database
/// (PostgreSQL, MySQL, ClickHouse, DuckDB, SQLite, or in-memory columnar stores).
pub trait TableDataSource: Send + Sync {
    fn schema(&self) -> &[ColumnSchema];
    fn query(&self, req: &QueryRequest) -> Result<QueryResponse, VeloxError>;
    fn get_row_by_id(&self, id: i64) -> Result<Option<Vec<CellValue>>, VeloxError>;
}
