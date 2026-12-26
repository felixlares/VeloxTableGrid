import type {
  CellValue,
  ColumnSchema,
  EngineMode,
  QueryRequest,
  QueryResponse,
  SortSpec,
  TotalsSummary,
} from './types';

// ============================================================================
// VTG1 Binary Decoder (mirrors crates/veloxtablegrid-core/src/binary.rs)
// ============================================================================
const textDecoder = new TextDecoder();

function decodeVTG1(buffer: ArrayBuffer): QueryResponse {
  const view = new DataView(buffer);
  const bytes = new Uint8Array(buffer);
  if (
    buffer.byteLength < 44 ||
    bytes[0] !== 0x56 || bytes[1] !== 0x54 || bytes[2] !== 0x47 || bytes[3] !== 0x31
  ) {
    throw new Error('Invalid VTG1 binary header');
  }

  let pos = 4;
  const offset = Number(view.getBigUint64(pos, true)); pos += 8;
  const totalRows = Number(view.getBigUint64(pos, true)); pos += 8;
  const filteredRows = Number(view.getBigUint64(pos, true)); pos += 8;
  const queryTimeUs = Number(view.getBigUint64(pos, true)); pos += 8;
  const rowCount = view.getUint32(pos, true); pos += 4;
  const colCount = view.getUint32(pos, true); pos += 4;

  const columns: string[] = new Array(colCount);
  for (let c = 0; c < colCount; c++) {
    const len = view.getUint16(pos, true); pos += 2;
    columns[c] = textDecoder.decode(bytes.subarray(pos, pos + len));
    pos += len;
  }

  const rows: CellValue[][] = new Array(rowCount);
  for (let r = 0; r < rowCount; r++) {
    const row: CellValue[] = new Array(colCount);
    for (let c = 0; c < colCount; c++) {
      const tag = bytes[pos++];
      if (tag === 0) {
        row[c] = null;
      } else if (tag === 1) {
        row[c] = Number(view.getBigInt64(pos, true));
        pos += 8;
      } else if (tag === 2) {
        row[c] = view.getFloat64(pos, true);
        pos += 8;
      } else if (tag === 3) {
        const len = view.getUint32(pos, true); pos += 4;
        row[c] = textDecoder.decode(bytes.subarray(pos, pos + len));
        pos += len;
      } else {
        throw new Error(`Unknown VTG1 cell tag: ${tag}`);
      }
    }
    rows[r] = row;
  }

  let totals: TotalsSummary | null = null;
  if (pos < bytes.length && bytes[pos++] === 1) {
    const count = Number(view.getBigUint64(pos, true)); pos += 8;
    const sumsLen = view.getUint16(pos, true); pos += 2;
    const sums: Record<string, number> = {};
    for (let i = 0; i < sumsLen; i++) {
      const kLen = view.getUint16(pos, true); pos += 2;
      const key = textDecoder.decode(bytes.subarray(pos, pos + kLen)); pos += kLen;
      sums[key] = view.getFloat64(pos, true); pos += 8;
    }
    const compLen = view.getUint16(pos, true); pos += 2;
    const computed: Record<string, number> = {};
    for (let i = 0; i < compLen; i++) {
      const kLen = view.getUint16(pos, true); pos += 2;
      const key = textDecoder.decode(bytes.subarray(pos, pos + kLen)); pos += kLen;
      computed[key] = view.getFloat64(pos, true); pos += 8;
    }
    totals = { count, sums, computed };
  }

  return {
    offset,
    limit: rowCount,
    totalRows,
    filteredRows,
    queryTimeUs,
    columns,
    rows,
    totals,
  };
}

// ============================================================================
// Local Columnar Engine (RPG / Anime Adventurer Guild Benchmark)
// ============================================================================
const KINGDOMS = [
  'Aurelia Citadel', 'Ironspire Dominion', 'Crimson Vale', 'Mistwood Sanctuary',
  'Frostpeak Keep', 'Dawnbreak Empire', 'Solaris Republic', 'Obsidian Bastion',
  'Stormwatch Isles', 'Emerald Spire', 'Valenhold Kingdom', 'Silvercrest Duchy',
  'Drakemoor Clan', 'Sunforge Guild', 'Starfall Sanctum', 'Shadowfen Order',
  'Highwind Enclave', 'Thornwall Crown', 'Moonshadow Court', 'Ashen Throne',
];

