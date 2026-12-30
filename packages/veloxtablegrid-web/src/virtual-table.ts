import TableWorker from './table.worker?worker&inline';
import { VERSION } from './version';
import type {
  CellRenderer,
  CellValue,
  ColumnSchema,
  EngineMode,
  FilterClause,
  QueryRequest,
  QueryResponse,
  ScrollMode,
  SortSpec,
  TelemetryStats,
  VeloxTableGridOptions,
  TotalsSummary,
} from './types';

const MAX_BROWSER_SCROLL_PX = 10_000_000;

export class VeloxTableGrid {
  public static readonly VERSION: string = VERSION;

  private container: HTMLElement;
  private worker: Worker;
  private apiUrl: string;
  private schemaUrl?: string;
  private queryUrl?: string;
  private headers: Record<string, string>;
  private credentials: RequestCredentials;
  private mode: EngineMode;
  private scrollMode: ScrollMode;
  private pageSize: number;
  private pageSizeOptions: number[];
  private currentPage = 1;
  private localRowCount: number;
  private rowHeight: number;
  private blockSize: number;
  private maxCachedBlocks: number;
  private storageKey: string;
  private moneyFmt: Intl.NumberFormat;
  private intFmt: Intl.NumberFormat;
  private columnRenderers: Record<string, CellRenderer>;
  private onTelemetry?: (stats: TelemetryStats) => void;
  private onSelectionChange?: (ids: (string | number)[]) => void;

  private schema: ColumnSchema[] = [];
  private columnOrder: string[] = [];
  private hiddenColumns = new Set<string>();
  private sort: SortSpec[] = [{ column: 'id', desc: true }];
  private filters: FilterClause[] = [];
  private search = '';
  private smartMatch = true;
  private searchColumns?: string[];

  private totalRows = 0;
  private filteredRows = 0;
  private hasExactFilteredCount = false;
  private totals: TotalsSummary | null = null;
  private totalsPending = false;
  private lastQueryTimeMs = 0;
  private cachedBlocks = 0;

  // Viewport & DOM pool state
  private viewportEl!: HTMLDivElement;
  private spacerEl!: HTMLDivElement;
  private headerRowEl!: HTMLDivElement;
  private rowsLayerEl!: HTMLDivElement;
  private stateOverlayEl!: HTMLDivElement;
  private footerEl!: HTMLDivElement;
  private colVisMenuEl!: HTMLDivElement;
  private rowPool: HTMLDivElement[] = [];
  private poolSize = 0;

  // Multi-block main-thread LRU cache (for zero-blank virtual scroll)
  private loadedBlocks = new Map<number, CellValue[][]>();
  private inflightBlocks = new Set<number>();
  private currentCols: string[] = [];

  // Paginated page buffer (100% solid scroll inside the page)
  private pageRows: CellValue[][] = [];

  private selectedIds = new Set<string | number>();
  private initEpoch = 0;
  private queryEpoch = 0;
  private engineReady = false;
  private engineStatus: 'loading' | 'ready' | 'error' = 'loading';
  private backendEngine = '';
  private errorMessage: string | null = null;
  private reqCounter = 0;
  private rafScrollId: number | null = null;
  private scrollFetchTimer: number | null = null;
  private queryLoadingTimer: number | null = null;
  private queryElapsedTimer: number | null = null;
  private queryStartedAt = 0;
  private dragColName: string | null = null;

  constructor(options: VeloxTableGridOptions) {
    this.container = options.container;
    this.apiUrl = options.apiUrl || 'http://127.0.0.1:8088';
    this.schemaUrl = options.schemaUrl;
    this.queryUrl = options.queryUrl;
    this.headers = options.headers || {};
    this.credentials = options.credentials || 'same-origin';
    this.mode = options.mode || 'local';
    this.scrollMode = options.scrollMode || 'paginated';
    this.pageSize = options.pageSize || 500;
    this.pageSizeOptions = options.pageSizeOptions || [50, 100, 250, 500, 1000];
    this.localRowCount = options.localRowCount || 1_000_000;
    this.rowHeight = options.rowHeight || 32;
    this.blockSize = options.blockSize || 200;
    this.maxCachedBlocks = options.maxCachedBlocks || 32;
    this.storageKey = options.storageKey || 'veloxtablegrid-prefs';
    const locale = options.locale || 'en-US';
    const currency = options.currency || 'USD';
    this.moneyFmt = new Intl.NumberFormat(locale, {
      style: 'currency',
      currency,
      maximumFractionDigits: 2,
    });
    this.intFmt = new Intl.NumberFormat(locale);
    this.columnRenderers = options.columnRenderers || {};
    this.onTelemetry = options.onTelemetry;
    this.onSelectionChange = options.onSelectionChange;

    this.buildShellDOM();
    this.worker = new TableWorker();
    this.worker.onmessage = (e) => this.handleWorkerMessage(e.data);
    this.initEngine();
  }

