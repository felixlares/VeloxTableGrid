use crate::datasource::{TableDataSource, VeloxError};
use crate::protocol::{
    CellValue, ColumnAlign, ColumnSchema, ColumnType, FilterClause, FilterOp, QueryRequest,
    QueryResponse, SortSpec, TotalsSummary, MAX_BLOCK_SIZE,
};
use rayon::prelude::*;
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::time::Instant;

/// High-performance Struct-of-Arrays (SoA) columnar dataset with dictionary-encoded
/// low-cardinality text columns. Benchmarks 1,000,000+ RPG Adventurer Guild quests x 17 columns
/// in single-digit to low-double-digit milliseconds.
pub struct ColumnarDataset {
    schema: Vec<ColumnSchema>,
    col_index: HashMap<String, usize>,
    len: usize,

    // Dictionaries for low-cardinality string columns (huge RAM savings + fast integer compare)
    kingdoms: Vec<String>,
    adventurers: Vec<String>,
    guild_masters: Vec<String>,
    issuers: Vec<String>,
    ranks: Vec<String>,
    statuses: Vec<String>,
    realms: Vec<String>,

    // Columnar vectors (SoA layout for CPU cache locality)
    id: Vec<i64>,
    kingdom_id: Vec<u16>,
    adventurer_id: Vec<u16>,
    guild_master_id: Vec<u16>,
    posted_on: Vec<i32>,  // YYYYMMDD packed integer
    expires_on: Vec<i32>, // YYYYMMDD packed integer
    issuer_id: Vec<u16>,
    quest_num: Vec<u32>,  // formatted on projection as "QST-XXXXXXX"
    party_size: Vec<i32>,
    supply_cost: Vec<f64>,
    gold_bounty: Vec<f64>,
    net_gold: Vec<f64>,
    roi_pct: Vec<f32>,
    rank_id: Vec<u8>,
    status_id: Vec<u8>,
    realm_id: Vec<u8>,
}