const ADVENTURERS = [
  'Kaito Takahashi', 'Lyra Ashford', 'Renji Sato', 'Freya Lindholm',
  'Sora Watanabe', 'Dante Vance', 'Aria Sterling', 'Kenji Morimoto',
  'Mira Solis', 'Leonhardt Falk', 'Yuna Hasegawa', 'Cedric Thorne',
];

const GUILD_MASTERS = [
  'Aldric Vance', 'Selene Kuroda', 'Viktor Draken', 'Elara Voss',
  'Gideon Mercer', 'Haruka Shimizu', 'Rowan Blackwood', 'Isolde Sterling',
];

const ISSUERS = [
  'Royal Herald', 'Guild Board', 'Arcane Council', 'Merchant Envoy',
  'Border Watch', 'High Chronicler',
];

const RANKS = ['S', 'A', 'B', 'C'];
const STATUSES = ['OPEN', 'CLEARED', 'FAILED', 'EXPIRED'];
const REALMS = ['NORTH', 'EAST', 'WEST', 'SOUTH', 'ABYSS'];

const DEFAULT_SCHEMA: ColumnSchema[] = [
  { name: 'id', label: 'Quest #', colType: 'int64', align: 'right', sortable: true, filterable: true, searchable: true, visible: true, minWidth: 60, defaultWidth: 92, aggregatable: false },
  { name: 'quest_code', label: 'Quest Code', colType: 'text', align: 'left', sortable: true, filterable: true, searchable: true, visible: true, minWidth: 90, defaultWidth: 128, aggregatable: false },
  { name: 'kingdom_id', label: 'Kingdom ID', colType: 'int64', align: 'right', sortable: true, filterable: true, searchable: false, visible: false, minWidth: 60, defaultWidth: 80, aggregatable: false },
  { name: 'kingdom_name', label: 'Kingdom', colType: 'text', align: 'left', sortable: true, filterable: true, searchable: true, visible: true, minWidth: 120, defaultWidth: 190, aggregatable: false },
  { name: 'adventurer_name', label: 'Adventurer', colType: 'text', align: 'left', sortable: true, filterable: true, searchable: true, visible: true, minWidth: 100, defaultWidth: 150, aggregatable: false },
  { name: 'guild_master', label: 'Guild Master', colType: 'text', align: 'left', sortable: true, filterable: true, searchable: true, visible: true, minWidth: 110, defaultWidth: 145, aggregatable: false },
  { name: 'posted_on', label: 'Posted On', colType: 'date', align: 'center', sortable: true, filterable: true, searchable: false, visible: true, minWidth: 95, defaultWidth: 108, aggregatable: false },
  { name: 'expires_on', label: 'Expires On', colType: 'date', align: 'center', sortable: true, filterable: true, searchable: false, visible: true, minWidth: 95, defaultWidth: 108, aggregatable: false },
  { name: 'issued_by', label: 'Issued By', colType: 'text', align: 'left', sortable: true, filterable: true, searchable: true, visible: false, minWidth: 100, defaultWidth: 135, aggregatable: false },
  { name: 'year', label: 'Year', colType: 'int64', align: 'center', sortable: true, filterable: true, searchable: false, visible: false, minWidth: 60, defaultWidth: 70, aggregatable: false },
  { name: 'party_size', label: 'Party', colType: 'int64', align: 'right', sortable: true, filterable: true, searchable: false, visible: true, minWidth: 60, defaultWidth: 72, aggregatable: true },
  { name: 'supply_cost', label: 'Supply Cost', colType: 'money', align: 'right', sortable: true, filterable: true, searchable: false, visible: true, minWidth: 95, defaultWidth: 122, aggregatable: true },
  { name: 'gold_bounty', label: 'Gold Bounty', colType: 'money', align: 'right', sortable: true, filterable: true, searchable: false, visible: true, minWidth: 95, defaultWidth: 125, aggregatable: true },
  { name: 'net_gold', label: 'Net Gold', colType: 'money', align: 'right', sortable: true, filterable: true, searchable: false, visible: true, minWidth: 90, defaultWidth: 118, aggregatable: true },
  { name: 'roi_pct', label: 'ROI %', colType: 'percent', align: 'right', sortable: true, filterable: true, searchable: false, visible: true, minWidth: 70, defaultWidth: 85, aggregatable: false },
  { name: 'rank_code', label: 'Rank', colType: 'badge', align: 'center', sortable: true, filterable: true, searchable: true, visible: true, minWidth: 60, defaultWidth: 72, aggregatable: false },
  { name: 'status_code', label: 'Status', colType: 'badge', align: 'center', sortable: true, filterable: true, searchable: true, visible: true, minWidth: 75, defaultWidth: 92, aggregatable: false },
  { name: 'realm', label: 'Realm', colType: 'badge', align: 'center', sortable: true, filterable: true, searchable: true, visible: true, minWidth: 70, defaultWidth: 88, aggregatable: false },
];