  private buildShellDOM(): void {
    this.container.innerHTML = '';
    this.container.classList.add('vtg-grid-root');
    this.container.setAttribute('data-velox-product', 'VeloxTableGrid');
    this.container.setAttribute('data-velox-version', VERSION);

    const headerWrap = document.createElement('div');
    headerWrap.className = 'vtg-header-wrap';
    this.headerRowEl = document.createElement('div');
    this.headerRowEl.className = 'vtg-header-row';
    headerWrap.appendChild(this.headerRowEl);

    const viewportWrap = document.createElement('div');
    viewportWrap.className = 'vtg-viewport-wrap';

    this.viewportEl = document.createElement('div');
    this.viewportEl.className = 'vtg-viewport';

    this.spacerEl = document.createElement('div');
    this.spacerEl.className = 'vtg-spacer';

    this.rowsLayerEl = document.createElement('div');
    this.rowsLayerEl.className = 'vtg-rows-layer';

    this.spacerEl.appendChild(this.rowsLayerEl);
    this.viewportEl.appendChild(this.spacerEl);

    this.stateOverlayEl = document.createElement('div');
    this.stateOverlayEl.className = 'vtg-state-overlay vtg-hidden';

    viewportWrap.appendChild(this.viewportEl);
    viewportWrap.appendChild(this.stateOverlayEl);

    this.footerEl = document.createElement('div');
    this.footerEl.className = 'vtg-footer';

    this.colVisMenuEl = document.createElement('div');
    this.colVisMenuEl.className = 'vtg-colvis-menu vtg-hidden';

    this.container.appendChild(headerWrap);
    this.container.appendChild(viewportWrap);
    this.container.appendChild(this.footerEl);
    this.container.appendChild(this.colVisMenuEl);

    this.viewportEl.addEventListener('scroll', () => {
      headerWrap.scrollLeft = this.viewportEl.scrollLeft;
      if (this.rafScrollId !== null) return;
      this.rafScrollId = requestAnimationFrame(() => {
        this.rafScrollId = null;
        this.onScroll();
      });
    });

    window.addEventListener('resize', () => {
      this.ensureRowPool();
      this.renderVisibleRows();
    });
  }

  public initEngine(): void {
    this.initEpoch++;
    this.engineReady = false;
    this.engineStatus = 'loading';
    this.backendEngine = '';
    this.errorMessage = null;
    this.clearAllDataState();
    this.showLoadingOverlay();
    this.footerEl.innerHTML = `<div class="vtg-footer-info">Loading data from <strong>${this.mode}</strong>...</div>`;
    this.emitTelemetry();
    this.worker.postMessage({
      type: 'init',
      initEpoch: this.initEpoch,
      mode: this.mode,
      apiUrl: this.apiUrl,
      schemaUrl: this.schemaUrl,
      queryUrl: this.queryUrl,
      headers: this.headers,
      credentials: this.credentials,
      localRowCount: this.localRowCount,
      maxCachedBlocks: this.maxCachedBlocks,
    });
  }

  public setHeaders(headers: Record<string, string>): void {
    this.headers = headers;
    this.worker.postMessage({ type: 'setHeaders', headers });
  }

  public setColumnRenderers(renderers: Record<string, CellRenderer>): void {
    this.columnRenderers = renderers;
    this.renderVisibleRows();
  }

  public setEngineMode(mode: EngineMode, localRowCount?: number): void {
    this.mode = mode;
    if (localRowCount !== undefined) this.localRowCount = localRowCount;
    this.currentPage = 1;
    this.viewportEl.scrollTop = 0;
    this.initEngine();
  }

  public setScrollMode(scrollMode: ScrollMode): void {
    if (this.scrollMode === scrollMode) return;
    this.scrollMode = scrollMode;
    this.currentPage = 1;
    this.viewportEl.scrollTop = 0;
    this.resetDataCaches();
    const needsTotals = this.totals === null || this.filters.length > 0 || this.search.trim().length > 0;
    this.loadInitialView(needsTotals);
  }

  public setPageSize(pageSize: number): void {
    this.pageSize = Math.max(10, Math.min(2000, pageSize));
    this.currentPage = 1;
    this.viewportEl.scrollTop = 0;
    if (this.scrollMode === 'paginated') {
      this.loadPage(1, false);
    }
  }

  public goToPage(page: number): void {
    const totalPages = this.getTotalPages();
    const clamped = Math.max(1, Math.min(totalPages, Math.floor(page)));
    if (clamped === this.currentPage && this.pageRows.length > 0) return;
    this.currentPage = clamped;
    this.viewportEl.scrollTop = 0;
    this.loadPage(clamped, false);
  }

  public setSearch(search: string, smartMatch: boolean, searchColumns?: string[]): void {
    this.search = search;
    this.smartMatch = smartMatch;
    this.searchColumns = searchColumns && searchColumns.length > 0 ? searchColumns : undefined;
    this.currentPage = 1;
    this.viewportEl.scrollTop = 0;
    this.resetDataCaches();
    this.loadInitialView(true);
  }

  public setFilters(filters: FilterClause[]): void {
    this.filters = filters;
    this.currentPage = 1;
    this.viewportEl.scrollTop = 0;
    this.resetDataCaches();
    this.loadInitialView(true);
  }

  public jumpToRatio(ratio: number): void {
    const clamped = Math.max(0, Math.min(1, ratio));
    if (this.scrollMode === 'paginated') {
      const totalPages = this.getTotalPages();
      const targetPage = Math.max(1, Math.min(totalPages, Math.round(clamped * (totalPages - 1)) + 1));
      this.goToPage(targetPage);
      return;
    }
    const maxScroll = Math.max(0, this.spacerEl.offsetHeight - this.viewportEl.clientHeight);
    this.viewportEl.scrollTop = Math.floor(maxScroll * clamped);
    this.onScroll();
  }

  public toggleColumnVisibilityMenu(): void {
    this.colVisMenuEl.classList.toggle('vtg-hidden');
  }

  public refresh(): void {
    this.worker.postMessage({ type: 'clearCache' });
    if (!this.engineReady) {
      this.initEngine();
      return;
    }
    this.resetDataCaches(false);
    this.loadInitialView(true);
  }

