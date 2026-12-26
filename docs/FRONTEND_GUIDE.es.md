<p align="right">
  🌐 <a href="FRONTEND_GUIDE.md">English</a> | <strong>Español</strong>
</p>

# VeloxTableGrid — Guía de Integración y Personalización Frontend

`@veloxtablegrid/web` es **100% agnóstico al framework**. Solo renderiza la grilla virtualizada de alto rendimiento — tú mantienes el control total sobre tu propio toolbar, tus DDB (dropdowns / multiselects), barra de búsqueda, botones de acción, modales y colores en **Laravel/Blade, React, Vue, Angular, Svelte, HTML puro o Electron**.

---

## 1. Instalación / Inclusión

### Opción A: Bundle autocontenido en un solo archivo (Laravel, PHP, HTML puro, CDN)
Compila una vez con `pnpm run build:lib` dentro de `packages/veloxtablegrid-web` y copia `dist-lib/veloxtablegrid.umd.js` + `dist-lib/web.css` a la carpeta pública de tu proyecto (el Web Worker ya va embebido *inline*, sin archivos extra):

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

### Opción B: Import ES Module (Vite, React, Vue, TypeScript)
```ts
import { registerVeloxTableGrid, VeloxTableGrid } from '@veloxtablegrid/web';
import '@veloxtablegrid/web/styles.css';

// Registrar el Web Component <velox-table-grid>:
registerVeloxTableGrid();

// O instanciarlo programáticamente en cualquier contenedor:
const grid = new VeloxTableGrid({
  container: document.getElementById('gridContainer')!,
  schemaUrl: '/api/quests/schema',
  queryUrl: '/api/quests/query',
  mode: 'http-json',
  scrollMode: 'paginated',
  pageSize: 500,
  headers: { 'X-CSRF-TOKEN': csrfToken },
  credentials: 'same-origin',
  locale: 'es-ES',
  currency: 'USD',
});
```

---

## 2. Referencia de Atributos HTML y Opciones

| Atributo HTML | Opción JS | Por defecto | Descripción |
| --- | --- | --- | --- |
| `api-url` | `apiUrl` | `http://127.0.0.1:8088` | URL base (deriva `/api/v1/schema` y `/api/v1/query`). |
| `schema-url` | `schemaUrl` | — | URL explícita del esquema (sobrescribe `api-url`). |
| `query-url` | `queryUrl` | — | URL explícita de consultas (sobrescribe `api-url`). |
| `mode` | `mode` | `local` | `'http-binary'` (VTG1), `'http-json'` o `'local'` (benchmark en navegador). |
| `scroll-mode` | `scrollMode` | `paginated` | `'paginated'` (scroll sólido por página) o `'virtual'` (scroll infinito). |
| `page-size` | `pageSize` | `500` | Filas por página en modo `paginated`. |
| `credentials` | `credentials` | `same-origin` | Credenciales fetch (`'same-origin'`, `'include'`, `'omit'`). |
| `locale` | `locale` | `en-US` | Formato regional de números y moneda. |
| `currency` | `currency` | `USD` | Código ISO 4217 de moneda (`USD`, `EUR`, `GBP`, etc.). |

---

## 3. Conectar tus propios DDB (Dropdowns / Multiselect) y Filtros

Usa `grid.setFilters(FilterClause[])` desde cualquier `<select>`, Bootstrap Selectpicker, Select2, estado de React o `v-model` de Vue.

Operadores soportados (`op`): `'eq' | 'neq' | 'in' | 'contains' | 'gt' | 'gte' | 'lt' | 'lte' | 'between'`.

```js
// Ejemplo: DDBs con Bootstrap Selectpicker o select múltiple nativo
function syncFilters() {
  const filters = [];

  const statuses = getSelectedValues('#statusFilter'); // ej. ['OPEN', 'CLEARED']
  if (statuses.length && !statuses.includes('0')) {
    filters.push({ column: 'status_code', op: 'in', values: statuses });
  }

  const years = getSelectedValues('#yearFilter'); // ej. ['2026']
  if (years.length && !years.includes('0')) {
    filters.push({ column: 'year', op: 'in', values: years });
  }

  const minBounty = document.getElementById('minBountyInput')?.value;
  if (minBounty) {
    filters.push({ column: 'gold_bounty', op: 'gte', values: [minBounty] });
  }

  // Ejemplo de rango de fechas
  if (dateFrom && dateTo) {
    filters.push({ column: 'posted_on', op: 'between', values: [dateFrom, dateTo] });
  }

  grid.setFilters(filters);
}
```

