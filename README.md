<p align="right">
  🌐 <strong>English</strong> | <a href="README.es.md">Español</a>
</p>

# ⚡ VeloxTableGrid (`VTG⚡`)

Open-source high-performance data grid engine built in **Rust + WebAssembly + TypeScript** to handle **millions of rows × 15+ columns** with millisecond latency across web apps (Laravel, React, Vue, Angular, vanilla HTML), desktop apps (Electron), and mobile WebViews.

## Architecture

```
veloxtablegrid/
├── crates/
│   ├── veloxtablegrid-core/     # Columnar SoA engine, Rayon parallel scan, SQL query builder (Deferred Join + Keyset), VTG1 binary codec
│   ├── veloxtablegrid-sqlx/     # Async SQL adapter (PostgreSQL, MySQL/MariaDB, SQLite) + 3M-row MySQL benchmark seeder
│   ├── veloxtablegrid-server/   # Ultra-low-latency Axum HTTP + VTG1 binary API server
│   └── veloxtablegrid-wasm/     # WebAssembly LRU block cache & VTG1 binary decoder
├── packages/
│   └── veloxtablegrid-web/      # Self-contained TypeScript SDK (@veloxtablegrid/web) with inline Web Worker + <velox-table-grid>
├── examples/configs/            # Declarative SQL table config examples (MySQL, PostgreSQL)
└── docs/
    ├── DATABASE_GUIDE.md        # Production SQL tuning, indexing, MySQL 8/9 tips & HTTP contract
    └── FRONTEND_GUIDE.md        # Custom DDBs/filters, searchColumns, renderers, events & theming
```