  public cancelQuery(): void {
    this.queryEpoch++;
    this.inflightBlocks.clear();
    this.worker.postMessage({ type: 'cancelQuery' });
    this.hideStateOverlay();
    this.renderVisibleRows();
    this.renderFooter();
  }

  public resetGrid(): void {
    try {
      localStorage.removeItem(this.storageKey);
    } catch {
      // ignore storage errors
    }
    this.sort = [{ column: 'id', desc: true }];
    this.filters = [];
    this.search = '';
    this.searchColumns = undefined;
    this.selectedIds.clear();
    this.currentPage = 1;
    this.viewportEl.scrollTop = 0;
    this.viewportEl.scrollLeft = 0;
    this.worker.postMessage({ type: 'clearCache' });

    if (!this.engineReady) {
      this.initEngine();
      return;
    }

    this.columnOrder = this.schema.map((c) => c.name);
    this.hiddenColumns = new Set(
      this.schema.filter((c) => !c.visible).map((c) => c.name)
    );
    this.renderHeader();
    this.renderColVisMenu();
    this.rebuildRowPoolCells();
    this.resetDataCaches(false);
    this.loadInitialView(true);
  }

  public destroy(): void {
    this.stopQueryLoading();
    this.worker.terminate();
  }

  private getTotalPages(): number {
    return Math.max(1, Math.ceil(this.filteredRows / this.pageSize));
  }

  private resetDataCaches(clearPageRows = true): void {
    this.queryEpoch++;
    this.loadedBlocks.clear();
    this.inflightBlocks.clear();
    this.hasExactFilteredCount = false;
    if (clearPageRows) {
      this.pageRows = [];
    }
  }

  private clearAllDataState(): void {
    this.resetDataCaches();
    this.schema = [];
    this.columnOrder = [];
    this.currentCols = [];
    this.totalRows = 0;
    this.filteredRows = 0;
    this.totals = null;
    this.totalsPending = false;
    this.lastQueryTimeMs = 0;
    this.cachedBlocks = 0;
    this.selectedIds.clear();
    this.headerRowEl.innerHTML = '';
    this.headerRowEl.style.width = '0px';
    this.spacerEl.style.height = '0px';
    this.spacerEl.style.minWidth = '0px';
    for (const rowEl of this.rowPool) {
      rowEl.style.display = 'none';
    }
  }