---

## 4. Conectar tu propio Buscador, Smart Match y `searchColumns`

Puedes pasar un 3er parámetro opcional `searchColumns` para limitar la búsqueda solo a las columnas que el usuario elija en tu interfaz:

```js
let timer;
const searchInput = document.getElementById('mySearch');
const smartToggle = document.getElementById('mySmartMatch');

function triggerSearch() {
  clearTimeout(timer);
  timer = setTimeout(() => {
    // Buscar en todas las columnas searchable del esquema:
    grid.setSearch(searchInput.value, smartToggle.checked);

    // O limitar la búsqueda a columnas específicas:
    // grid.setSearch(searchInput.value, smartToggle.checked, ['id', 'quest_code', 'kingdom_name']);
  }, 150);
}

searchInput.addEventListener('input', triggerSearch);
smartToggle.addEventListener('change', triggerSearch);
```

---

## 5. Renderers Personalizados (`<a href>`, Botones, Íconos, Columnas Ocultas)

Mantén SQL y el backend devolviendo **datos puros** — renderiza links, botones, tooltips o íconos en el frontend con `grid.setColumnRenderers(...)`. Devolver un nodo DOM (`Node`) previene XSS automáticamente:

```js
grid.setColumnRenderers({
  id: (value) => {
    const a = document.createElement('a');
    a.href = `/quests/${value}`;
    a.className = 'vtg-cell-link';
    a.textContent = `#${value}`;
    a.onclick = (e) => {
      e.preventDefault();
      e.stopPropagation(); // evita seleccionar la fila al hacer clic en el link
      openQuestModal(value);
    };
    return a;
  },

  // Leer una columna oculta (ej. kingdom_id) de la misma fila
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

## 6. Headers de Autenticación (CSRF / JWT), Eventos y Control Programático

```js
// Headers dinámicos (CSRF token, Bearer JWT, API keys)
grid.setHeaders({
  'X-CSRF-TOKEN': document.querySelector('meta[name="csrf-token"]')?.content || '',
  'Authorization': `Bearer ${token}`,
});

// Escuchar telemetría (tiempo de consulta, totales, conteos, página actual)
grid.addEventListener('vtg:telemetry', (e) => {
  const { totalRows, filteredRows, queryTimeMs, totals } = e.detail;
  console.log({ totalRows, filteredRows, queryTimeMs, totals });
});

// Escuchar selección de filas (clic simple o Ctrl/Cmd + clic)
grid.addEventListener('vtg:selection', (e) => {
  const selectedIds = e.detail;
  console.log('IDs seleccionados:', selectedIds);
});

// Navegación y utilidades programáticas
grid.setScrollMode('paginated');    // o 'virtual'
grid.setPageSize(250);              // 50..2000
grid.goToPage(10);                  // saltar a la página 10
grid.jumpToRatio(0.5);              // saltar al 50% del dataset
grid.toggleColumnVisibilityMenu();  // abrir/cerrar selector de columnas
```

---

## 7. Personalizar Estilos y Temas (Cero Colisiones Globales)

`dist-lib/web.css` está **100% encapsulado dentro de `.vtg-grid-root`** — no contiene **ninguna** regla global en `html`, `body` ni `*`, por lo que nunca pisa los estilos de Bootstrap, Tailwind, Material UI ni de tu aplicación.

Tienes **3 niveles de libertad de diseño**:

1. **Usar el tema Oscuro o Claro integrado**:
   ```html
   <!-- Tema oscuro (por defecto) -->
   <velox-table-grid api-url="..."></velox-table-grid>

   <!-- Tema claro integrado -->
   <velox-table-grid class="vtg-theme-light" api-url="..."></velox-table-grid>
   ```
2. **Personalizar colores con variables `--vtg-*`** (o sobrescribir cualquier clase `.vtg-*`):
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
3. **CSS 100% propio (sin importar `web.css`)**: puedes omitir `web.css` por completo y estilizar `.vtg-grid-root`, `.vtg-header-row`, `.vtg-hcell`, `.vtg-viewport`, `.vtg-spacer`, `.vtg-rows-layer`, `.vtg-row`, `.vtg-cell` y `.vtg-footer` directamente con Tailwind, Bootstrap o tu propio SCSS.