impl ColumnarDataset {
    /// Generates a deterministic Adventurer Guild benchmark dataset with `row_count` rows and 17 columns.
    pub fn generate_benchmark(row_count: usize) -> Self {
        let schema = build_default_schema();
        let col_index = schema
            .iter()
            .enumerate()
            .map(|(i, c)| (c.name.clone(), i))
            .collect();

        let kingdoms: Vec<String> = vec![
            "Aurelia Citadel",
            "Ironspire Dominion",
            "Crimson Vale",
            "Mistwood Sanctuary",
            "Frostpeak Keep",
            "Dawnbreak Empire",
            "Solaris Republic",
            "Obsidian Bastion",
            "Stormwatch Isles",
            "Emerald Spire",
            "Valenhold Kingdom",
            "Silvercrest Duchy",
            "Drakemoor Clan",
            "Sunforge Guild",
            "Starfall Sanctum",
            "Shadowfen Order",
            "Highwind Enclave",
            "Thornwall Crown",
            "Moonshadow Court",
            "Ashen Throne",
        ]
        .into_iter()
        .map(String::from)
        .collect();

        let adventurers: Vec<String> = vec![
            "Kaito Takahashi",
            "Lyra Ashford",
            "Renji Sato",
            "Freya Lindholm",
            "Sora Watanabe",
            "Dante Vance",
            "Aria Sterling",
            "Kenji Morimoto",
            "Mira Solis",
            "Leonhardt Falk",
            "Yuna Hasegawa",
            "Cedric Thorne",
        ]
        .into_iter()
        .map(String::from)
        .collect();

        let guild_masters: Vec<String> = vec![
            "Aldric Vance",
            "Selene Kuroda",
            "Viktor Draken",
            "Elara Voss",
            "Gideon Mercer",
            "Haruka Shimizu",
            "Rowan Blackwood",
            "Isolde Sterling",
        ]
        .into_iter()
        .map(String::from)
        .collect();

        let issuers: Vec<String> = vec![
            "Royal Herald",
            "Guild Board",
            "Arcane Council",
            "Merchant Envoy",
            "Border Watch",
            "High Chronicler",
        ]
        .into_iter()
        .map(String::from)
        .collect();

        let ranks = vec!["S".into(), "A".into(), "B".into(), "C".into()];
        let statuses = vec![
            "OPEN".into(),
            "CLEARED".into(),
            "FAILED".into(),
            "EXPIRED".into(),
        ];
        let realms = vec![
            "NORTH".into(),
            "EAST".into(),
            "WEST".into(),
            "SOUTH".into(),
            "ABYSS".into(),
        ];

        let mut id = Vec::with_capacity(row_count);
        let mut kingdom_id = Vec::with_capacity(row_count);
        let mut adventurer_id = Vec::with_capacity(row_count);
        let mut guild_master_id = Vec::with_capacity(row_count);
        let mut posted_on = Vec::with_capacity(row_count);
        let mut expires_on = Vec::with_capacity(row_count);
        let mut issuer_id = Vec::with_capacity(row_count);
        let mut quest_num = Vec::with_capacity(row_count);
        let mut party_size = Vec::with_capacity(row_count);
        let mut supply_cost = Vec::with_capacity(row_count);
        let mut gold_bounty = Vec::with_capacity(row_count);
        let mut net_gold = Vec::with_capacity(row_count);
        let mut roi_pct = Vec::with_capacity(row_count);
        let mut rank_id = Vec::with_capacity(row_count);
        let mut status_id = Vec::with_capacity(row_count);
        let mut realm_id = Vec::with_capacity(row_count);

        let mut seed: u64 = 0x5EED_CAFE_BABE_1234;
        let next_rand = |s: &mut u64| -> u64 {
            let mut x = *s;
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            *s = x;
            x
        };

        let k_len = kingdoms.len() as u64;
        let a_len = adventurers.len() as u64;
        let m_len = guild_masters.len() as u64;
        let i_len = issuers.len() as u64;

        for i in 0..row_count {
            let r1 = next_rand(&mut seed);
            let r2 = next_rand(&mut seed);

            let row_id = (row_count - i) as i64;
            id.push(row_id);
            kingdom_id.push((r1 % k_len) as u16);
            adventurer_id.push(((r1 >> 8) % a_len) as u16);
            guild_master_id.push(((r1 >> 16) % m_len) as u16);
            issuer_id.push(((r1 >> 24) % i_len) as u16);

            let year = 2021 + ((r1 >> 32) % 6) as i32;
            let month = 1 + ((r1 >> 40) % 12) as i32;
            let day = 1 + ((r1 >> 48) % 28) as i32;
            let posted = year * 10_000 + month * 100 + day;
            let exp_month = if month == 12 { 1 } else { month + 1 };
            let exp_year = if month == 12 { year + 1 } else { year };
            let expires = exp_year * 10_000 + exp_month * 100 + day;

            posted_on.push(posted);
            expires_on.push(expires);
            quest_num.push(100_000 + (i as u32));

            let party = 1 + (r2 % 12) as i32;
            let unit_supply = 120.0 + ((r2 >> 10) % 4500) as f64;
            let reward_mult = 1.15 + ((r2 >> 24) % 65) as f64 / 100.0;
            let cost = (party as f64 * unit_supply * 100.0).round() / 100.0;
            let bounty = (cost * reward_mult * 100.0).round() / 100.0;
            let net = ((bounty - cost) * 100.0).round() / 100.0;
            let roi = if bounty > 0.0 {
                ((net / bounty) * 1000.0).round() as f32 / 10.0
            } else {
                0.0
            };

            party_size.push(party);
            supply_cost.push(cost);
            gold_bounty.push(bounty);
            net_gold.push(net);
            roi_pct.push(roi);

            rank_id.push(((r2 >> 34) % 4) as u8);
            status_id.push(((r2 >> 38) % 4) as u8);
            realm_id.push(((r2 >> 42) % 5) as u8);
        }

        Self {
            schema,
            col_index,
            len: row_count,
            kingdoms,
            adventurers,
            guild_masters,
            issuers,
            ranks,
            statuses,
            realms,
            id,
            kingdom_id,
            adventurer_id,
            guild_master_id,
            posted_on,
            expires_on,
            issuer_id,
            quest_num,
            party_size,
            supply_cost,
            gold_bounty,
            net_gold,
            roi_pct,
            rank_id,
            status_id,
            realm_id,
        }
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    fn format_date(packed: i32) -> String {
        let y = packed / 10_000;
        let m = (packed / 100) % 100;
        let d = packed % 100;
        format!("{y:04}-{m:02}-{d:02}")
    }

    fn project_cell(&self, row: usize, col_idx: usize) -> CellValue {
        match col_idx {
            0 => CellValue::Int(self.id[row]),
            1 => CellValue::Text(format!("QST-{:07}", self.quest_num[row])),
            2 => CellValue::Int((self.kingdom_id[row] + 1) as i64),
            3 => CellValue::Text(self.kingdoms[self.kingdom_id[row] as usize].clone()),
            4 => CellValue::Text(self.adventurers[self.adventurer_id[row] as usize].clone()),
            5 => CellValue::Text(self.guild_masters[self.guild_master_id[row] as usize].clone()),
            6 => CellValue::Text(Self::format_date(self.posted_on[row])),
            7 => CellValue::Text(Self::format_date(self.expires_on[row])),
            8 => CellValue::Text(self.issuers[self.issuer_id[row] as usize].clone()),
            9 => CellValue::Int((self.posted_on[row] / 10_000) as i64),
            10 => CellValue::Int(self.party_size[row] as i64),
            11 => CellValue::Float(self.supply_cost[row]),
            12 => CellValue::Float(self.gold_bounty[row]),
            13 => CellValue::Float(self.net_gold[row]),
            14 => CellValue::Float(self.roi_pct[row] as f64),
            15 => CellValue::Text(self.ranks[self.rank_id[row] as usize].clone()),
            16 => CellValue::Text(self.statuses[self.status_id[row] as usize].clone()),
            17 => CellValue::Text(self.realms[self.realm_id[row] as usize].clone()),
            _ => CellValue::Null,
        }
    }

    fn compile_filters(&self, filters: &[FilterClause]) -> Result<Vec<CompiledFilter>, VeloxError> {
        let mut compiled = Vec::with_capacity(filters.len());
        for f in filters {
            if f.values.is_empty() || (f.values.len() == 1 && f.values[0].is_empty()) {
                continue;
            }
            match f.column.as_str() {
                "status_code" => {
                    compiled.push(CompiledFilter::StatusSet(dict_matches(&self.statuses, &f.values)));
                }
                "rank_code" => {
                    compiled.push(CompiledFilter::RankSet(dict_matches(&self.ranks, &f.values)));
                }
                "realm" => {
                    compiled.push(CompiledFilter::RealmSet(dict_matches(&self.realms, &f.values)));
                }
                "guild_master" => {
                    compiled.push(CompiledFilter::MasterSet(dict_matches_ci(&self.guild_masters, &f.values)));
                }
                "kingdom_name" => {
                    compiled.push(CompiledFilter::KingdomSet(dict_matches_ci(&self.kingdoms, &f.values)));
                }
                "year" => {
                    let years: HashSet<i32> = f
                        .values
                        .iter()
                        .filter_map(|v| v.parse::<i32>().ok())
                        .collect();
                    if !years.is_empty() {
                        compiled.push(CompiledFilter::YearSet(years));
                    }
                }
                "gold_bounty" => {
                    if let Ok(val) = f.values[0].parse::<f64>() {
                        compiled.push(CompiledFilter::BountyCmp(f.op.clone(), val));
                    }
                }
                other => {
                    return Err(VeloxError::UnknownColumn(other.to_string()));
                }
            }
        }
        Ok(compiled)
    }

    fn compile_search(&self, req: &QueryRequest) -> Option<CompiledSearch> {
        let raw = req.search.as_deref()?.trim();
        if raw.is_empty() {
            return None;
        }
        let tokens: Vec<String> = if req.smart_match {
            raw.split_whitespace().map(|t| t.to_lowercase()).collect()
        } else {
            vec![raw.to_lowercase()]
        };

        let compiled_tokens = tokens
            .into_iter()
            .map(|tok| {
                let numeric_id = tok.parse::<i64>().ok();
                let qst_num = tok
                    .strip_prefix("qst-")
                    .unwrap_or(&tok)
                    .parse::<u32>()
                    .ok();
                CompiledSearchToken {
                    kingdom_mask: self
                        .kingdoms
                        .iter()
                        .map(|s| s.to_lowercase().contains(&tok))
                        .collect(),
                    adventurer_mask: self
                        .adventurers
                        .iter()
                        .map(|s| s.to_lowercase().contains(&tok))
                        .collect(),
                    master_mask: self
                        .guild_masters
                        .iter()
                        .map(|s| s.to_lowercase().contains(&tok))
                        .collect(),
                    status_mask: self
                        .statuses
                        .iter()
                        .map(|s| s.to_lowercase().contains(&tok))
                        .collect(),
                    realm_mask: self
                        .realms
                        .iter()
                        .map(|s| s.to_lowercase().contains(&tok))
                        .collect(),
                    numeric_id,
                    qst_num,
                    raw: tok,
                }
            })
            .collect();

        Some(CompiledSearch {
            tokens: compiled_tokens,
        })
    }

    #[inline(always)]
    fn row_matches(&self, row: usize, filters: &[CompiledFilter], search: Option<&CompiledSearch>) -> bool {
        for f in filters {
            let ok = match f {
                CompiledFilter::StatusSet(m) => m[self.status_id[row] as usize],
                CompiledFilter::RankSet(m) => m[self.rank_id[row] as usize],
                CompiledFilter::RealmSet(m) => m[self.realm_id[row] as usize],
                CompiledFilter::MasterSet(m) => m[self.guild_master_id[row] as usize],
                CompiledFilter::KingdomSet(m) => m[self.kingdom_id[row] as usize],
                CompiledFilter::YearSet(years) => years.contains(&(self.posted_on[row] / 10_000)),
                CompiledFilter::BountyCmp(op, v) => {
                    let p = self.gold_bounty[row];
                    match op {
                        FilterOp::Gt => p > *v,
                        FilterOp::Gte => p >= *v,
                        FilterOp::Lt => p < *v,
                        FilterOp::Lte => p <= *v,
                        FilterOp::Eq => (p - *v).abs() < 0.01,
                        _ => true,
                    }
                }
            };
            if !ok {
                return false;
            }
        }

        if let Some(s) = search {
            for tok in &s.tokens {
                let hit = tok.kingdom_mask[self.kingdom_id[row] as usize]
                    || tok.adventurer_mask[self.adventurer_id[row] as usize]
                    || tok.master_mask[self.guild_master_id[row] as usize]
                    || tok.status_mask[self.status_id[row] as usize]
                    || tok.realm_mask[self.realm_id[row] as usize]
                    || tok.numeric_id.map_or(false, |n| self.id[row] == n)
                    || tok.qst_num.map_or(false, |n| self.quest_num[row] == n)
                    || (tok.raw.len() >= 4 && self.id[row].to_string().contains(&tok.raw));
                if !hit {
                    return false;
                }
            }
        }

        true
    }

    fn compare_rows(&self, a: usize, b: usize, sorts: &[(usize, bool)]) -> Ordering {
        for &(col_idx, desc) in sorts {
            let ord = match col_idx {
                0 => self.id[a].cmp(&self.id[b]),
                1 => self.quest_num[a].cmp(&self.quest_num[b]),
                2 => self.kingdom_id[a].cmp(&self.kingdom_id[b]),
                3 => self.kingdoms[self.kingdom_id[a] as usize]
                    .cmp(&self.kingdoms[self.kingdom_id[b] as usize]),
                4 => self.adventurers[self.adventurer_id[a] as usize]
                    .cmp(&self.adventurers[self.adventurer_id[b] as usize]),
                5 => self.guild_masters[self.guild_master_id[a] as usize]
                    .cmp(&self.guild_masters[self.guild_master_id[b] as usize]),
                6 => self.posted_on[a].cmp(&self.posted_on[b]),
                7 => self.expires_on[a].cmp(&self.expires_on[b]),
                8 => self.issuers[self.issuer_id[a] as usize]
                    .cmp(&self.issuers[self.issuer_id[b] as usize]),
                9 => (self.posted_on[a] / 10_000).cmp(&(self.posted_on[b] / 10_000)),
                10 => self.party_size[a].cmp(&self.party_size[b]),
                11 => self.supply_cost[a].total_cmp(&self.supply_cost[b]),
                12 => self.gold_bounty[a].total_cmp(&self.gold_bounty[b]),
                13 => self.net_gold[a].total_cmp(&self.net_gold[b]),
                14 => self.roi_pct[a].total_cmp(&self.roi_pct[b]),
                15 => self.rank_id[a].cmp(&self.rank_id[b]),
                16 => self.status_id[a].cmp(&self.status_id[b]),
                17 => self.realm_id[a].cmp(&self.realm_id[b]),
                _ => Ordering::Equal,
            };
            if ord != Ordering::Equal {
                return if desc { ord.reverse() } else { ord };
            }
        }
        Ordering::Equal
    }
}

impl TableDataSource for ColumnarDataset {
    fn schema(&self) -> &[ColumnSchema] {
        &self.schema
    }

