<p align="right">
  🌐 <strong>English</strong> | <a href="FRONTEND_GUIDE.es.md">Español</a>
</p>

# VeloxTableGrid — Frontend Integration & Customization Guide

`@veloxtablegrid/web` is **100% framework-agnostic**. It only renders the high-speed virtualized grid itself — you keep full control over your own toolbar, dropdowns (DDB / multiselects), search bar, action buttons, modals, and theme in **Laravel/Blade, React, Vue, Angular, Svelte, plain HTML, or Electron**.

---

## 1. Installation / Embedding

### Option A: Single-File Self-Contained Bundle (Laravel, PHP, Plain HTML, CDN)
Build once with `pnpm run build:lib` inside `packages/veloxtablegrid-web`, then copy `dist-lib/veloxtablegrid.umd.js` and `dist-lib/web.css` into your project's public assets (the Web Worker is bundled inline — zero extra files needed):

```html
<link rel="stylesheet" href="/vendor/veloxtablegrid/web.css" />
<script src="/vendor/veloxtablegrid/veloxtablegrid.umd.js"></script>

<div style="height: 75vh;">
  <velox-table-grid
    id="questsGrid"
    api-url="http://127.0.0.1:8088"
    mode="http-binary"
    scroll-mode="paginated"
    page-size="500"
    currency="USD"
    locale="en-US"
    credentials="same-origin"
  ></velox-table-grid>
</div>

<script>
  VeloxTableGrid.registerVeloxTableGrid();
  const grid = document.getElementById('questsGrid');
</script>
```

### Option B: ES Module Import (Vite, React, Vue, TypeScript)
```ts
import { registerVeloxTableGrid, VeloxTableGrid } from '@veloxtablegrid/web';
import '@veloxtablegrid/web/styles.css';

// Either register <velox-table-grid> Web Component:
registerVeloxTableGrid();

// Or mount programmatically into any container element:
const grid = new VeloxTableGrid({
  container: document.getElementById('gridContainer')!,
  schemaUrl: '/api/quests/schema',
  queryUrl: '/api/quests/query',
  mode: 'http-json',
  scrollMode: 'paginated',
  pageSize: 500,
  headers: { 'X-CSRF-TOKEN': csrfToken },
  credentials: 'same-origin',
  locale: 'en-US',
  currency: 'USD',
});
```

---

## 2. HTML Attributes & Options Reference

| HTML Attribute | JS Option | Default | Description |
| --- | --- | --- | --- |
| `api-url` | `apiUrl` | `http://127.0.0.1:8088` | Base URL (auto-derives `/api/v1/schema` and `/api/v1/query`). |
| `schema-url` | `schemaUrl` | — | Explicit schema endpoint URL (overrides `api-url`). |
| `query-url` | `queryUrl` | — | Explicit query endpoint URL (overrides `api-url`). |
| `mode` | `mode` | `local` | `'http-binary'` (VTG1), `'http-json'`, or `'local'` (in-browser benchmark). |
| `scroll-mode` | `scrollMode` | `paginated` | `'paginated'` (solid scroll per page) or `'virtual'` (infinite scroll). |
| `page-size` | `pageSize` | `500` | Rows per page in `paginated` mode. |
| `credentials` | `credentials` | `same-origin` | Fetch credentials (`'same-origin'`, `'include'`, `'omit'`). |
| `locale` | `locale` | `en-US` | Number & currency formatting locale. |
| `currency` | `currency` | `USD` | ISO 4217 currency code (`USD`, `EUR`, `GBP`, etc.). |

---

## 3. Wiring Your Own Dropdowns (DDB / Multiselect) & Filters

Use `grid.setFilters(FilterClause[])` from any `<select>`, Bootstrap Selectpicker, Select2, React state, or Vue `v-model`.

Supported operators (`op`): `'eq' | 'neq' | 'in' | 'contains' | 'gt' | 'gte' | 'lt' | 'lte' | 'between'`.

```js
// Example: Bootstrap Selectpicker / native multiselect DDBs
function syncFilters() {
  const filters = [];

  const statuses = getSelectedValues('#statusFilter'); // e.g. ['OPEN', 'CLEARED']
  if (statuses.length && !statuses.includes('0')) {
    filters.push({ column: 'status_code', op: 'in', values: statuses });
  }

  const years = getSelectedValues('#yearFilter'); // e.g. ['2026']
  if (years.length && !years.includes('0')) {
    filters.push({ column: 'year', op: 'in', values: years });
  }

  const minBounty = document.getElementById('minBountyInput')?.value;
  if (minBounty) {
    filters.push({ column: 'gold_bounty', op: 'gte', values: [minBounty] });
  }

  // Date range example
  if (dateFrom && dateTo) {
    filters.push({ column: 'posted_on', op: 'between', values: [dateFrom, dateTo] });
  }

  grid.setFilters(filters);
}
```

