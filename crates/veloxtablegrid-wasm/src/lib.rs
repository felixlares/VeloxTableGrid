use serde::Serialize;
use std::collections::{HashMap, VecDeque};
use wasm_bindgen::prelude::*;

/// Fast client-side LRU Block Cache & VTG1 binary decoder compiled to WebAssembly.
#[wasm_bindgen]
pub struct WasmBlockCache {
    max_blocks: usize,
    block_size: usize,
    lru_order: VecDeque<usize>,
    blocks: HashMap<usize, Vec<u8>>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DecodedTotals {
    count: u64,
    sums: HashMap<String, f64>,
    computed: HashMap<String, f64>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DecodedBlock {
    offset: u64,
    total_rows: u64,
    filtered_rows: u64,
    query_time_us: u64,
    columns: Vec<String>,
    rows: Vec<Vec<serde_json::Value>>,
    totals: Option<DecodedTotals>,
}

#[wasm_bindgen]
impl WasmBlockCache {
    #[wasm_bindgen(constructor)]
    pub fn new(block_size: usize, max_blocks: usize) -> Self {
        Self {
            max_blocks: max_blocks.max(8),
            block_size: block_size.max(20),
            lru_order: VecDeque::with_capacity(max_blocks + 2),
            blocks: HashMap::with_capacity(max_blocks + 2),
        }
    }

    pub fn clear(&mut self) {
        self.lru_order.clear();
        self.blocks.clear();
    }

    pub fn cached_block_count(&self) -> usize {
        self.blocks.len()
    }

    pub fn has_block(&self, block_index: usize) -> bool {
        self.blocks.contains_key(&block_index)
    }

    pub fn missing_blocks(&self, start_row: usize, end_row: usize, total_rows: usize) -> Vec<usize> {
        if total_rows == 0 {
            return Vec::new();
        }
        let max_block = (total_rows.saturating_sub(1)) / self.block_size;
        let first = (start_row / self.block_size).saturating_sub(1);
        let last = ((end_row / self.block_size) + 1).min(max_block);

        let mut missing = Vec::new();
        for b in first..=last {
            if !self.blocks.contains_key(&b) {
                missing.push(b);
            }
        }
        missing
    }

    pub fn put_binary_block(&mut self, block_index: usize, bytes: Vec<u8>) {
        if !self.blocks.contains_key(&block_index) {
            if self.blocks.len() >= self.max_blocks {
                if let Some(evicted) = self.lru_order.pop_front() {
                    self.blocks.remove(&evicted);
                }
            }
            self.lru_order.push_back(block_index);
        }
        self.blocks.insert(block_index, bytes);
    }

    pub fn decode_vtg1(&self, bytes: &[u8]) -> Result<JsValue, JsValue> {
        let decoded = parse_vtg1(bytes).map_err(|e| JsValue::from_str(&e))?;
        serde_wasm_bindgen::to_value(&decoded).map_err(|e| JsValue::from_str(&e.to_string()))
    }
}

fn parse_vtg1(bytes: &[u8]) -> Result<DecodedBlock, String> {
    if bytes.len() < 44 || &bytes[0..4] != b"VTG1" {
        return Err("Invalid VTG1 binary header".into());
    }
    let mut pos = 4;
    let read_u64 = |p: &mut usize| -> Result<u64, String> {
        if *p + 8 > bytes.len() {
            return Err("Unexpected EOF reading u64".into());
        }
        let val = u64::from_le_bytes(bytes[*p..*p + 8].try_into().unwrap());
        *p += 8;
        Ok(val)
    };
    let read_u32 = |p: &mut usize| -> Result<u32, String> {
        if *p + 4 > bytes.len() {
            return Err("Unexpected EOF reading u32".into());
        }
        let val = u32::from_le_bytes(bytes[*p..*p + 4].try_into().unwrap());
        *p += 4;
        Ok(val)
    };
    let read_u16 = |p: &mut usize| -> Result<u16, String> {
        if *p + 2 > bytes.len() {
            return Err("Unexpected EOF reading u16".into());
        }
        let val = u16::from_le_bytes(bytes[*p..*p + 2].try_into().unwrap());
        *p += 2;
        Ok(val)
    };

    let offset = read_u64(&mut pos)?;
    let total_rows = read_u64(&mut pos)?;
    let filtered_rows = read_u64(&mut pos)?;
    let query_time_us = read_u64(&mut pos)?;
    let row_count = read_u32(&mut pos)? as usize;
    let col_count = read_u32(&mut pos)? as usize;

    let mut columns = Vec::with_capacity(col_count);
    for _ in 0..col_count {
        let len = read_u16(&mut pos)? as usize;
        if pos + len > bytes.len() {
            return Err("Unexpected EOF reading column name".into());
        }
        let s = std::str::from_utf8(&bytes[pos..pos + len])
            .map_err(|e| e.to_string())?
            .to_string();
        pos += len;
        columns.push(s);
    }

    let mut rows = Vec::with_capacity(row_count);
    for _ in 0..row_count {
        let mut row = Vec::with_capacity(col_count);
        for _ in 0..col_count {
            if pos >= bytes.len() {
                return Err("Unexpected EOF reading cell tag".into());
            }
            let tag = bytes[pos];
            pos += 1;
            match tag {
                0 => row.push(serde_json::Value::Null),
                1 => {
                    let v = read_u64(&mut pos)? as i64;
                    row.push(serde_json::Value::from(v));
                }
                2 => {
                    let bits = read_u64(&mut pos)?;
                    let v = f64::from_bits(bits);
                    row.push(serde_json::Value::from(v));
                }
                3 => {
                    let len = read_u32(&mut pos)? as usize;
                    if pos + len > bytes.len() {
                        return Err("Unexpected EOF reading string cell".into());
                    }
                    let s = std::str::from_utf8(&bytes[pos..pos + len])
                        .map_err(|e| e.to_string())?
                        .to_string();
                    pos += len;
                    row.push(serde_json::Value::String(s));
                }
                other => return Err(format!("Unknown cell tag: {other}")),
            }
        }
        rows.push(row);
    }

    let totals = if pos < bytes.len() && bytes[pos] == 1 {
        pos += 1;
        let count = read_u64(&mut pos)?;
        let sums_len = read_u16(&mut pos)? as usize;
        let mut sums = HashMap::with_capacity(sums_len);
        for _ in 0..sums_len {
            let klen = read_u16(&mut pos)? as usize;
            if pos + klen > bytes.len() {
                return Err("Unexpected EOF reading sum key".into());
            }
            let k = std::str::from_utf8(&bytes[pos..pos + klen])
                .map_err(|e| e.to_string())?
                .to_string();
            pos += klen;
            let v = f64::from_bits(read_u64(&mut pos)?);
            sums.insert(k, v);
        }
        let comp_len = read_u16(&mut pos)? as usize;
        let mut computed = HashMap::with_capacity(comp_len);
        for _ in 0..comp_len {
            let klen = read_u16(&mut pos)? as usize;
            if pos + klen > bytes.len() {
                return Err("Unexpected EOF reading computed key".into());
            }
            let k = std::str::from_utf8(&bytes[pos..pos + klen])
                .map_err(|e| e.to_string())?
                .to_string();
            pos += klen;
            let v = f64::from_bits(read_u64(&mut pos)?);
            computed.insert(k, v);
        }
        Some(DecodedTotals {
            count,
            sums,
            computed,
        })
    } else {
        None
    };

    Ok(DecodedBlock {
        offset,
        total_rows,
        filtered_rows,
        query_time_us,
        columns,
        rows,
        totals,
    })
}
