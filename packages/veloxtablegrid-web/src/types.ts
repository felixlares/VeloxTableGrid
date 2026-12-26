export type ColumnType =
  | 'int64'
  | 'float64'
  | 'money'
  | 'percent'
  | 'date'
  | 'text'
  | 'badge';

export type ColumnAlign = 'left' | 'center' | 'right';

export interface ColumnSchema {
  name: string;
  label: string;
  colType: ColumnType;
  align: ColumnAlign;
  sortable: boolean;
  filterable: boolean;
  searchable: boolean;
  visible: boolean;
  minWidth: number;
  defaultWidth: number;
  aggregatable: boolean;
}

export type FilterOp =
  | 'eq'
  | 'neq'
  | 'in'
  | 'contains'
  | 'gt'
  | 'gte'
  | 'lt'
  | 'lte'
  | 'between';

export interface FilterClause {
  column: string;
  op: FilterOp;
  values: string[];
}

export interface SortSpec {
  column: string;
  desc: boolean;
}

export interface QueryRequest {
  offset: number;
  limit: number;
  cursor?: string;
  search?: string;
  smartMatch?: boolean;
  searchColumns?: string[];
  filters?: FilterClause[];
  sort?: SortSpec[];
  columns?: string[];
  includeTotals?: boolean;
}

export type CellValue = string | number | null;

export type CellRenderer = (
  value: CellValue,
  row: CellValue[],
  columnName: string,
  columns: string[]
) => string | Node;

export interface TotalsSummary {
  count: number;
  sums: Record<string, number>;
  computed: Record<string, number>;
}

export interface QueryResponse {
  offset: number;
  limit: number;
  totalRows: number;
  filteredRows: number;
  queryTimeUs: number;
  columns: string[];
  rows: CellValue[][];
  totals?: TotalsSummary | null;
  nextCursor?: string | null;
}

export type EngineMode = 'local' | 'http-binary' | 'http-json';
export type ScrollMode = 'paginated' | 'virtual';

export interface VeloxTableGridOptions {
  container: HTMLElement;
  /** Base API URL (used to derive /api/v1/schema and /api/v1/query if explicit URLs are omitted) */
  apiUrl?: string;
  /** Explicit schema endpoint URL (overrides apiUrl + /api/v1/schema) */
  schemaUrl?: string;
  /** Explicit query endpoint URL (overrides apiUrl + /api/v1/query) */
  queryUrl?: string;
  /** Extra HTTP headers (e.g. X-CSRF-TOKEN, Authorization) */
  headers?: Record<string, string>;
  /** Fetch credentials mode (e.g. 'same-origin' for session cookies, 'include' for cross-origin) */
  credentials?: RequestCredentials;
  mode?: EngineMode;
  scrollMode?: ScrollMode;
  pageSize?: number;
  pageSizeOptions?: number[];
  localRowCount?: number;
  rowHeight?: number;
  blockSize?: number;
  maxCachedBlocks?: number;
  storageKey?: string;
  locale?: string;
  currency?: string;
  /** Custom cell renderers keyed by column name */
  columnRenderers?: Record<string, CellRenderer>;
  onTelemetry?: (stats: TelemetryStats) => void;
  onSelectionChange?: (selectedIds: (string | number)[]) => void;
}

export interface TelemetryStats {
  totalRows: number;
  filteredRows: number;
  queryTimeMs: number;
  domRows: number;
  cachedBlocks: number;
  selectedCount: number;
  scrollMode: ScrollMode;
  currentPage: number;
  totalPages: number;
  pageSize: number;
  totals?: TotalsSummary | null;
  totalsPending?: boolean;
  mode?: EngineMode;
  backendEngine?: string;
  status?: 'loading' | 'ready' | 'error';
  errorMessage?: string | null;
}
