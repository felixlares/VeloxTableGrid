<p align="right">
  🌐 <strong>English</strong> | <a href="DATABASE_GUIDE.es.md">Español</a>
</p>

# VeloxTableGrid — Production Database Performance & Tuning Guide

VeloxTableGrid is **database-agnostic**. Whether you run the native Rust server (`veloxtablegrid-sqlx`) or connect your own backend (Laravel, Node.js, Go, Python, .NET), achieving **millisecond response times** on **3,000,000+ rows × 15–20 columns** requires following this checklist.

---

## 0. Connecting Your Own Database (MySQL / PostgreSQL / SQLite)

To point `veloxtablegrid-server` at any existing table in your database:

### Step 1: Configure `DATABASE_URL` and `VTG_TABLE_CONFIG` in `.env`

```env
VTG_PORT=8088
VTG_TABLE_CONFIG=my-orders.json

# Pick your database engine:
# MySQL / MariaDB:
DATABASE_URL=mysql://user:password@127.0.0.1:3306/my_database

# PostgreSQL:
# DATABASE_URL=postgres://user:password@127.0.0.1:5432/my_database

# SQLite:
# DATABASE_URL=sqlite://./my_database.db
```

### Step 2: Create a minimal table JSON (`my-orders.json`)

```json
{
  "baseTable": "orders",
  "fromClause": "orders",
  "primaryKey": "orders.id",
  "defaultSort": { "column": "id", "direction": "desc" },
  "columns": [
    { "id": "id", "label": "ID", "type": "number", "sqlExpr": "orders.id", "sortable": true },
    { "id": "code", "label": "Order Code", "type": "string", "sqlExpr": "orders.code", "searchable": true, "sortable": true },
    { "id": "customer", "label": "Customer", "type": "string", "sqlExpr": "orders.customer_name", "searchable": true },
    { "id": "status", "label": "Status", "type": "string", "sqlExpr": "orders.status", "filterable": true, "sortable": true },
    { "id": "total", "label": "Total", "type": "currency", "sqlExpr": "orders.total_amount", "sortable": true, "aggregate": "sum" },
    { "id": "created_at", "label": "Created At", "type": "string", "sqlExpr": "orders.created_at", "sortable": true }
  ]
}
```

### Step 3: Start the server

Run `.\veloxtablegrid-server.exe` (Windows) or `./veloxtablegrid-server` (Linux/macOS) — it automatically reads `.env` and connects to your database.

For full multi-table `LEFT JOIN` examples, see `examples/configs/mysql-quests.example.json` and `examples/configs/postgres-quests.example.json`.

---

## 1. Always Set `"baseTable"` When Using `JOIN`s (Critical!)

If your `fromClause` contains `LEFT JOIN`s (for example joining `kingdoms`, `adventurers`, `guild_masters`, `quest_statuses`), **always** set `"baseTable"` in your JSON config:

```json
{
  "baseTable": "guild_quests",
  "fromClause": "guild_quests LEFT JOIN kingdoms AS k ON guild_quests.kingdom_id = k.id ...",
  "baseWhere": "guild_quests.archived_at IS NULL",
  "primaryKey": "guild_quests.id"
}
```

Why this matters on 3,000,000 rows:
1. **Deferred Join**: instead of joining 3,000,000 rows and sorting before `LIMIT 500`, `SqlQueryBuilder` runs a subquery on `baseTable` using the B-Tree index to fetch **only the 500 primary keys**, then executes all `LEFT JOIN`s **only on those 500 rows**.
2. **Join-Free Totals**: `COUNT`/`SUM` queries skip all unnecessary `LEFT JOIN`s when no joined column is filtered.

---

## 2. How Deep Jumps Stay Fast: Sparse PK Anchor Index

Even with an index, `LIMIT 200 OFFSET 2536107` forces MySQL/PostgreSQL to walk 2.5 million index entries (~1,100 ms).

`veloxtablegrid-sqlx` solves this automatically on startup:
- It runs a single index-only scan (`ROW_NUMBER() OVER (ORDER BY pk DESC)`) to store **1 primary key every 10,000 rows** in RAM (**only ~2.4 KB for 3,000,000 rows**).
- When a user jumps to `offset = 2,536,107`, VeloxTableGrid automatically rewrites the SQL to:
  ```sql
  WHERE deleted_at IS NULL AND id <= <anchor_2530000>
  ORDER BY id DESC
  LIMIT 200 OFFSET 6107
  ```
- The database never walks more than `9,999` index entries, keeping random jumps anywhere in 3M+ rows to a few milliseconds.
- **Requirement**: MySQL 8/9+, PostgreSQL 8.4+, or SQLite 3.25+ (older databases fall back gracefully to standard `OFFSET`).

---

## 3. Sequential Startup Warm-Up (No Cold Page-1 Stall)

Running `SUM(...)` across 3,000,000 rows on a cold disk can take 5–15 seconds.
To prevent Page 1 from stalling:
- On startup, `veloxtablegrid-sqlx` warms the **Sparse PK Anchors** and then the **unfiltered base totals** sequentially in one background task (never competing for disk I/O).
- Incoming Page 1 requests **never** launch duplicate 3M-row `SUM` scans while the warm-up is running — rows return immediately.
- Once cached, unfiltered totals are served in **0 ms**.

---

## 4. Required Composite Indexes

Create indexes **after** bulk data imports:

```sql
-- 1. Main grid order (matches baseWhere + default ORDER BY id DESC)
CREATE INDEX idx_gq_main ON guild_quests (archived_at, id DESC);

-- 2. Common filter combinations + sort order
CREATE INDEX idx_gq_filters ON guild_quests (archived_at, status_id, realm, posted_year, id DESC);

-- 3. Fast sort indexes (paired with `sortExpr` + Deferred Join)
CREATE INDEX idx_gq_kingdom ON guild_quests (archived_at, kingdom_id, id DESC);
CREATE INDEX idx_gq_bounty  ON guild_quests (archived_at, gold_bounty, id DESC);
CREATE INDEX idx_gq_rank    ON guild_quests (archived_at, rank_id, id DESC);
CREATE INDEX idx_gq_posted  ON guild_quests (archived_at, posted_on, id DESC);

-- 4. Prefix/exact search on high-cardinality code column
CREATE INDEX idx_gq_code ON guild_quests (quest_code);
```

### Use `"sortExpr"` to Sort Joined or Formatted Columns in Milliseconds
When a column displays a joined lookup value (such as `qs.code` or `qr.code`) or a formatted date (`DATE_FORMAT(...)` / `TO_CHAR(...)`), sorting directly on `sqlExpr` bypasses **Deferred Join** and forces a full filesort across millions of joined rows.

Set `"sortExpr"` to the indexed column on `baseTable`:

```json
{ "name": "status_code", "sqlExpr": "qs.code", "sortExpr": "guild_quests.status_id", "label": "Status", "colType": "badge", "align": "center" },
{ "name": "posted_on", "sqlExpr": "DATE_FORMAT(guild_quests.posted_on, '%Y-%m-%d')", "sortExpr": "guild_quests.posted_on", "label": "Posted On", "colType": "date", "align": "center" }
```

- Combining `sortExpr` + a composite index drops 3,000,000-row sorts from **~100 s** to **~5–15 ms**.
- For columns you choose not to index, set `"sortable": false` to prevent accidental full-table filesorts.

### Index Pitfalls to Avoid
- **Never wrap indexed columns in functions inside `WHERE`**:
  - Bad: `WHERE YEAR(posted_on) = 2026` (full table scan!)
  - Good: store an indexed `posted_year SMALLINT` column OR use `posted_on >= '2026-01-01' AND posted_on < '2027-01-01'`.
- **Leading-wildcard `LIKE '%term%'` on 3M+ rows**:
  - **PostgreSQL**: enable `pg_trgm` and add GIN trigram indexes (`USING gin (col gin_trgm_ops)`).
  - **MySQL / MariaDB**: use `FULLTEXT` indexes or prefix search (`LIKE 'term%'`) for instant search.

---

## 5. MySQL 8/9 + `sqlx::Any` Compatibility Tips

1. **Numeric / Money columns**: use `DOUBLE` in MySQL (or `CAST(col AS DOUBLE)` in `sqlExpr`). `sqlx::Any` maps `DOUBLE` natively to `f64`, avoiding MySQL `NEWDECIMAL` decoding issues.
2. **Date / DateTime columns**: format dates in `sqlExpr` so `sqlx::Any` receives clean UTF-8 strings:
   - MySQL: `DATE_FORMAT(guild_quests.posted_on, '%Y-%m-%d')`
   - PostgreSQL: `TO_CHAR(guild_quests.posted_on, 'YYYY-MM-DD')`
3. **Local MySQL 8/9 without SSL certificates**: if you see a TLS handshake error on localhost, append `?ssl-mode=DISABLED` to `DATABASE_URL`:
   ```powershell
   $env:DATABASE_URL = "mysql://root:@127.0.0.1:3306/test-3kk-items?ssl-mode=DISABLED"
   ```
4. **Never put HTML (`<a href>`) in SQL**: always return pure values (plus hidden ID columns with `"visible": false` if needed) and render links/buttons on the frontend via `grid.setColumnRenderers(...)`.

---

## 6. Inspecting Live SQL Timings

`veloxtablegrid-server` logs exact per-query timings so you can spot slow queries immediately:

```text
SQL query offset=2536107 limit=200 anchor=470000:6107 | data=4.12ms totals=0.00ms rows=200
```

- `anchor=none` means standard `OFFSET`; `anchor=<pk>:<delta>` confirms the Sparse PK Anchor Index accelerated the jump.
- If `data` is slow on a filtered/sorted query, run `EXPLAIN` on that filter/sort column and add a composite index.

---

## 7. Universal HTTP Contract (For Custom Backends: Laravel, Node, Go, Python, .NET)

Any backend can power `<velox-table-grid>` by exposing two endpoints:

- **`GET <schemaUrl>`** → returns `ColumnSchema[]`.
- **`POST <queryUrl>`** → receives:
  ```json
  {
    "offset": 0,
    "limit": 500,
    "cursor": null,
    "search": "aurelia",
    "smartMatch": true,
    "filters": [{ "column": "status_code", "op": "in", "values": ["OPEN", "CLEARED"] }],
    "sort": [{ "column": "id", "desc": true }],
    "includeTotals": true
  }
  ```
  and returns positional rows (no repeated JSON keys):
  ```json
  {
    "offset": 0,
    "limit": 500,
    "totalRows": 3000000,
    "filteredRows": 42150,
    "queryTimeUs": 4200,
    "columns": ["id", "kingdom_name", "gold_bounty", "status_code"],
    "rows": [[3000000, "Aurelia Citadel", 121895.41, "CLEARED"]],
    "totals": {
      "count": 42150,
      "sums": { "supply_cost": 18200000, "gold_bounty": 24900000, "net_gold": 6700000 },
      "computed": { "roi_pct": 26.9 }
    },
    "nextCursor": "2999501"
  }
  ```