class LocalColumnarStore {
  len = 0;
  id!: Int32Array;
  kingdomId!: Uint8Array;
  adventurerId!: Uint8Array;
  guildMasterId!: Uint8Array;
  issuerId!: Uint8Array;
  postedOn!: Int32Array;
  expiresOn!: Int32Array;
  questNum!: Uint32Array;
  partySize!: Int32Array;
  supplyCost!: Float64Array;
  goldBounty!: Float64Array;
  netGold!: Float64Array;
  roiPct!: Float32Array;
  rankId!: Uint8Array;
  statusId!: Uint8Array;
  realmId!: Uint8Array;

  private cachedQuerySig = '';
  private cachedIndices: Int32Array | null = null;
  private cachedTotals: TotalsSummary | null = null;

  generate(rowCount: number): number {
    const t0 = performance.now();
    this.len = rowCount;
    this.id = new Int32Array(rowCount);
    this.kingdomId = new Uint8Array(rowCount);
    this.adventurerId = new Uint8Array(rowCount);
    this.guildMasterId = new Uint8Array(rowCount);
    this.issuerId = new Uint8Array(rowCount);
    this.postedOn = new Int32Array(rowCount);
    this.expiresOn = new Int32Array(rowCount);
    this.questNum = new Uint32Array(rowCount);
    this.partySize = new Int32Array(rowCount);
    this.supplyCost = new Float64Array(rowCount);
    this.goldBounty = new Float64Array(rowCount);
    this.netGold = new Float64Array(rowCount);
    this.roiPct = new Float32Array(rowCount);
    this.rankId = new Uint8Array(rowCount);
    this.statusId = new Uint8Array(rowCount);
    this.realmId = new Uint8Array(rowCount);

    let s1 = 0x12345678;
    let s2 = 0x9abcdef0;
    const kLen = KINGDOMS.length;
    const aLen = ADVENTURERS.length;
    const mLen = GUILD_MASTERS.length;
    const iLen = ISSUERS.length;

    for (let i = 0; i < rowCount; i++) {
      s1 ^= s1 << 13; s1 ^= s1 >>> 17; s1 ^= s1 << 5;
      s2 ^= s2 << 13; s2 ^= s2 >>> 17; s2 ^= s2 << 5;
      const r1 = s1 >>> 0;
      const r2 = s2 >>> 0;

      this.id[i] = rowCount - i;
      this.kingdomId[i] = r1 % kLen;
      this.adventurerId[i] = (r1 >>> 5) % aLen;
      this.guildMasterId[i] = (r1 >>> 10) % mLen;
      this.issuerId[i] = (r1 >>> 14) % iLen;

      const year = 2021 + ((r1 >>> 18) % 6);
      const month = 1 + ((r1 >>> 21) % 12);
      const day = 1 + ((r1 >>> 25) % 28);
      this.postedOn[i] = year * 10000 + month * 100 + day;
      const eMonth = month === 12 ? 1 : month + 1;
      const eYear = month === 12 ? year + 1 : year;
      this.expiresOn[i] = eYear * 10000 + eMonth * 100 + day;
      this.questNum[i] = 100000 + i;

      const party = 1 + (r2 % 12);
      const unitSupply = 120 + ((r2 >>> 9) % 4500);
      const mult = 1.15 + ((r2 >>> 18) % 65) / 100;
      const cost = Math.round(party * unitSupply * 100) / 100;
      const bounty = Math.round(cost * mult * 100) / 100;
      const net = Math.round((bounty - cost) * 100) / 100;

      this.partySize[i] = party;
      this.supplyCost[i] = cost;
      this.goldBounty[i] = bounty;
      this.netGold[i] = net;
      this.roiPct[i] = bounty > 0 ? Math.round((net / bounty) * 1000) / 10 : 0;

      this.rankId[i] = (r2 >>> 24) % 4;
      this.statusId[i] = (r2 >>> 26) % 4;
      this.realmId[i] = (r2 >>> 28) % 5;
    }

    this.cachedQuerySig = '';
    this.cachedIndices = null;
    this.cachedTotals = null;
    return performance.now() - t0;
  }