---

## 4. Wiring Your Own Search Input, Smart Match & `searchColumns`

Pass an optional 3rd argument `searchColumns` to restrict search to specific columns (useful when your UI lets the user choose which columns to search):

```js
let timer;
const searchInput = document.getElementById('mySearch');
const smartToggle = document.getElementById('mySmartMatch');

function triggerSearch() {
  clearTimeout(timer);
  timer = setTimeout(() => {
    // Search across all searchable columns defined in schema:
    grid.setSearch(searchInput.value, smartToggle.checked);

    // Or restrict search to specific columns only:
    // grid.setSearch(searchInput.value, smartToggle.checked, ['id', 'quest_code', 'kingdom_name']);
  }, 150);
}

searchInput.addEventListener('input', triggerSearch);
smartToggle.addEventListener('change', triggerSearch);
```

---

## 5. Custom Cell Renderers (`<a href>`, Buttons, Icons, Hidden Columns)

Keep SQL and API responses **pure data** — render links, buttons, tooltips, or status icons cleanly in the frontend using `grid.setColumnRenderers(...)`. Returning a DOM `Node` avoids XSS automatically:

```js
grid.setColumnRenderers({
  id: (value) => {
    const a = document.createElement('a');
    a.href = `/quests/${value}`;
    a.className = 'vtg-cell-link';
    a.textContent = `#${value}`;
    a.onclick = (e) => {
      e.preventDefault();
      e.stopPropagation(); // prevent row selection when clicking the link
      openQuestModal(value);
    };
    return a;
  },

  // Access a hidden column (e.g. kingdom_id) from the same row
  kingdom_name: (value, row, _colName, columns) => {
    const kingdomId = row[columns.indexOf('kingdom_id')];
    const a = document.createElement('a');
    a.href = `/kingdoms/${kingdomId}`;
    a.className = 'vtg-cell-link';
    a.textContent = String(value ?? '');
    a.onclick = (e) => e.stopPropagation();
    return a;
  },
});
```

---

## 6. Auth Headers (CSRF / JWT), Events & Programmatic Control

```js
// Dynamic headers (CSRF token, Bearer JWT, API keys)
grid.setHeaders({
  'X-CSRF-TOKEN': document.querySelector('meta[name="csrf-token"]')?.content || '',
  'Authorization': `Bearer ${token}`,
});

// Listen to telemetry (query time, totals, row counts, active page)
grid.addEventListener('vtg:telemetry', (e) => {
  const { totalRows, filteredRows, queryTimeMs, totals } = e.detail;
  console.log({ totalRows, filteredRows, queryTimeMs, totals });
});

// Listen to row selection (single click or Ctrl/Cmd + click)
grid.addEventListener('vtg:selection', (e) => {
  const selectedIds = e.detail;
  console.log('Selected IDs:', selectedIds);
});

// Programmatic navigation & UI helpers
grid.setScrollMode('paginated');    // or 'virtual'
grid.setPageSize(250);              // 50..2000
grid.goToPage(10);                  // jump to page 10
grid.jumpToRatio(0.5);              // jump to 50% of dataset
grid.toggleColumnVisibilityMenu();  // open/close column chooser
```

---

## 7. Customizing Styles & Themes (Zero Global Conflicts)

`dist-lib/web.css` is **100% scoped inside `.vtg-grid-root`** — it contains **zero** global `html`, `body`, or `*` rules, so it will never conflict with Bootstrap, Tailwind, Material UI, or your app's stylesheet.

You have **3 levels of styling freedom**:

1. **Use the built-in Light or Dark theme**:
   ```html
   <!-- Dark theme (default) -->
   <velox-table-grid api-url="..."></velox-table-grid>

   <!-- Built-in Light theme -->
   <velox-table-grid class="vtg-theme-light" api-url="..."></velox-table-grid>
   ```
2. **Customize colors via `--vtg-*` CSS variables** (or override any `.vtg-*` class):
   ```css
   .vtg-grid-root {
     --vtg-bg: #ffffff;
     --vtg-surface: #ffffff;
     --vtg-surface-alt: #f8fafc;
     --vtg-header-bg: #f1f5f9;
     --vtg-border: #cbd5e1;
     --vtg-text: #0f172a;
     --vtg-muted: #64748b;
     --vtg-accent: #2563eb;
     --vtg-link: #2563eb;
   }
   ```
3. **100% Custom / Headless CSS**: omit `web.css` completely and style `.vtg-grid-root`, `.vtg-header-row`, `.vtg-hcell`, `.vtg-viewport`, `.vtg-spacer`, `.vtg-rows-layer`, `.vtg-row`, `.vtg-cell`, and `.vtg-footer` using your own CSS framework (Tailwind, Bootstrap, SCSS).
