use axum::{
    extract::{Path, Query, State},
    http::{header, HeaderMap, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use serde::{Deserialize, Serialize};
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Instant;
use tower_http::{
    compression::CompressionLayer,
    cors::{AllowOrigin, Any, CorsLayer},
};
use tracing::info;
use veloxtablegrid_core::{
    binary::encode_response_binary, ColumnSchema, ColumnarDataset, QueryRequest, TableDataSource,
};
use veloxtablegrid_sqlx::{SqlxDataSource, TableConfigFile};

enum DataBackend {
    Memory(Arc<ColumnarDataset>),
    Sql(Arc<SqlxDataSource>),
}

impl DataBackend {
    fn schema(&self) -> &[ColumnSchema] {
        match self {
            DataBackend::Memory(ds) => ds.schema(),
            DataBackend::Sql(ds) => ds.schema(),
        }
    }

    fn engine_name(&self) -> &'static str {
        match self {
            DataBackend::Memory(_) => "veloxtablegrid-rust-columnar",
            DataBackend::Sql(_) => "veloxtablegrid-rust-sqlx",
        }
    }

    fn total_rows(&self) -> usize {
        match self {
            DataBackend::Memory(ds) => ds.len(),
            DataBackend::Sql(ds) => ds.cached_total_rows(),
        }
    }
}

struct AppState {
    backend: DataBackend,
}

#[derive(Deserialize)]
struct QueryParams {
    format: Option<String>,
}

const PRODUCT_NAME: &str = "VeloxTableGrid";
const PRODUCT_VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct HealthResponse {
    status: &'static str,
    product: &'static str,
    version: &'static str,
    engine: &'static str,
    total_rows: usize,
    columns: usize,
}

/// Loads key=value pairs from `.env` (searching current dir and ancestors).
/// Existing OS/shell environment variables always take priority.
fn load_dotenv() -> Option<std::path::PathBuf> {
    let mut dir = std::env::current_dir().ok()?;
    let env_path = loop {
        let candidate = dir.join(".env");
        if candidate.is_file() {
            break candidate;
        }
        if !dir.pop() {
            return None;
        }
    };

    let content = std::fs::read_to_string(&env_path).ok()?;
    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let line = line.strip_prefix("export ").map(str::trim).unwrap_or(line);
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let key = k.trim();
        if key.is_empty() || std::env::var_os(key).is_some() {
            continue;
        }
        let mut val = v.trim();
        if (val.starts_with('"') && val.ends_with('"') && val.len() >= 2)
            || (val.starts_with('\'') && val.ends_with('\'') && val.len() >= 2)
        {
            val = &val[1..val.len() - 1];
        }
        std::env::set_var(key, val);
    }

    Some(env_path)
}

fn main() {
    let loaded_env = load_dotenv();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("Failed to build Tokio runtime");
    rt.block_on(run_server(loaded_env));
}