  private formatDate(packed: number): string {
    const y = (packed / 10000) | 0;
    const m = ((packed / 100) | 0) % 100;
    const d = packed % 100;
    return `${y}-${m < 10 ? '0' : ''}${m}-${d < 10 ? '0' : ''}${d}`;
  }

  private projectRow(idx: number, colNames: string[]): CellValue[] {
    const out: CellValue[] = new Array(colNames.length);
    for (let c = 0; c < colNames.length; c++) {
      switch (colNames[c]) {
        case 'id': out[c] = this.id[idx]; break;
        case 'quest_code': out[c] = `QST-${String(this.questNum[idx]).padStart(7, '0')}`; break;
        case 'kingdom_id': out[c] = this.kingdomId[idx] + 1; break;
        case 'kingdom_name': out[c] = KINGDOMS[this.kingdomId[idx]]; break;
        case 'adventurer_name': out[c] = ADVENTURERS[this.adventurerId[idx]]; break;
        case 'guild_master': out[c] = GUILD_MASTERS[this.guildMasterId[idx]]; break;
        case 'posted_on': out[c] = this.formatDate(this.postedOn[idx]); break;
        case 'expires_on': out[c] = this.formatDate(this.expiresOn[idx]); break;
        case 'issued_by': out[c] = ISSUERS[this.issuerId[idx]]; break;
        case 'year': out[c] = (this.postedOn[idx] / 10000) | 0; break;
        case 'party_size': out[c] = this.partySize[idx]; break;
        case 'supply_cost': out[c] = this.supplyCost[idx]; break;
        case 'gold_bounty': out[c] = this.goldBounty[idx]; break;
        case 'net_gold': out[c] = this.netGold[idx]; break;
        case 'roi_pct': out[c] = Math.round(this.roiPct[idx] * 10) / 10; break;
        case 'rank_code': out[c] = RANKS[this.rankId[idx]]; break;
        case 'status_code': out[c] = STATUSES[this.statusId[idx]]; break;
        case 'realm': out[c] = REALMS[this.realmId[idx]]; break;
        default: out[c] = null;
      }
    }
    return out;
  }

