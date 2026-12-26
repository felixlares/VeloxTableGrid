import './grid.css';
import './demo.css';
import { registerVeloxTableGrid, VeloxTableGridElement } from './web-component';
import type { EngineMode, FilterClause, ScrollMode, TelemetryStats } from './types';

const grid = document.getElementById('mainGrid') as VeloxTableGridElement;
const scrollMode = document.getElementById('scrollMode') as HTMLSelectElement;
const engineMode = document.getElementById('engineMode') as HTMLSelectElement;
const localRowCount = document.getElementById('localRowCount') as HTMLSelectElement;
const filterStatusFast = document.getElementById('filterStatusFast') as HTMLSelectElement;
const filterStatus = document.getElementById('filterStatus') as HTMLSelectElement;
const filterRealm = document.getElementById('filterRealm') as HTMLSelectElement;
const filterYear = document.getElementById('filterYear') as HTMLSelectElement;
const globalSearch = document.getElementById('globalSearch') as HTMLInputElement;
const smartMatch = document.getElementById('smartMatch') as HTMLInputElement;

const hudSource = document.getElementById('hudSource')!;
const hudTotal = document.getElementById('hudTotal')!;
const hudFiltered = document.getElementById('hudFiltered')!;
const hudQueryMs = document.getElementById('hudQueryMs')!;
const hudDomRows = document.getElementById('hudDomRows')!;
const hudBlocks = document.getElementById('hudBlocks')!;
const hudSelected = document.getElementById('hudSelected')!;

const intFmt = new Intl.NumberFormat('en-US');

function updateSourceBadge(stats: TelemetryStats) {
  hudSource.className = '';
  const modeLabel =
    stats.mode === 'http-binary'
      ? 'VTG1 Binary'
      : stats.mode === 'http-json'
        ? 'HTTP JSON'
        : 'Local Worker';

  if (stats.status === 'loading') {
    hudSource.textContent = `Loading (${modeLabel})...`;
    return;
  }
  if (stats.status === 'error') {
    hudSource.textContent = `ERROR (${modeLabel})`;
    hudSource.classList.add('vtg-src-error');
    return;
  }
  if (stats.mode === 'local') {
    hudSource.textContent = 'Local Columnar Worker';
    hudSource.classList.add('vtg-src-local');
    return;
  }
  if (stats.backendEngine === 'veloxtablegrid-rust-sqlx') {
    hudSource.textContent = `SQL DB (${modeLabel})`;
    hudSource.classList.add('vtg-src-db');
  } else if (stats.backendEngine === 'veloxtablegrid-rust-columnar') {
    hudSource.textContent = `Server In-Memory — NO DB (${modeLabel})`;
    hudSource.classList.add('vtg-src-warn');
  } else {
    hudSource.textContent = `HTTP Remote (${modeLabel})`;
    hudSource.classList.add('vtg-src-db');
  }
}

grid.addEventListener('vtg:telemetry', (e: Event) => {
  const stats = (e as CustomEvent<TelemetryStats>).detail;
  updateSourceBadge(stats);
  if (stats.status !== 'ready') {
    hudTotal.textContent = '—';
    hudFiltered.textContent = '—';
    hudQueryMs.textContent = '—';
    hudDomRows.textContent = `${stats.domRows} nodes`;
    hudBlocks.textContent = '0';
    hudSelected.textContent = '0';
    return;
  }
  hudTotal.textContent = intFmt.format(stats.totalRows);
  hudFiltered.textContent = stats.totalsPending ? 'Calculating...' : intFmt.format(stats.filteredRows);
  hudQueryMs.textContent = `${stats.queryTimeMs.toFixed(2)} ms`;
  hudDomRows.textContent = `${stats.domRows} nodes`;
  hudBlocks.textContent = `${stats.cachedBlocks}`;
  hudSelected.textContent = `${stats.selectedCount}`;
});

// Sync initial attributes with the browser's current <select> values BEFORE registering
// the custom element so page reloads never silently boot "local" when "http-binary" is selected.
grid.setAttribute('mode', engineMode.value);
grid.setAttribute('scroll-mode', scrollMode.value);
grid.setAttribute('local-rows', localRowCount.value);
localRowCount.disabled = engineMode.value !== 'local';

registerVeloxTableGrid();

grid.setColumnRenderers({
  id: (value) => {
    const a = document.createElement('a');
    a.href = `#quest-${value}`;
    a.className = 'vtg-cell-link';
    a.textContent = `#${intFmt.format(Number(value))}`;
    a.onclick = (e) => {
      e.preventDefault();
      e.stopPropagation();
      alert(`Has abierto la quest id ${value}`);
    };
    return a;
  },
});

function applyFilters() {
  const filters: FilterClause[] = [];
  if (filterStatusFast.value) {
    filters.push({ column: 'status_id', op: 'in', values: [filterStatusFast.value] });
  } else if (filterStatus.value) {
    filters.push({ column: 'status_code', op: 'in', values: [filterStatus.value] });
  }
  if (filterRealm.value) {
    filters.push({ column: 'realm', op: 'in', values: [filterRealm.value] });
  }
  if (filterYear.value) {
    filters.push({ column: 'year', op: 'in', values: [filterYear.value] });
  }
  grid.setFilters(filters);
}

scrollMode.addEventListener('change', () => {
  grid.setScrollMode(scrollMode.value as ScrollMode);
});

engineMode.addEventListener('change', () => {
  localRowCount.disabled = engineMode.value !== 'local';
  grid.setEngineMode(engineMode.value as EngineMode, Number(localRowCount.value));
});

localRowCount.addEventListener('change', () => {
  if (engineMode.value === 'local') {
    grid.setEngineMode('local', Number(localRowCount.value));
  }
});

filterStatusFast.addEventListener('change', () => {
  if (filterStatusFast.value) filterStatus.value = '';
  applyFilters();
});
filterStatus.addEventListener('change', () => {
  if (filterStatus.value) filterStatusFast.value = '';
  applyFilters();
});
filterRealm.addEventListener('change', applyFilters);
filterYear.addEventListener('change', applyFilters);

let searchTimer: number | undefined;
function triggerSearch() {
  clearTimeout(searchTimer);
  searchTimer = window.setTimeout(() => {
    grid.setSearch(globalSearch.value, smartMatch.checked);
  }, 120);
}
globalSearch.addEventListener('input', triggerSearch);
smartMatch.addEventListener('change', triggerSearch);

document.getElementById('btnRefresh')!.addEventListener('click', () => {
  grid.refresh();
});

document.getElementById('btnReset')!.addEventListener('click', () => {
  filterStatusFast.value = '';
  filterStatus.value = '';
  filterRealm.value = '';
  filterYear.value = '';
  globalSearch.value = '';
  smartMatch.checked = true;
  grid.resetGrid();
});

document.getElementById('btnColVis')!.addEventListener('click', () => {
  grid.toggleColumnVisibilityMenu();
});

document.getElementById('btnJumpMid')!.addEventListener('click', () => {
  grid.jumpToRatio(0.5);
});

document.getElementById('btnJumpEnd')!.addEventListener('click', () => {
  grid.jumpToRatio(1.0);
});
