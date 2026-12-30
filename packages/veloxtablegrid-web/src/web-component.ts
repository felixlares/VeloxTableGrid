import { VeloxTableGrid } from './virtual-table';
import { VERSION } from './version';
import type { CellRenderer, EngineMode, FilterClause, ScrollMode, TelemetryStats } from './types';

/**
 * Framework-agnostic <velox-table-grid> Web Component.
 * Drop into Laravel/Blade, React, Vue, Angular, Electron, or Mobile WebViews.
 */
export class VeloxTableGridElement extends HTMLElement {
  public static readonly VERSION: string = VERSION;
  public instance: VeloxTableGrid | null = null;

  connectedCallback(): void {
    if (this.instance) return;
    const apiUrl = this.getAttribute('api-url') || 'http://127.0.0.1:8088';
    const schemaUrl = this.getAttribute('schema-url') || undefined;
    const queryUrl = this.getAttribute('query-url') || undefined;
    const credentials = (this.getAttribute('credentials') as RequestCredentials) || 'same-origin';
    const locale = this.getAttribute('locale') || 'en-US';
    const currency = this.getAttribute('currency') || 'USD';
    const mode = (this.getAttribute('mode') as EngineMode) || 'local';
    const scrollMode = (this.getAttribute('scroll-mode') as ScrollMode) || 'paginated';
    const pageSize = Number(this.getAttribute('page-size') || '500');
    const localRowCount = Number(this.getAttribute('local-rows') || '1000000');

    this.instance = new VeloxTableGrid({
      container: this,
      apiUrl,
      schemaUrl,
      queryUrl,
      credentials,
      locale,
      currency,
      mode,
      scrollMode,
      pageSize,
      localRowCount,
      onTelemetry: (stats: TelemetryStats) => {
        this.dispatchEvent(new CustomEvent('vtg:telemetry', { detail: stats }));
      },
      onSelectionChange: (ids) => {
        this.dispatchEvent(new CustomEvent('vtg:selection', { detail: ids }));
      },
    });
  }

  disconnectedCallback(): void {
    this.instance?.destroy();
    this.instance = null;
  }

  setHeaders(headers: Record<string, string>): void {
    this.instance?.setHeaders(headers);
  }

  setColumnRenderers(renderers: Record<string, CellRenderer>): void {
    this.instance?.setColumnRenderers(renderers);
  }

  setSearch(search: string, smartMatch = true, searchColumns?: string[]): void {
    this.instance?.setSearch(search, smartMatch, searchColumns);
  }

  setFilters(filters: FilterClause[]): void {
    this.instance?.setFilters(filters);
  }

  setEngineMode(mode: EngineMode, localRowCount?: number): void {
    this.instance?.setEngineMode(mode, localRowCount);
  }

  setScrollMode(scrollMode: ScrollMode): void {
    this.instance?.setScrollMode(scrollMode);
  }

  setPageSize(pageSize: number): void {
    this.instance?.setPageSize(pageSize);
  }

  goToPage(page: number): void {
    this.instance?.goToPage(page);
  }

  jumpToRatio(ratio: number): void {
    this.instance?.jumpToRatio(ratio);
  }

  toggleColumnVisibilityMenu(): void {
    this.instance?.toggleColumnVisibilityMenu();
  }

  refresh(): void {
    this.instance?.refresh();
  }

  cancelQuery(): void {
    this.instance?.cancelQuery();
  }

  resetGrid(): void {
    this.instance?.resetGrid();
  }
}

export function registerVeloxTableGrid(tagName = 'velox-table-grid'): void {
  if (!customElements.get(tagName)) {
    customElements.define(tagName, VeloxTableGridElement);
  }
}