  query(req: QueryRequest): QueryResponse {
    const t0 = performance.now();
    const sig = JSON.stringify({
      s: req.search || '',
      sm: !!req.smartMatch,
      sc: req.searchColumns || [],
      f: req.filters || [],
      o: req.sort || [],
    });

    const colNames = req.columns && req.columns.length > 0
      ? req.columns
      : DEFAULT_SCHEMA.map((c) => c.name);

    const hasFilters = (req.filters && req.filters.length > 0) || Boolean(req.search?.trim());
    const sorts: SortSpec[] = req.sort || [];
    const isDefaultSort = sorts.length === 0 || (sorts.length === 1 && sorts[0].column === 'id' && sorts[0].desc);

    if (this.cachedQuerySig !== sig) {
      let costSum = 0;
      let bountySum = 0;
      let netSum = 0;
      let partySum = 0;

      if (!hasFilters && isDefaultSort) {
        for (let i = 0; i < this.len; i++) {
          costSum += this.supplyCost[i];
          bountySum += this.goldBounty[i];
          netSum += this.netGold[i];
          partySum += this.partySize[i];
        }
        this.cachedIndices = null;
        this.cachedTotals = makeTotals(this.len, costSum, bountySum, netSum, partySum);
      } else {
        let statusMask: Uint8Array | null = null;
        let realmMask: Uint8Array | null = null;
        let rankMask: Uint8Array | null = null;
        let yearTarget = 0;

        for (const f of req.filters || []) {
          if (!f.values.length || !f.values[0]) continue;
          if (f.column === 'status_code') {
            statusMask = buildMask(STATUSES, f.values);
          } else if (f.column === 'status_id') {
            const mask = new Uint8Array(STATUSES.length);
            for (const v of f.values) {
              const idx = parseInt(v, 10) - 1;
              if (idx >= 0 && idx < STATUSES.length) mask[idx] = 1;
            }
            statusMask = mask;
          } else if (f.column === 'realm') {
            realmMask = buildMask(REALMS, f.values);
          } else if (f.column === 'rank_code') {
            rankMask = buildMask(RANKS, f.values);
          } else if (f.column === 'year') {
            yearTarget = parseInt(f.values[0], 10) || 0;
          }
        }

        const rawSearch = (req.search || '').trim().toLowerCase();
        const tokens = rawSearch
          ? (req.smartMatch ? rawSearch.split(/\s+/) : [rawSearch])
          : [];
        const compiledTokens = tokens.map((tok) => ({
          king: KINGDOMS.map((s) => (s.toLowerCase().includes(tok) ? 1 : 0)),
          adv: ADVENTURERS.map((s) => (s.toLowerCase().includes(tok) ? 1 : 0)),
          gm: GUILD_MASTERS.map((s) => (s.toLowerCase().includes(tok) ? 1 : 0)),
          stat: STATUSES.map((s) => (s.toLowerCase().includes(tok) ? 1 : 0)),
          rlm: REALMS.map((s) => (s.toLowerCase().includes(tok) ? 1 : 0)),
          numId: /^\d+$/.test(tok) ? parseInt(tok, 10) : -1,
          qstNum: /^qst-(\d+)$/.test(tok) ? parseInt(tok.slice(4), 10) : -1,
        }));

        const matchedTmp = new Int32Array(this.len);
        let matchCount = 0;

        for (let i = 0; i < this.len; i++) {
          if (statusMask && !statusMask[this.statusId[i]]) continue;
          if (realmMask && !realmMask[this.realmId[i]]) continue;
          if (rankMask && !rankMask[this.rankId[i]]) continue;
          if (yearTarget && ((this.postedOn[i] / 10000) | 0) !== yearTarget) continue;

          let ok = true;
          for (let t = 0; t < compiledTokens.length; t++) {
            const ct = compiledTokens[t];
            if (
              !ct.king[this.kingdomId[i]] &&
              !ct.adv[this.adventurerId[i]] &&
              !ct.gm[this.guildMasterId[i]] &&
              !ct.stat[this.statusId[i]] &&
              !ct.rlm[this.realmId[i]] &&
              (ct.numId < 0 || this.id[i] !== ct.numId) &&
              (ct.qstNum < 0 || this.questNum[i] !== ct.qstNum)
            ) {
              ok = false;
              break;
            }
          }
          if (!ok) continue;

          matchedTmp[matchCount++] = i;
          costSum += this.supplyCost[i];
          bountySum += this.goldBounty[i];
          netSum += this.netGold[i];
          partySum += this.partySize[i];
        }

        const indices = matchedTmp.subarray(0, matchCount);
        if (!isDefaultSort && matchCount > 1) {
          this.sortIndices(indices, sorts);
        }
        this.cachedIndices = indices;
        this.cachedTotals = makeTotals(matchCount, costSum, bountySum, netSum, partySum);
      }

      this.cachedQuerySig = sig;
    }

    const filteredRows = this.cachedIndices ? this.cachedIndices.length : this.len;
    const start = Math.min(req.offset, filteredRows);
    const end = Math.min(start + req.limit, filteredRows);
    const rows: CellValue[][] = new Array(end - start);

    for (let i = start; i < end; i++) {
      const rowIdx = this.cachedIndices ? this.cachedIndices[i] : i;
      rows[i - start] = this.projectRow(rowIdx, colNames);
    }

    const elapsedUs = Math.round((performance.now() - t0) * 1000);
    return {
      offset: start,
      limit: req.limit,
      totalRows: this.len,
      filteredRows,
      queryTimeUs: elapsedUs,
      columns: colNames,
      rows,
      totals: req.includeTotals ? this.cachedTotals : null,
    };
  }