    fn query(&self, req: &QueryRequest) -> Result<QueryResponse, VeloxError> {
        let start = Instant::now();
        let limit = req.limit.clamp(1, MAX_BLOCK_SIZE);

        let filters = self.compile_filters(&req.filters)?;
        let search = self.compile_search(req);

        let sorts: Vec<(usize, bool)> = req
            .sort
            .iter()
            .map(|SortSpec { column, desc }| {
                self.col_index
                    .get(column)
                    .copied()
                    .map(|idx| (idx, *desc))
                    .ok_or_else(|| VeloxError::UnknownColumn(column.clone()))
            })
            .collect::<Result<_, _>>()?;

        let projected_indices: Vec<usize> = match &req.columns {
            Some(cols) if !cols.is_empty() => cols
                .iter()
                .map(|c| {
                    self.col_index
                        .get(c)
                        .copied()
                        .ok_or_else(|| VeloxError::UnknownColumn(c.clone()))
                })
                .collect::<Result<_, _>>()?,
            _ => (0..self.schema.len()).collect(),
        };

        let projected_names: Vec<String> = projected_indices
            .iter()
            .map(|&idx| self.schema[idx].name.clone())
            .collect();

        let is_default_order =
            sorts.is_empty() || (sorts.len() == 1 && sorts[0] == (0, true));

        let (matched_indices, filtered_rows, totals) = if filters.is_empty() && search.is_none() {
            let totals = if req.include_totals {
                let (cost, bounty, net, party_sum) = (0..self.len)
                    .into_par_iter()
                    .fold(
                        || (0.0_f64, 0.0_f64, 0.0_f64, 0_i64),
                        |acc, i| {
                            (
                                acc.0 + self.supply_cost[i],
                                acc.1 + self.gold_bounty[i],
                                acc.2 + self.net_gold[i],
                                acc.3 + self.party_size[i] as i64,
                            )
                        },
                    )
                    .reduce(
                        || (0.0, 0.0, 0.0, 0),
                        |a, b| (a.0 + b.0, a.1 + b.1, a.2 + b.2, a.3 + b.3),
                    );
                Some(build_totals(self.len, cost, bounty, net, party_sum))
            } else {
                None
            };

            if is_default_order {
                let end = (req.offset + limit).min(self.len);
                let slice: Vec<usize> = if req.offset < self.len {
                    (req.offset..end).collect()
                } else {
                    Vec::new()
                };
                (slice, self.len, totals)
            } else {
                let mut indices: Vec<usize> = (0..self.len).collect();
                indices.par_sort_unstable_by(|&a, &b| self.compare_rows(a, b, &sorts));
                let end = (req.offset + limit).min(indices.len());
                let slice = if req.offset < indices.len() {
                    indices[req.offset..end].to_vec()
                } else {
                    Vec::new()
                };
                (slice, self.len, totals)
            }
        } else {
            let mut matched: Vec<usize> = (0..self.len)
                .into_par_iter()
                .filter(|&row| self.row_matches(row, &filters, search.as_ref()))
                .collect();

            let count = matched.len();

            let totals = if req.include_totals {
                let (cost, bounty, net, party_sum) = matched
                    .par_iter()
                    .fold(
                        || (0.0_f64, 0.0_f64, 0.0_f64, 0_i64),
                        |acc, &i| {
                            (
                                acc.0 + self.supply_cost[i],
                                acc.1 + self.gold_bounty[i],
                                acc.2 + self.net_gold[i],
                                acc.3 + self.party_size[i] as i64,
                            )
                        },
                    )
                    .reduce(
                        || (0.0, 0.0, 0.0, 0),
                        |a, b| (a.0 + b.0, a.1 + b.1, a.2 + b.2, a.3 + b.3),
                    );
                Some(build_totals(count, cost, bounty, net, party_sum))
            } else {
                None
            };

            if !is_default_order && !matched.is_empty() {
                matched.par_sort_unstable_by(|&a, &b| self.compare_rows(a, b, &sorts));
            }

            let end = (req.offset + limit).min(count);
            let slice = if req.offset < count {
                matched[req.offset..end].to_vec()
            } else {
                Vec::new()
            };
            (slice, count, totals)
        };

        let rows: Vec<Vec<CellValue>> = matched_indices
            .iter()
            .map(|&row| {
                projected_indices
                    .iter()
                    .map(|&col_idx| self.project_cell(row, col_idx))
                    .collect()
            })
            .collect();

        let next_cursor = matched_indices
            .last()
            .map(|&last_row| self.id[last_row].to_string());

        Ok(QueryResponse {
            offset: req.offset,
            limit,
            total_rows: self.len,
            filtered_rows,
            query_time_us: start.elapsed().as_micros() as u64,
            columns: projected_names,
            rows,
            totals,
            next_cursor,
        })
    }

