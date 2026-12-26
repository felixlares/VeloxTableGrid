use crate::protocol::{CellValue, QueryResponse};

/// Compact binary wire format ("VTG1") for ultra-fast transfer between server and Web Worker/WASM.
///
/// Layout (little-endian):
/// - [0..4]   Magic: b"VTG1"
/// - [4..12]  offset: u64
/// - [12..20] total_rows: u64
/// - [20..28] filtered_rows: u64
/// - [28..36] query_time_us: u64
/// - [36..40] row_count: u32
/// - [40..44] col_count: u32
/// - For each column: u16 name_len + utf8 bytes
/// - For each row, for each cell:
///   - tag u8: 0 = Null, 1 = Int64 (8 bytes), 2 = Float64 (8 bytes), 3 = Text (u32 len + utf8)
/// - Totals trailer:
///   - has_totals: u8 (0 = None, 1 = Some)
///   - if 1: count (u64), sums_len (u16) + [u16 key_len + utf8 + f64]*, computed_len (u16) + [u16 key_len + utf8 + f64]*
pub fn encode_response_binary(resp: &QueryResponse) -> Vec<u8> {
    let mut buf = Vec::with_capacity(64 + resp.rows.len() * resp.columns.len() * 12);
    buf.extend_from_slice(b"VTG1");
    buf.extend_from_slice(&(resp.offset as u64).to_le_bytes());
    buf.extend_from_slice(&(resp.total_rows as u64).to_le_bytes());
    buf.extend_from_slice(&(resp.filtered_rows as u64).to_le_bytes());
    buf.extend_from_slice(&resp.query_time_us.to_le_bytes());
    buf.extend_from_slice(&(resp.rows.len() as u32).to_le_bytes());
    buf.extend_from_slice(&(resp.columns.len() as u32).to_le_bytes());

    for col in &resp.columns {
        let bytes = col.as_bytes();
        buf.extend_from_slice(&(bytes.len() as u16).to_le_bytes());
        buf.extend_from_slice(bytes);
    }

    for row in &resp.rows {
        for cell in row {
            match cell {
                CellValue::Null => buf.push(0),
                CellValue::Int(v) => {
                    buf.push(1);
                    buf.extend_from_slice(&v.to_le_bytes());
                }
                CellValue::Float(v) => {
                    buf.push(2);
                    buf.extend_from_slice(&v.to_le_bytes());
                }
                CellValue::Text(s) => {
                    buf.push(3);
                    let bytes = s.as_bytes();
                    buf.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
                    buf.extend_from_slice(bytes);
                }
            }
        }
    }

    match &resp.totals {
        None => buf.push(0),
        Some(t) => {
            buf.push(1);
            buf.extend_from_slice(&(t.count as u64).to_le_bytes());
            buf.extend_from_slice(&(t.sums.len() as u16).to_le_bytes());
            for (k, v) in &t.sums {
                let kb = k.as_bytes();
                buf.extend_from_slice(&(kb.len() as u16).to_le_bytes());
                buf.extend_from_slice(kb);
                buf.extend_from_slice(&v.to_le_bytes());
            }
            buf.extend_from_slice(&(t.computed.len() as u16).to_le_bytes());
            for (k, v) in &t.computed {
                let kb = k.as_bytes();
                buf.extend_from_slice(&(kb.len() as u16).to_le_bytes());
                buf.extend_from_slice(kb);
                buf.extend_from_slice(&v.to_le_bytes());
            }
        }
    }

    buf
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::TotalsSummary;
    use std::collections::HashMap;

    #[test]
    fn encodes_vtg1_header_cells_and_totals_cleanly() {
        let mut sums = HashMap::new();
        sums.insert("price_total".into(), 12345.67);
        let mut computed = HashMap::new();
        computed.insert("margin_pct".into(), 25.4);

        let resp = QueryResponse {
            offset: 500,
            limit: 2,
            total_rows: 3_000_000,
            filtered_rows: 42_000,
            query_time_us: 4_250,
            columns: vec!["id".into(), "name".into(), "price".into(), "note".into()],
            rows: vec![vec![
                CellValue::Int(2_999_500),
                CellValue::Text("Café Velox 🚀".into()),
                CellValue::Float(99.95),
                CellValue::Null,
            ]],
            totals: Some(TotalsSummary {
                count: 42_000,
                sums,
                computed,
            }),
            next_cursor: None,
        };

        let bytes = encode_response_binary(&resp);
        assert_eq!(&bytes[0..4], b"VTG1");
        assert_eq!(u64::from_le_bytes(bytes[4..12].try_into().unwrap()), 500);
        assert_eq!(u64::from_le_bytes(bytes[12..20].try_into().unwrap()), 3_000_000);
        assert_eq!(u64::from_le_bytes(bytes[20..28].try_into().unwrap()), 42_000);
        assert_eq!(u64::from_le_bytes(bytes[28..36].try_into().unwrap()), 4_250);
        assert_eq!(u32::from_le_bytes(bytes[36..40].try_into().unwrap()), 1);
        assert_eq!(u32::from_le_bytes(bytes[40..44].try_into().unwrap()), 4);
        // Verify totals trailer is present (last section contains key "margin_pct")
        assert!(bytes.windows(10).any(|w| w == b"margin_pct"));
    }

    #[test]
    fn encodes_vtg1_without_totals_with_zero_trailer_byte() {
        let resp = QueryResponse {
            offset: 0,
            limit: 1,
            total_rows: 10,
            filtered_rows: 10,
            query_time_us: 100,
            columns: vec!["id".into()],
            rows: vec![vec![CellValue::Int(1)]],
            totals: None,
            next_cursor: None,
        };

        let bytes = encode_response_binary(&resp);
        assert_eq!(*bytes.last().unwrap(), 0u8);
    }
}