  private sortIndices(indices: Int32Array, sorts: SortSpec[]): void {
    const primary = sorts[0];
    const dir = primary.desc ? -1 : 1;
    switch (primary.column) {
      case 'id':
        indices.sort((a, b) => (this.id[a] - this.id[b]) * dir);
        break;
      case 'party_size':
        indices.sort((a, b) => (this.partySize[a] - this.partySize[b]) * dir);
        break;
      case 'supply_cost':
        indices.sort((a, b) => (this.supplyCost[a] - this.supplyCost[b]) * dir);
        break;
      case 'gold_bounty':
        indices.sort((a, b) => (this.goldBounty[a] - this.goldBounty[b]) * dir);
        break;
      case 'net_gold':
        indices.sort((a, b) => (this.netGold[a] - this.netGold[b]) * dir);
        break;
      case 'roi_pct':
        indices.sort((a, b) => (this.roiPct[a] - this.roiPct[b]) * dir);
        break;
      case 'posted_on':
        indices.sort((a, b) => (this.postedOn[a] - this.postedOn[b]) * dir);
        break;
      case 'expires_on':
        indices.sort((a, b) => (this.expiresOn[a] - this.expiresOn[b]) * dir);
        break;
      case 'kingdom_name':
        indices.sort((a, b) => KINGDOMS[this.kingdomId[a]].localeCompare(KINGDOMS[this.kingdomId[b]]) * dir);
        break;
      case 'adventurer_name':
        indices.sort((a, b) => ADVENTURERS[this.adventurerId[a]].localeCompare(ADVENTURERS[this.adventurerId[b]]) * dir);
        break;
      case 'guild_master':
        indices.sort((a, b) => GUILD_MASTERS[this.guildMasterId[a]].localeCompare(GUILD_MASTERS[this.guildMasterId[b]]) * dir);
        break;
      case 'status_code':
        indices.sort((a, b) => (this.statusId[a] - this.statusId[b]) * dir);
        break;
      case 'rank_code':
        indices.sort((a, b) => (this.rankId[a] - this.rankId[b]) * dir);
        break;
      case 'realm':
        indices.sort((a, b) => (this.realmId[a] - this.realmId[b]) * dir);
        break;
      default:
        indices.sort((a, b) => (this.id[a] - this.id[b]) * dir);
    }
  }
}

function buildMask(dict: string[], values: string[]): Uint8Array {
  const upper = new Set(values.map((v) => v.toUpperCase()));
  const mask = new Uint8Array(dict.length);
  for (let i = 0; i < dict.length; i++) {
    mask[i] = upper.has(dict[i].toUpperCase()) ? 1 : 0;
  }
  return mask;
}