## Key Features
- **Optional Pagination (`paginated`) & Infinite Virtual Scroll (`virtual`)**: solid zero-blank scrolling inside any page (50–1,000+ rows/page) or seamless virtual scrolling across 10,000,000+ rows with proactive block prefetching, 60 ms scroll debounce, and skeleton placeholders.
- **Fixed DOM Pool**: only ~30–40 row DOM nodes exist at any time regardless of dataset size.
- **SQL Acceleration for 3M+ Rows**:
  - **Deferred Join** (fetches only the visible page's PKs from the B-Tree index first, then runs `LEFT JOIN`s only on those 500 rows).
  - **Sparse PK Anchor Index** (~2.4 KB RAM for 3M rows, 1 anchor every 10,000 rows — turns `OFFSET 2,536,107` into `WHERE id <= anchor AND OFFSET 6,107`).
  - **Sequential Background Warm-up** (pre-computes PK anchors and unfiltered totals without blocking Page 1).
- **Compact Binary Wire Format (`VTG1`)**: 3–5× smaller than JSON with zero `JSON.parse` overhead.
- **Single-File Embeddable Frontend**: `pnpm run build:lib` bundles the Web Worker **inline** (`~11 kB gzip` total) with configurable `schemaUrl`, `queryUrl`, `headers` (CSRF/Bearer), `credentials`, `locale`, `currency`, and custom `columnRenderers` (for `<a href>` links, buttons, badges).

---

## Pre-built Binaries & Web Bundle (No Rust or Node Required)

Download ready-to-run binaries for **Windows, Linux, and macOS** (`veloxtablegrid-server`) plus the standalone embeddable frontend bundle (`veloxtablegrid-web-dist`) from **[GitHub Releases](https://github.com/felixlares/VeloxTableGrid/releases)**.

1. Extract `veloxtablegrid-server-<your-os>` from the latest release.
2. Copy `.env.example` to `.env` and set your `DATABASE_URL` and `VTG_TABLE_CONFIG` (sample configs are included in `examples/configs/`).
3. Run `.\veloxtablegrid-server.exe` (Windows) or `./veloxtablegrid-server` (Linux/macOS), then include `web.css` and `veloxtablegrid.umd.js` from `veloxtablegrid-web-dist` in your web app pointing to `http://127.0.0.1:8088` *(serve your HTML over `http://` or `https://`, as browsers block Web Workers on `file://`)*.

---

## Quick Start 1: Local Web Demo (1M–3M rows in Web Worker)

```powershell
cd packages\veloxtablegrid-web
pnpm install
pnpm dev
```

Build the self-contained distributable library (`dist-lib/veloxtablegrid.umd.js`, `veloxtablegrid.es.js`, `web.css`):

```powershell
pnpm run build:lib
```

---

## Quick Start 2: Native Rust Server + Real MySQL / PostgreSQL / SQLite (3M-Row Benchmark)

Install Rust from https://rustup.rs (`winget install Rustlang.Rustup`).

### Option A: Seed & Benchmark 3,000,000 Rows in MySQL 8/9

```powershell
# 1. Copy .env.example to .env and adjust DATABASE_URL
Copy-Item .env.example .env

# 2. Populate an empty MySQL database with 3,000,000 rows + composite indexes
$env:DATABASE_URL = "mysql://root:@127.0.0.1:3306/test-3kk-items"
$env:VTG_SEED_ROWS = "3000000"
cargo run --release -p veloxtablegrid-sqlx --bin seed_mysql

# 3. Start the Rust Axum server (automatically loads .env; shell/Docker env vars take priority)
cargo run --release -p veloxtablegrid-server
```

Wait for the startup warm-up logs:
- `SQLx table ready: 3000000 total rows`
- `Built 300 sparse PK anchors (stride 10000) ... — deep random jumps accelerated!`
- `Pre-warmed base totals for 3000000 rows ... — initial totals cached!`

Then open `http://localhost:5173`, switch **Engine** to **HTTP Server (VTG1 Binary)** (or **HTTP Server (JSON)**), and watch per-query timings in the Rust terminal (`data=...ms totals=...ms`).

> **Important for fast SQL queries**: Always set `"baseTable"` in your `VTG_TABLE_CONFIG` JSON and create composite indexes on your table. See **[docs/DATABASE_GUIDE.md](docs/DATABASE_GUIDE.md)** for the full production checklist.

### Option B: Zero-Config In-Memory Columnar Benchmark (No DB required)

```powershell
$env:VTG_ROWS = "2000000"
cargo run --release -p veloxtablegrid-server
```

---

## Embedding in Any Web Project (Laravel, React, Vue, HTML, Electron)

```html
<link rel="stylesheet" href="/vendor/veloxtablegrid/web.css" />
<script src="/vendor/veloxtablegrid/veloxtablegrid.umd.js"></script>

<velox-table-grid
  id="myGrid"
  api-url="http://127.0.0.1:8088"
  mode="http-binary"
  scroll-mode="paginated"
  page-size="500"
  currency="USD"
  locale="en-US"
></velox-table-grid>

<script>
  VeloxTableGrid.registerVeloxTableGrid();
  const grid = document.getElementById('myGrid');

  // Optional: pass auth/CSRF headers (e.g. Laravel, Django, JWT APIs)
  grid.setHeaders({ 'X-CSRF-TOKEN': document.querySelector('meta[name="csrf-token"]')?.content || '' });

  // Optional: render links/actions safely in the frontend (keep SQL pure data!)
  grid.setColumnRenderers({
    id: (value) => {
      const a = document.createElement('a');
      a.href = `/quests/${value}`;
      a.textContent = `#${value}`;
      a.onclick = (e) => e.stopPropagation();
      return a;
    },
  });
</script>
```

---

## Commercial Support, Pro Features & Custom Integration

Need **commercial support**, **Pro features** (high-speed Rust CSV/Excel export, inline editing, framework adapters), or **custom integration** for slow multi-million-row tables in your app (Laravel, React, Vue, Node, MySQL/PostgreSQL)?

📩 Contact me at: **felixlares@gmail.com**

---

## License

Licensed under the [MIT License](LICENSE).