async fn run_server(loaded_env: Option<std::path::PathBuf>) {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "veloxtablegrid_server=info,veloxtablegrid_sqlx=info".into()),
        )
        .init();

    if let Some(path) = loaded_env {
        info!("Loaded environment variables from {}", path.display());
    }

    let port: u16 = std::env::var("VTG_PORT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(8088);

    let backend = match (
        std::env::var("DATABASE_URL").ok(),
        std::env::var("VTG_TABLE_CONFIG").ok(),
    ) {
        (Some(db_url), Some(cfg_path)) if !db_url.trim().is_empty() && !cfg_path.trim().is_empty() => {
            let max_conns: u32 = std::env::var("VTG_DB_MAX_CONNECTIONS")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(16);

            info!("Loading VeloxTableGrid SQL table config from: {}", cfg_path);
            let cfg = TableConfigFile::from_file(&cfg_path)
                .expect("Failed to load VTG_TABLE_CONFIG JSON file");
            let sql_ds = SqlxDataSource::connect(&db_url, cfg, max_conns)
                .await
                .expect("Failed to connect to SQL database");
            DataBackend::Sql(Arc::new(sql_ds))
        }
        _ => {
            let row_count: usize = std::env::var("VTG_ROWS")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(1_000_000);

            info!(
                "No DATABASE_URL + VTG_TABLE_CONFIG set; starting in-memory benchmark ({} rows x 17 columns)...",
                row_count
            );
            let t0 = Instant::now();
            let dataset = ColumnarDataset::generate_benchmark(row_count);
            info!(
                "Dataset ready in {:.2} ms ({} rows)",
                t0.elapsed().as_secs_f64() * 1000.0,
                dataset.len()
            );
            DataBackend::Memory(Arc::new(dataset))
        }
    };

    let state = Arc::new(AppState { backend });

    let cors = match std::env::var("VTG_CORS_ORIGINS").ok() {
        Some(raw) if !raw.trim().is_empty() && raw.trim() != "*" => {
            let origins: Vec<HeaderValue> = raw
                .split(',')
                .filter_map(|s| {
                    let trimmed = s.trim();
                    if trimmed.is_empty() {
                        None
                    } else {
                        HeaderValue::from_str(trimmed).ok()
                    }
                })
                .collect();
            info!("CORS restricted to {} configured origin(s)", origins.len());
            CorsLayer::new()
                .allow_origin(AllowOrigin::list(origins))
                .allow_methods(Any)
                .allow_headers(Any)
        }
        _ => CorsLayer::new()
            .allow_origin(Any)
            .allow_methods(Any)
            .allow_headers(Any),
    };

    let app = Router::new()
        .route("/api/v1/health", get(health))
        .route("/api/v1/schema", get(get_schema))
        .route("/api/v1/query", post(query_table))
        .route("/api/v1/row/{id}", get(get_row))
        .layer(CompressionLayer::new())
        .layer(cors)
        .with_state(state);

    let addr = SocketAddr::from(([0, 0, 0, 0], port));
    info!(
        "{} v{} API listening on http://{}",
        PRODUCT_NAME, PRODUCT_VERSION, addr
    );

    let listener = tokio::net::TcpListener::bind(addr).await.unwrap();
    axum::serve(listener, app).await.unwrap();
}

async fn health(State(state): State<Arc<AppState>>) -> Json<HealthResponse> {
    Json(HealthResponse {
        status: "ok",
        product: PRODUCT_NAME,
        version: PRODUCT_VERSION,
        engine: state.backend.engine_name(),
        total_rows: state.backend.total_rows(),
        columns: state.backend.schema().len(),
    })
}

async fn get_schema(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    Json(state.backend.schema().to_vec())
}

async fn query_table(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(params): Query<QueryParams>,
    Json(req): Json<QueryRequest>,
) -> Response {
    let want_binary = params
        .format
        .as_deref()
        .map(|f| f.eq_ignore_ascii_case("binary"))
        .unwrap_or(false)
        || headers
            .get(header::ACCEPT)
            .and_then(|v| v.to_str().ok())
            .map(|s| s.contains("application/octet-stream"))
            .unwrap_or(false);

    let result = match &state.backend {
        DataBackend::Memory(ds) => {
            let ds = Arc::clone(ds);
            tokio::task::spawn_blocking(move || ds.query(&req))
                .await
                .map_err(|e| veloxtablegrid_core::VeloxError::Backend(format!("worker error: {e}")))
                .and_then(|r| r)
        }
        DataBackend::Sql(ds) => ds.query(&req).await,
    };

    match result {
        Ok(resp) => {
            if want_binary {
                let bytes = encode_response_binary(&resp);
                (
                    StatusCode::OK,
                    [
                        (
                            header::CONTENT_TYPE,
                            HeaderValue::from_static("application/octet-stream"),
                        ),
                        (
                            header::HeaderName::from_static("x-query-time-us"),
                            HeaderValue::from(resp.query_time_us),
                        ),
                    ],
                    bytes,
                )
                    .into_response()
            } else {
                Json(resp).into_response()
            }
        }
        Err(err) => (StatusCode::BAD_REQUEST, err.to_string()).into_response(),
    }
}

async fn get_row(State(state): State<Arc<AppState>>, Path(id): Path<i64>) -> Response {
    let result = match &state.backend {
        DataBackend::Memory(ds) => ds.get_row_by_id(id),
        DataBackend::Sql(ds) => ds.get_row_by_id(id).await,
    };

    match result {
        Ok(Some(row)) => Json(serde_json::json!({ "id": id, "row": row })).into_response(),
        Ok(None) => (StatusCode::NOT_FOUND, "row not found").into_response(),
        Err(err) => (StatusCode::INTERNAL_SERVER_ERROR, err.to_string()).into_response(),
    }
}