function makeTotals(count: number, cost: number, bounty: number, net: number, party: number): TotalsSummary {
  const roi = bounty > 0 ? Math.round((net / bounty) * 1000) / 10 : 0;
  return {
    count,
    sums: {
      supply_cost: Math.round(cost * 100) / 100,
      gold_bounty: Math.round(bounty * 100) / 100,
      net_gold: Math.round(net * 100) / 100,
      party_size: party,
    },
    computed: {
      roi_pct: roi,
    },
  };
}

// ============================================================================
// Worker Controller: LRU Block Cache + Universal HTTP Fetch (VTG1 Binary or JSON)
// ============================================================================
let mode: EngineMode = 'local';
let apiUrl = 'http://127.0.0.1:8088';
let schemaUrl = '';
let queryUrl = '';
let customHeaders: Record<string, string> = {};
let fetchCredentials: RequestCredentials = 'same-origin';
let maxCachedBlocks = 24;
const localStore = new LocalColumnarStore();
const blockCache = new Map<string, QueryResponse>();
let inflightAbort: AbortController | null = null;
let totalsAbort: AbortController | null = null;
let initAbort: AbortController | null = null;
let currentInitEpoch = 0;

function putCache(key: string, resp: QueryResponse) {
  if (blockCache.has(key)) {
    blockCache.delete(key);
  } else if (blockCache.size >= maxCachedBlocks) {
    const oldest = blockCache.keys().next().value;
    if (oldest !== undefined) blockCache.delete(oldest);
  }
  blockCache.set(key, resp);
}