    fn get_row_by_id(&self, id: i64) -> Result<Option<Vec<CellValue>>, VeloxError> {
        if id >= 1 && (id as usize) <= self.len {
            let candidate = self.len - (id as usize);
            if self.id[candidate] == id {
                return Ok(Some(
                    (0..self.schema.len())
                        .map(|c| self.project_cell(candidate, c))
                        .collect(),
                ));
            }
        }
        Ok(None)
    }
}

enum CompiledFilter {
    StatusSet(Vec<bool>),
    RankSet(Vec<bool>),
    RealmSet(Vec<bool>),
    MasterSet(Vec<bool>),
    KingdomSet(Vec<bool>),
    YearSet(HashSet<i32>),
    BountyCmp(FilterOp, f64),
}

struct CompiledSearchToken {
    kingdom_mask: Vec<bool>,
    adventurer_mask: Vec<bool>,
    master_mask: Vec<bool>,
    status_mask: Vec<bool>,
    realm_mask: Vec<bool>,
    numeric_id: Option<i64>,
    qst_num: Option<u32>,
    raw: String,
}

struct CompiledSearch {
    tokens: Vec<CompiledSearchToken>,
}

fn dict_matches(dict: &[String], values: &[String]) -> Vec<bool> {
    let set: HashSet<String> = values.iter().map(|v| v.to_uppercase()).collect();
    dict.iter().map(|d| set.contains(&d.to_uppercase())).collect()
}

fn dict_matches_ci(dict: &[String], values: &[String]) -> Vec<bool> {
    let set: HashSet<String> = values.iter().map(|v| v.to_lowercase()).collect();
    dict.iter().map(|d| set.contains(&d.to_lowercase())).collect()
}

fn build_totals(
    count: usize,
    cost: f64,
    bounty: f64,
    net: f64,
    party_sum: i64,
) -> TotalsSummary {
    let mut sums = HashMap::new();
    sums.insert("supply_cost".into(), (cost * 100.0).round() / 100.0);
    sums.insert("gold_bounty".into(), (bounty * 100.0).round() / 100.0);
    sums.insert("net_gold".into(), (net * 100.0).round() / 100.0);
    sums.insert("party_size".into(), party_sum as f64);

    let mut computed = HashMap::new();
    let roi = if bounty > 0.0 {
        ((net / bounty) * 1000.0).round() / 10.0
    } else {
        0.0
    };
    computed.insert("roi_pct".into(), roi);

    TotalsSummary {
        count,
        sums,
        computed,
    }
}

fn build_default_schema() -> Vec<ColumnSchema> {
    vec![
        col("id", "Quest #", ColumnType::Int64, ColumnAlign::Right, 92, true, false),
        col("quest_code", "Quest Code", ColumnType::Text, ColumnAlign::Left, 128, true, false),
        col("kingdom_id", "Kingdom ID", ColumnType::Int64, ColumnAlign::Right, 80, false, false),
        col("kingdom_name", "Kingdom", ColumnType::Text, ColumnAlign::Left, 190, true, false),
        col("adventurer_name", "Adventurer", ColumnType::Text, ColumnAlign::Left, 150, true, false),
        col("guild_master", "Guild Master", ColumnType::Text, ColumnAlign::Left, 145, true, false),
        col("posted_on", "Posted On", ColumnType::Date, ColumnAlign::Center, 108, true, false),
        col("expires_on", "Expires On", ColumnType::Date, ColumnAlign::Center, 108, true, false),
        col("issued_by", "Issued By", ColumnType::Text, ColumnAlign::Left, 135, false, false),
        col("year", "Year", ColumnType::Int64, ColumnAlign::Center, 70, false, false),
        col("party_size", "Party", ColumnType::Int64, ColumnAlign::Right, 72, true, true),
        col("supply_cost", "Supply Cost", ColumnType::Money, ColumnAlign::Right, 122, true, true),
        col("gold_bounty", "Gold Bounty", ColumnType::Money, ColumnAlign::Right, 125, true, true),
        col("net_gold", "Net Gold", ColumnType::Money, ColumnAlign::Right, 118, true, true),
        col("roi_pct", "ROI %", ColumnType::Percent, ColumnAlign::Right, 85, true, false),
        col("rank_code", "Rank", ColumnType::Badge, ColumnAlign::Center, 72, true, false),
        col("status_code", "Status", ColumnType::Badge, ColumnAlign::Center, 92, true, false),
        col("realm", "Realm", ColumnType::Badge, ColumnAlign::Center, 88, true, false),
    ]
}

fn col(
    name: &str,
    label: &str,
    col_type: ColumnType,
    align: ColumnAlign,
    default_width: u16,
    visible: bool,
    aggregatable: bool,
) -> ColumnSchema {
    ColumnSchema {
        name: name.to_string(),
        label: label.to_string(),
        col_type,
        align,
        sortable: true,
        filterable: true,
        searchable: matches!(col_type, ColumnType::Text | ColumnType::Int64 | ColumnType::Badge),
        visible,
        min_width: 60,
        default_width,
        aggregatable,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn columnar_dataset_supports_pagination_filters_sort_search_and_lookup() {
        let ds = ColumnarDataset::generate_benchmark(10_000);
        assert_eq!(ds.len(), 10_000);
        assert_eq!(ds.schema().len(), 18);

        let resp = ds
            .query(&QueryRequest {
                offset: 100,
                limit: 50,
                include_totals: true,
                ..QueryRequest::default()
            })
            .unwrap();
        assert_eq!(resp.total_rows, 10_000);
        assert_eq!(resp.filtered_rows, 10_000);
        assert_eq!(resp.rows.len(), 50);
        assert!(resp.totals.is_some());
        if let CellValue::Int(first_id) = resp.rows[0][0] {
            assert_eq!(first_id, 9_900);
        } else {
            panic!("expected Int id");
        }

        let filtered = ds
            .query(&QueryRequest {
                offset: 0,
                limit: 20,
                filters: vec![FilterClause {
                    column: "status_code".into(),
                    op: FilterOp::In,
                    values: vec!["CLEARED".into()],
                }],
                sort: vec![SortSpec {
                    column: "gold_bounty".into(),
                    desc: true,
                }],
                include_totals: true,
                ..QueryRequest::default()
            })
            .unwrap();
        assert!(filtered.filtered_rows > 0 && filtered.filtered_rows < 10_000);
        if let (CellValue::Float(p0), CellValue::Float(p1)) =
            (&filtered.rows[0][12], &filtered.rows[1][12])
        {
            assert!(p0 >= p1);
        }

        let single = ds.get_row_by_id(5_432).unwrap().unwrap();
        assert!(matches!(single[0], CellValue::Int(5_432)));
        assert!(ds.get_row_by_id(99_999).unwrap().is_none());
    }
}