  private escapeHtml(text: string): string {
    return text
      .replace(/&/g, '&amp;')
      .replace(/</g, '&lt;')
      .replace(/>/g, '&gt;')
      .replace(/"/g, '&quot;');
  }

  private showLoadingOverlay(): void {
    this.stopQueryLoading();
    const target = this.mode === 'local'
      ? `Local Columnar Worker (${this.intFmt.format(this.localRowCount)} rows)`
      : `${this.mode} (${this.queryUrl || `${this.apiUrl}/api/v1/query`})`;
    this.stateOverlayEl.className = 'vtg-state-overlay';
    this.stateOverlayEl.innerHTML = `
      <div class="vtg-state-card">
        <div class="vtg-spinner"></div>
        <div class="vtg-state-title">Loading data...</div>
        <div class="vtg-state-detail">${this.escapeHtml(target)}</div>
      </div>
    `;
  }

  private startQueryLoading(label = 'Querying database...'): void {
    this.stopQueryLoading();
    this.queryStartedAt = performance.now();
    // Avoid flickering on fast (<120ms) queries; show spinner + live timer on slower queries
    this.queryLoadingTimer = window.setTimeout(() => {
      this.queryLoadingTimer = null;
      this.stateOverlayEl.className = 'vtg-state-overlay vtg-state-querying';
      this.stateOverlayEl.innerHTML = `
        <div class="vtg-state-card vtg-state-card-compact">
          <div class="vtg-spinner"></div>
          <div class="vtg-state-title">${this.escapeHtml(label)}</div>
          <div class="vtg-state-detail vtg-elapsed">0.1s</div>
          <button type="button" class="vtg-cancel-btn">Cancel</button>
        </div>
      `;
      const cancelBtn = this.stateOverlayEl.querySelector('.vtg-cancel-btn') as HTMLButtonElement | null;
      cancelBtn?.addEventListener('click', () => this.cancelQuery());
      const elapsedEl = this.stateOverlayEl.querySelector('.vtg-elapsed') as HTMLDivElement | null;
      this.queryElapsedTimer = window.setInterval(() => {
        if (!elapsedEl) return;
        const sec = (performance.now() - this.queryStartedAt) / 1000;
        elapsedEl.textContent = `${sec.toFixed(1)}s`;
      }, 100);
    }, 120);
  }

  private stopQueryLoading(): void {
    if (this.queryLoadingTimer !== null) {
      window.clearTimeout(this.queryLoadingTimer);
      this.queryLoadingTimer = null;
    }
    if (this.queryElapsedTimer !== null) {
      window.clearInterval(this.queryElapsedTimer);
      this.queryElapsedTimer = null;
    }
  }

  private showErrorOverlay(message: string): void {
    this.stopQueryLoading();
    const endpoint = this.schemaUrl || this.apiUrl;
    const isRemote = this.mode !== 'local';
    this.stateOverlayEl.className = 'vtg-state-overlay vtg-state-error';
    this.stateOverlayEl.innerHTML = `
      <div class="vtg-state-card">
        <div class="vtg-state-title">Failed to load from ${this.escapeHtml(this.mode)}</div>
        <div class="vtg-state-detail">${this.escapeHtml(message)}</div>
        ${
          isRemote
            ? `<div class="vtg-state-hint">Endpoint: <code>${this.escapeHtml(endpoint)}</code><br/>No fallback/in-memory rows are shown so you always know when real DB data failed to load.</div>`
            : ''
        }
        <button type="button" class="vtg-retry-btn">Retry</button>
      </div>
    `;
    const btn = this.stateOverlayEl.querySelector('.vtg-retry-btn') as HTMLButtonElement | null;
    btn?.addEventListener('click', () => this.initEngine());
  }

  private hideStateOverlay(): void {
    this.stopQueryLoading();
    this.stateOverlayEl.className = 'vtg-state-overlay vtg-hidden';
    this.stateOverlayEl.innerHTML = '';
  }

  private getVisibleColumns(): ColumnSchema[] {
    const map = new Map(this.schema.map((c) => [c.name, c]));
    return this.columnOrder
      .filter((name) => !this.hiddenColumns.has(name) && map.has(name))
      .map((name) => map.get(name)!);
  }

  private loadPrefs(): void {
    try {
      const raw = localStorage.getItem(this.storageKey);
      if (!raw) return;
      const parsed = JSON.parse(raw);
      if (Array.isArray(parsed.order)) {
        const valid = new Set(this.schema.map((c) => c.name));
        const filtered = parsed.order.filter((n: string) => valid.has(n));
        for (const c of this.schema) {
          if (!filtered.includes(c.name)) filtered.push(c.name);
        }
        this.columnOrder = filtered;
      }
      if (Array.isArray(parsed.hidden)) {
        this.hiddenColumns = new Set(parsed.hidden);
      }
    } catch {
      // ignore corrupted storage
    }
  }

  private savePrefs(): void {
    try {
      localStorage.setItem(
        this.storageKey,
        JSON.stringify({
          order: this.columnOrder,
          hidden: [...this.hiddenColumns],
        })
      );
    } catch {
      // ignore quota errors
    }
  }

  private loadInitialView(includeTotals: boolean): void {
    if (!this.engineReady) return;
    if (this.scrollMode === 'paginated') {
      this.loadPage(this.currentPage, includeTotals);
    } else {
      this.requestBlock(0, includeTotals);
      this.requestBlock(1, false);
    }
  }

  private loadPage(page: number, includeTotals: boolean): void {
    if (!this.engineReady) return;
    const hasFilterOrSearch = this.filters.length > 0 || this.search.trim().length > 0;
    const deferTotals = this.mode !== 'local' && includeTotals && hasFilterOrSearch;

    const sortLabel = this.sort.length
      ? `Querying (sorted by ${this.sort.map((s) => s.column).join(', ')})...`
      : 'Querying data...';
    this.startQueryLoading(sortLabel);
    const offset = (page - 1) * this.pageSize;
    const reqId = ++this.reqCounter;
    const req: QueryRequest = {
      offset,
      limit: this.pageSize,
      search: this.search || undefined,
      smartMatch: this.smartMatch,
      searchColumns: this.searchColumns,
      filters: this.filters.length ? this.filters : undefined,
      sort: this.sort,
      columns: this.schema.map((c) => c.name),
      includeTotals: deferTotals ? false : includeTotals,
    };
    this.worker.postMessage({
      type: 'query',
      reqId,
      epoch: this.queryEpoch,
      kind: 'page',
      payload: req,
    });

    if (deferTotals) {
      this.totalsPending = true;
      this.totals = null;
      this.loadBackgroundTotals();
    } else if (includeTotals) {
      this.totalsPending = false;
    }
  }

  private loadBackgroundTotals(): void {
    if (!this.engineReady) return;
    const reqId = ++this.reqCounter;
    const req: QueryRequest = {
      offset: 0,
      limit: 1,
      search: this.search || undefined,
      smartMatch: this.smartMatch,
      searchColumns: this.searchColumns,
      filters: this.filters.length ? this.filters : undefined,
      sort: this.sort,
      columns: [this.schema[0]?.name || 'id'],
      includeTotals: true,
    };
    this.worker.postMessage({
      type: 'query',
      reqId,
      epoch: this.queryEpoch,
      kind: 'totals',
      payload: req,
    });
  }

  private requestBlock(blockIndex: number, includeTotals: boolean): void {
    if (!this.engineReady) return;
    if (blockIndex < 0) return;
    if (this.loadedBlocks.has(blockIndex) || this.inflightBlocks.has(blockIndex)) return;
    if (this.filteredRows > 0 && blockIndex * this.blockSize >= this.filteredRows) return;

    const hasFilterOrSearch = this.filters.length > 0 || this.search.trim().length > 0;
    const deferTotals = this.mode !== 'local' && includeTotals && hasFilterOrSearch;

    if (includeTotals) {
      const sortLabel = this.sort.length
        ? `Querying (sorted by ${this.sort.map((s) => s.column).join(', ')})...`
        : 'Querying data...';
      this.startQueryLoading(sortLabel);
    }

    this.inflightBlocks.add(blockIndex);
    const reqId = ++this.reqCounter;
    const req: QueryRequest = {
      offset: blockIndex * this.blockSize,
      limit: this.blockSize,
      search: this.search || undefined,
      smartMatch: this.smartMatch,
      searchColumns: this.searchColumns,
      filters: this.filters.length ? this.filters : undefined,
      sort: this.sort,
      columns: this.schema.map((c) => c.name),
      includeTotals: deferTotals ? false : includeTotals,
    };
    this.worker.postMessage({
      type: 'query',
      reqId,
      epoch: this.queryEpoch,
      kind: 'block',
      blockIndex,
      payload: req,
    });

    if (deferTotals) {
      this.totalsPending = true;
      this.totals = null;
      this.loadBackgroundTotals();
    } else if (includeTotals) {
      this.totalsPending = false;
    }
  }

  private putLoadedBlock(blockIndex: number, rows: CellValue[][]): void {
    if (this.loadedBlocks.has(blockIndex)) {
      this.loadedBlocks.delete(blockIndex);
    } else if (this.loadedBlocks.size >= this.maxCachedBlocks) {
      const oldest = this.loadedBlocks.keys().next().value;
      if (oldest !== undefined) this.loadedBlocks.delete(oldest);
    }
    this.loadedBlocks.set(blockIndex, rows);
  }

  private handleWorkerMessage(msg: any): void {
    if (msg.type === 'ready') {
      if (msg.initEpoch !== undefined && msg.initEpoch !== this.initEpoch) return;
      this.engineReady = true;
      this.engineStatus = 'ready';
      this.backendEngine = msg.backendEngine || this.mode;
      this.errorMessage = null;
      this.schema = msg.schema;
      this.columnOrder = this.schema.map((c) => c.name);
      this.hiddenColumns = new Set(
        this.schema.filter((c) => !c.visible).map((c) => c.name)
      );
      this.loadPrefs();
      this.renderHeader();
      this.renderColVisMenu();
      this.ensureRowPool();
      this.rebuildRowPoolCells();
      this.hideStateOverlay();
      this.loadInitialView(true);
      return;
    }

    if (msg.type === 'queryResult') {
      if (msg.epoch !== undefined && msg.epoch !== this.queryEpoch) return;
      const resp: QueryResponse = msg.response;

      if (msg.kind === 'totals') {
        this.totalsPending = false;
        this.totalRows = resp.totalRows;
        this.filteredRows = resp.filteredRows;
        this.hasExactFilteredCount = true;
        if (resp.totals) this.totals = resp.totals;
        this.updateVirtualHeight();
        this.clampScrollToActiveRows();
        this.renderVisibleRows();
        this.renderFooter();
        this.emitTelemetry();
        return;
      }

      this.engineStatus = 'ready';
      this.errorMessage = null;
      this.hideStateOverlay();
      this.totalRows = resp.totalRows;

      const hasFilterOrSearch = this.filters.length > 0 || this.search.trim().length > 0;
      if (resp.totals) {
        this.totals = resp.totals;
        this.totalsPending = false;
        this.filteredRows = resp.filteredRows;
        this.hasExactFilteredCount = true;
      } else if (this.mode === 'local' || !hasFilterOrSearch) {
        this.filteredRows = resp.filteredRows;
        this.hasExactFilteredCount = true;
      } else if (!this.hasExactFilteredCount && !this.totalsPending) {
        this.filteredRows = resp.filteredRows;
      }

      // If a block/page returns fewer rows than requested, clamp filteredRows to the real end
      if (resp.rows.length < resp.limit) {
        const realEnd = resp.offset + resp.rows.length;
        if (realEnd < this.filteredRows) {
          this.filteredRows = realEnd;
        }
      }

      this.currentCols = resp.columns;
      this.lastQueryTimeMs = resp.queryTimeUs / 1000;
      this.cachedBlocks = this.scrollMode === 'virtual'
        ? this.loadedBlocks.size
        : (msg.cachedBlocks || 0);

      if (msg.kind === 'page' || this.scrollMode === 'paginated') {
        this.pageRows = resp.rows;
      } else {
        const blockIndex = msg.blockIndex ?? Math.floor(resp.offset / this.blockSize);
        this.inflightBlocks.delete(blockIndex);
        this.putLoadedBlock(blockIndex, resp.rows);
        this.cachedBlocks = this.loadedBlocks.size;
      }

      this.updateVirtualHeight();
      this.clampScrollToActiveRows();
      this.renderVisibleRows();
      this.renderFooter();
      this.emitTelemetry();
      return;
    }

    if (msg.type === 'error') {
      if (msg.initEpoch !== undefined && msg.initEpoch !== this.initEpoch) return;
      if (msg.epoch !== undefined && msg.epoch !== this.queryEpoch) return;
      this.engineReady = false;
      this.engineStatus = 'error';
      this.backendEngine = 'error';
      this.errorMessage = String(msg.message || 'Unknown engine error');
      this.clearAllDataState();
      this.showErrorOverlay(this.errorMessage);
      this.footerEl.innerHTML = `<div class="vtg-error-banner">Engine error (${this.escapeHtml(this.mode)}): ${this.escapeHtml(this.errorMessage)}</div>`;
      this.emitTelemetry();
    }
  }

  private renderHeader(): void {
    const cols = this.getVisibleColumns();
    this.headerRowEl.innerHTML = '';
    let totalW = 0;

    for (const col of cols) {
      totalW += col.defaultWidth;
      const cell = document.createElement('div');
      cell.className = `vtg-hcell vtg-align-${col.align}`;
      cell.style.width = `${col.defaultWidth}px`;
      cell.draggable = true;
      cell.dataset.col = col.name;

      const sortEntry = this.sort.find((s) => s.column === col.name);
      const arrow = sortEntry ? (sortEntry.desc ? ' ▼' : ' ▲') : '';
      cell.innerHTML = `<span class="vtg-hlabel">${this.escapeHtml(col.label)}</span><span class="vtg-sort-icon">${arrow}</span>`;

      if (col.sortable) {
        cell.onclick = (ev) => {
          const existing = this.sort.find((s) => s.column === col.name);
          if (ev.shiftKey) {
            if (existing) existing.desc = !existing.desc;
            else this.sort.push({ column: col.name, desc: false });
          } else {
            if (existing) this.sort = [{ column: col.name, desc: !existing.desc }];
            else this.sort = [{ column: col.name, desc: false }];
          }
          this.renderHeader();
          this.currentPage = 1;
          this.viewportEl.scrollTop = 0;
          this.resetDataCaches(false);
          this.loadInitialView(true);
        };
      }

      cell.ondragstart = () => {
        this.dragColName = col.name;
        cell.classList.add('vtg-dragging');
      };
      cell.ondragend = () => {
        this.dragColName = null;
        cell.classList.remove('vtg-dragging');
      };
      cell.ondragover = (e) => e.preventDefault();
      cell.ondrop = (e) => {
        e.preventDefault();
        if (!this.dragColName || this.dragColName === col.name) return;
        const fromIdx = this.columnOrder.indexOf(this.dragColName);
        const toIdx = this.columnOrder.indexOf(col.name);
        if (fromIdx < 0 || toIdx < 0) return;
        this.columnOrder.splice(fromIdx, 1);
        this.columnOrder.splice(toIdx, 0, this.dragColName);
        this.savePrefs();
        this.renderHeader();
        this.rebuildRowPoolCells();
        this.renderVisibleRows();
      };

      this.headerRowEl.appendChild(cell);
    }

    this.headerRowEl.style.width = `${totalW}px`;
    this.spacerEl.style.minWidth = `${totalW}px`;
  }

  private renderColVisMenu(): void {
    this.colVisMenuEl.innerHTML = '<div class="vtg-colvis-title">Visible Columns</div>';
    for (const col of this.schema) {
      const lbl = document.createElement('label');
      lbl.className = 'vtg-colvis-item';
      const cb = document.createElement('input');
      cb.type = 'checkbox';
      cb.checked = !this.hiddenColumns.has(col.name);
      cb.onchange = () => {
        if (cb.checked) this.hiddenColumns.delete(col.name);
        else if (this.getVisibleColumns().length > 1) this.hiddenColumns.add(col.name);
        else cb.checked = true;
        this.savePrefs();
        this.renderHeader();
        this.rebuildRowPoolCells();
        this.renderVisibleRows();
      };
      lbl.appendChild(cb);
      lbl.appendChild(document.createTextNode(` ${col.label}`));
      this.colVisMenuEl.appendChild(lbl);
    }
  }

  private ensureRowPool(): void {
    const viewH = this.viewportEl.clientHeight || 600;
    const needed = Math.ceil(viewH / this.rowHeight) + 10;
    if (needed === this.poolSize) return;
    this.poolSize = needed;
    this.rowsLayerEl.innerHTML = '';
    this.rowPool = [];

    for (let i = 0; i < this.poolSize; i++) {
      const rowEl = document.createElement('div');
      rowEl.className = 'vtg-row';
      rowEl.style.height = `${this.rowHeight}px`;
      rowEl.style.display = 'none';
      this.rowsLayerEl.appendChild(rowEl);
      this.rowPool.push(rowEl);
    }
    this.rebuildRowPoolCells();
  }

  private rebuildRowPoolCells(): void {
    const cols = this.getVisibleColumns();
    for (const rowEl of this.rowPool) {
      rowEl.innerHTML = '';
      for (const col of cols) {
        const cell = document.createElement('div');
        cell.className = `vtg-cell vtg-align-${col.align}`;
        cell.style.width = `${col.defaultWidth}px`;
        rowEl.appendChild(cell);
      }
    }
  }

  private getActiveRowCount(): number {
    return this.scrollMode === 'paginated' ? this.pageRows.length : this.filteredRows;
  }

  private updateVirtualHeight(): void {
    const count = this.getActiveRowCount();
    const naturalHeight = count * this.rowHeight;
    const clampedHeight = Math.min(naturalHeight, MAX_BROWSER_SCROLL_PX);
    this.spacerEl.style.height = `${Math.max(clampedHeight, this.viewportEl.clientHeight)}px`;
  }

  private clampScrollToActiveRows(): void {
    const maxScroll = Math.max(0, this.spacerEl.offsetHeight - this.viewportEl.clientHeight);
    if (this.viewportEl.scrollTop > maxScroll) {
      this.viewportEl.scrollTop = maxScroll;
      if (this.scrollMode === 'virtual') {
        const firstRow = this.getFirstVisibleRowIndex();
        const blk = Math.max(0, Math.floor(firstRow / this.blockSize));
        this.requestBlock(blk, false);
      }
    }
  }

  private getFirstVisibleRowIndex(): number {
    const count = this.getActiveRowCount();
    const scrollTop = this.viewportEl.scrollTop;
    const naturalHeight = count * this.rowHeight;
    if (naturalHeight <= MAX_BROWSER_SCROLL_PX) {
      return Math.floor(scrollTop / this.rowHeight);
    }
    const maxScroll = Math.max(1, MAX_BROWSER_SCROLL_PX - this.viewportEl.clientHeight);
    const maxStartRow = Math.max(0, count - Math.floor(this.viewportEl.clientHeight / this.rowHeight));
    return Math.floor((scrollTop / maxScroll) * maxStartRow);
  }

  private onScroll(): void {
    // Always repaint immediately (either real cached data or smooth skeletons—never blank void!)
    this.renderVisibleRows();

    if (this.scrollMode === 'paginated') return;

    const firstRow = this.getFirstVisibleRowIndex();
    const visibleCount = Math.ceil((this.viewportEl.clientHeight || 600) / this.rowHeight);
    const startBlock = Math.max(0, Math.floor(firstRow / this.blockSize) - 1);
    const endBlock = Math.floor((firstRow + visibleCount) / this.blockSize) + 1;

    // For local worker fetch immediately; for remote HTTP debounce 60ms so fast scrollbar drags
    // don't flood the database with dozens of discarded intermediate queries.
    if (this.mode === 'local') {
      for (let b = startBlock; b <= endBlock; b++) {
        this.requestBlock(b, false);
      }
      return;
    }

    if (this.scrollFetchTimer !== null) {
      window.clearTimeout(this.scrollFetchTimer);
    }
    this.scrollFetchTimer = window.setTimeout(() => {
      this.scrollFetchTimer = null;
      const curFirst = this.getFirstVisibleRowIndex();
      const curVis = Math.ceil((this.viewportEl.clientHeight || 600) / this.rowHeight);
      const sBlk = Math.max(0, Math.floor(curFirst / this.blockSize) - 1);
      const eBlk = Math.floor((curFirst + curVis) / this.blockSize) + 1;
      for (let b = sBlk; b <= eBlk; b++) {
        this.requestBlock(b, false);
      }
    }, 60);
  }

  private getVirtualRowData(absRow: number): CellValue[] | null {
    if (this.scrollMode === 'paginated') {
      return this.pageRows[absRow] ?? null;
    }
    const blockIdx = Math.floor(absRow / this.blockSize);
    const block = this.loadedBlocks.get(blockIdx);
    if (!block) return null;
    return block[absRow - blockIdx * this.blockSize] ?? null;
  }

  private renderVisibleRows(): void {
    if (!this.schema.length) return;
    const cols = this.getVisibleColumns();
    const colPosMap = new Map<string, number>();
    this.currentCols.forEach((name, idx) => colPosMap.set(name, idx));

    const activeCount = this.getActiveRowCount();
    const firstRow = this.getFirstVisibleRowIndex();
    const scrollTop = this.viewportEl.scrollTop;
    const naturalHeight = activeCount * this.rowHeight;

    const offsetY =
      naturalHeight <= MAX_BROWSER_SCROLL_PX
        ? firstRow * this.rowHeight
        : scrollTop;
    this.rowsLayerEl.style.transform = `translate3d(0, ${offsetY}px, 0)`;

    const idColPos = colPosMap.get('id') ?? 0;

    for (let i = 0; i < this.rowPool.length; i++) {
      const rowEl = this.rowPool[i];
      const absRow = firstRow + i;

      if (absRow >= activeCount) {
        rowEl.style.display = 'none';
        continue;
      }

      rowEl.style.display = 'flex';
      rowEl.classList.toggle('vtg-row-alt', (absRow & 1) === 1);

      const rowData = this.getVirtualRowData(absRow);
      if (!rowData) {
        const blockLoaded =
          this.scrollMode === 'virtual' &&
          this.loadedBlocks.has(Math.floor(absRow / this.blockSize));
        if (blockLoaded) {
          rowEl.style.display = 'none';
          continue;
        }
        // Show clean shimmer skeleton while block arrives (never disappears into empty space)
        rowEl.classList.add('vtg-row-skeleton');
        rowEl.classList.remove('vtg-row-selected');
        rowEl.onclick = null;
        for (let c = 0; c < cols.length; c++) {
          const cellEl = rowEl.children[c] as HTMLDivElement;
          cellEl.innerHTML = '<span class="vtg-skel-bar"></span>';
        }
        continue;
      }

      rowEl.classList.remove('vtg-row-skeleton');
      const rowId = rowData[idColPos] as string | number;
      rowEl.classList.toggle('vtg-row-selected', this.selectedIds.has(rowId));

      rowEl.onclick = (ev) => {
        if (ev.ctrlKey || ev.metaKey) {
          if (this.selectedIds.has(rowId)) this.selectedIds.delete(rowId);
          else this.selectedIds.add(rowId);
        } else {
          this.selectedIds.clear();
          this.selectedIds.add(rowId);
        }
        this.renderVisibleRows();
        this.emitTelemetry();
        this.onSelectionChange?.([...this.selectedIds]);
      };

      if (rowEl.children.length !== cols.length) {
        this.rebuildRowPoolCells();
      }

      for (let c = 0; c < cols.length; c++) {
        const col = cols[c];
        const cellEl = rowEl.children[c] as HTMLDivElement;
        const pos = colPosMap.get(col.name);
        const val = pos !== undefined ? rowData[pos] : null;
        this.renderCell(cellEl, col, val, rowData);
      }
    }
  }

  private renderCell(el: HTMLDivElement, col: ColumnSchema, val: CellValue, row: CellValue[]): void {
    const customRenderer = this.columnRenderers[col.name];
    if (customRenderer) {
      const rendered = customRenderer(val, row, col.name, this.currentCols);
      if (typeof rendered === 'string') {
        el.innerHTML = rendered;
      } else {
        el.replaceChildren(rendered);
      }
      return;
    }
    if (val === null || val === undefined) {
      el.textContent = '';
      return;
    }
    if (col.colType === 'money' && typeof val === 'number') {
      el.textContent = this.moneyFmt.format(val);
    } else if (col.colType === 'percent' && typeof val === 'number') {
      el.textContent = `${val.toFixed(1)}%`;
    } else if (col.colType === 'int64' && typeof val === 'number') {
      el.textContent = this.intFmt.format(val);
    } else if (col.colType === 'badge') {
      const s = String(val);
      const cls = s.toLowerCase().replace(/[^a-z0-9_-]/g, '');
      el.innerHTML = `<span class="vtg-pill vtg-pill-${cls}">${this.escapeHtml(s)}</span>`;
    } else {
      el.textContent = String(val);
    }
  }

  private renderFooter(): void {
    const schemaMap = new Map(this.schema.map((c) => [c.name, c]));
    const totalParts: string[] = [];

    if (this.totalsPending) {
      totalParts.push(`<div><span>Totals</span><strong>Calculating...</strong></div>`);
    } else if (this.totals) {
      for (const [key, val] of Object.entries(this.totals.sums || {})) {
        const col = schemaMap.get(key);
        if (col && col.colType === 'int64') continue; // keep footer compact for monetary sums
        const label = this.escapeHtml(col?.label ?? key);
        totalParts.push(`<div><span>${label}</span><strong>${this.moneyFmt.format(val)}</strong></div>`);
      }
      for (const [key, val] of Object.entries(this.totals.computed || {})) {
        const col = schemaMap.get(key);
        const label = this.escapeHtml(col?.label ?? key);
        totalParts.push(`<div><span>${label}</span><strong>${val.toFixed(1)}%</strong></div>`);
      }
    }

    const totalPages = this.getTotalPages();
    const startRow = this.pageRows.length === 0 ? 0 : (this.currentPage - 1) * this.pageSize + 1;
    const endRow = this.totalsPending
      ? (this.currentPage - 1) * this.pageSize + this.pageRows.length
      : Math.min(this.currentPage * this.pageSize, this.filteredRows);

    const filteredLabel = this.totalsPending
      ? 'Calculating...'
      : this.intFmt.format(this.filteredRows);

    const infoHtml = this.scrollMode === 'paginated'
      ? `Showing <strong>${this.intFmt.format(startRow)}–${this.intFmt.format(endRow)}</strong> of <strong>${filteredLabel}</strong> rows`
      : `Showing <strong>${filteredLabel}</strong> of <strong>${this.intFmt.format(this.totalRows)}</strong> rows (Virtual)`;

    const pageSizeOptionsHtml = this.pageSizeOptions
      .map((n) => `<option value="${n}" ${n === this.pageSize ? 'selected' : ''}>${n} / page</option>`)
      .join('');

    const paginationHtml = this.scrollMode === 'paginated'
      ? `
        <div class="vtg-pagination">
          <select class="vtg-page-size" id="vtgPageSizeSelect">${pageSizeOptionsHtml}</select>
          <button type="button" class="vtg-pg-btn" data-pg="first" ${this.currentPage <= 1 ? 'disabled' : ''}>«</button>
          <button type="button" class="vtg-pg-btn" data-pg="prev" ${this.currentPage <= 1 ? 'disabled' : ''}>‹</button>
          <span class="vtg-pg-jump">
            Page
            <input type="number" id="vtgPageInput" min="1" max="${totalPages}" value="${this.currentPage}" />
            of <strong>${this.intFmt.format(totalPages)}</strong>
          </span>
          <button type="button" class="vtg-pg-btn" data-pg="next" ${this.currentPage >= totalPages ? 'disabled' : ''}>›</button>
          <button type="button" class="vtg-pg-btn" data-pg="last" ${this.currentPage >= totalPages ? 'disabled' : ''}>»</button>
        </div>
      `
      : '';

    this.footerEl.innerHTML = `
      <div class="vtg-footer-info">${infoHtml}</div>
      ${paginationHtml}
      <div class="vtg-footer-totals">${totalParts.join('')}</div>
    `;

    if (this.scrollMode === 'paginated') {
      const sizeSelect = this.footerEl.querySelector('#vtgPageSizeSelect') as HTMLSelectElement | null;
      sizeSelect?.addEventListener('change', () => {
        this.setPageSize(Number(sizeSelect.value));
      });

      const pageInput = this.footerEl.querySelector('#vtgPageInput') as HTMLInputElement | null;
      pageInput?.addEventListener('change', () => {
        this.goToPage(Number(pageInput.value));
      });

      this.footerEl.querySelectorAll('.vtg-pg-btn').forEach((btn) => {
        btn.addEventListener('click', () => {
          const action = (btn as HTMLElement).dataset.pg;
          if (action === 'first') this.goToPage(1);
          else if (action === 'prev') this.goToPage(this.currentPage - 1);
          else if (action === 'next') this.goToPage(this.currentPage + 1);
          else if (action === 'last') this.goToPage(totalPages);
        });
      });
    }
  }

  private emitTelemetry(): void {
    this.onTelemetry?.({
      totalRows: this.totalRows,
      filteredRows: this.filteredRows,
      queryTimeMs: this.lastQueryTimeMs,
      domRows: this.rowPool.length,
      cachedBlocks: this.cachedBlocks,
      selectedCount: this.selectedIds.size,
      scrollMode: this.scrollMode,
      currentPage: this.currentPage,
      totalPages: this.getTotalPages(),
      pageSize: this.pageSize,
      totals: this.totals,
      totalsPending: this.totalsPending,
      mode: this.mode,
      backendEngine: this.backendEngine,
      status: this.engineStatus,
      errorMessage: this.errorMessage,
    });
  }
}