self.onmessage = async (event: MessageEvent) => {
  const msg = event.data;

  try {
    if (msg.type === 'init') {
      if (initAbort) initAbort.abort();
      if (inflightAbort) inflightAbort.abort();
      if (totalsAbort) totalsAbort.abort();
      initAbort = new AbortController();
      inflightAbort = null;
      totalsAbort = null;

      const initEpoch: number = msg.initEpoch ?? ++currentInitEpoch;
      currentInitEpoch = initEpoch;

      mode = msg.mode || 'local';
      apiUrl = (msg.apiUrl || 'http://127.0.0.1:8088').replace(/\/+$/, '');
      schemaUrl = msg.schemaUrl || `${apiUrl}/api/v1/schema`;
      queryUrl = msg.queryUrl || `${apiUrl}/api/v1/query`;
      customHeaders = msg.headers || {};
      fetchCredentials = msg.credentials || 'same-origin';
      maxCachedBlocks = msg.maxCachedBlocks || 24;
      blockCache.clear();

      if (mode === 'local') {
        const genMs = localStore.generate(msg.localRowCount || 1_000_000);
        if (initEpoch !== currentInitEpoch) return;
        self.postMessage({
          type: 'ready',
          initEpoch,
          mode,
          backendEngine: 'local-columnar-worker',
          schema: DEFAULT_SCHEMA,
          totalRows: localStore.len,
          initMs: genMs,
        });
      } else {
        const res = await fetch(schemaUrl, {
          method: 'GET',
          signal: initAbort.signal,
          credentials: fetchCredentials,
          headers: {
            Accept: 'application/json',
            ...customHeaders,
          },
        });
        if (!res.ok) {
          const detail = (await res.text().catch(() => '')).trim();
          throw new Error(`Schema fetch failed (${res.status})${detail ? `: ${detail}` : ''}`);
        }
        const schema: ColumnSchema[] = await res.json();
        if (initEpoch !== currentInitEpoch) return;

        // Best-effort health check so the UI can distinguish SQL DB vs server in-memory backend
        let backendEngine = 'http-remote';
        let totalRows = 0;
        if (!msg.schemaUrl) {
          try {
            const hRes = await fetch(`${apiUrl}/api/v1/health`, {
              method: 'GET',
              signal: initAbort.signal,
              credentials: fetchCredentials,
              headers: {
                Accept: 'application/json',
                ...customHeaders,
              },
            });
            if (hRes.ok) {
              const health = await hRes.json();
              if (typeof health?.engine === 'string') backendEngine = health.engine;
              if (typeof health?.totalRows === 'number') totalRows = health.totalRows;
            }
          } catch {
            // Optional endpoint; ignore if custom backend doesn't expose /api/v1/health
          }
        }
        if (initEpoch !== currentInitEpoch) return;

        if (backendEngine === 'veloxtablegrid-rust-columnar') {
          throw new Error(
            'Database not connected: veloxtablegrid-server is running in-memory fallback (DATABASE_URL / VTG_TABLE_CONFIG not set).'
          );
        }

        self.postMessage({
          type: 'ready',
          initEpoch,
          mode,
          backendEngine,
          schema,
          totalRows,
          initMs: 0,
        });
      }
      return;
    }

    if (msg.type === 'setHeaders') {
      customHeaders = msg.headers || {};
      return;
    }

    if (msg.type === 'clearCache') {
      blockCache.clear();
      return;
    }

    if (msg.type === 'cancelQuery') {
      if (inflightAbort) {
        inflightAbort.abort();
        inflightAbort = null;
      }
      if (totalsAbort) {
        totalsAbort.abort();
        totalsAbort = null;
      }
      return;
    }

    if (msg.type === 'query') {
      const req: QueryRequest = msg.payload;
      const reqId: number = msg.reqId;
      const epoch: number | undefined = msg.epoch;
      const kind: string | undefined = msg.kind;
      const blockIndex: number | undefined = msg.blockIndex;
      const cacheKey = JSON.stringify({
        m: mode,
        o: req.offset,
        l: req.limit,
        s: req.search || '',
        sm: !!req.smartMatch,
        sc: req.searchColumns || [],
        f: req.filters || [],
        so: req.sort || [],
        c: req.columns || [],
        it: !!req.includeTotals,
      });

      const cached = blockCache.get(cacheKey);
      if (cached) {
        self.postMessage({
          type: 'queryResult',
          reqId,
          epoch,
          kind,
          blockIndex,
          response: cached,
          cachedBlocks: blockCache.size,
          fromCache: true,
        });
        return;
      }

      if (mode === 'local') {
        const response = localStore.query(req);
        putCache(cacheKey, response);
        self.postMessage({
          type: 'queryResult',
          reqId,
          epoch,
          kind,
          blockIndex,
          response,
          cachedBlocks: blockCache.size,
          fromCache: false,
        });
        return;
      }

      let signal: AbortSignal;
      if (kind === 'totals') {
        if (totalsAbort) totalsAbort.abort();
        totalsAbort = new AbortController();
        signal = totalsAbort.signal;
      } else {
        if (kind === 'page' && inflightAbort) inflightAbort.abort();
        inflightAbort = new AbortController();
        signal = inflightAbort.signal;
      }

      const useBinary = mode === 'http-binary';
      const url = useBinary
        ? `${queryUrl}${queryUrl.includes('?') ? '&' : '?'}format=binary`
        : queryUrl;
      const res = await fetch(url, {
        method: 'POST',
        signal,
        credentials: fetchCredentials,
        headers: {
          'Content-Type': 'application/json',
          Accept: useBinary ? 'application/octet-stream' : 'application/json',
          ...customHeaders,
        },
        body: JSON.stringify(req),
      });

      if (!res.ok) {
        const detail = (await res.text().catch(() => '')).trim();
        throw new Error(`Query failed (${res.status})${detail ? `: ${detail}` : ''}`);
      }

      const response: QueryResponse = useBinary
        ? decodeVTG1(await res.arrayBuffer())
        : await res.json();

      putCache(cacheKey, response);
      self.postMessage({
        type: 'queryResult',
        reqId,
        epoch,
        kind,
        blockIndex,
        response,
        cachedBlocks: blockCache.size,
        fromCache: false,
      });
    }
  } catch (err: unknown) {
    if (err instanceof DOMException && err.name === 'AbortError') return;
    const message = err instanceof Error ? err.message : String(err);
    self.postMessage({
      type: 'error',
      reqId: msg.reqId,
      epoch: msg.epoch,
      initEpoch: msg.initEpoch,
      mode,
      message,
    });
  }
};
