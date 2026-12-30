export interface VeloxTableGridInfo {
  readonly product: 'VeloxTableGrid';
  readonly package: string;
  readonly version: string;
}

declare global {
  interface Window {
    readonly __VELOX_TABLE_GRID__?: VeloxTableGridInfo;
  }
}

export const VERSION: string =
  typeof __VTG_VERSION__ !== 'undefined' ? __VTG_VERSION__ : '0.1.0';

const PACKAGE_NAME: string =
  typeof __VTG_PACKAGE__ !== 'undefined' ? __VTG_PACKAGE__ : '@veloxtablegrid/web';

export const VELOX_TABLE_GRID_INFO: Readonly<VeloxTableGridInfo> = Object.freeze({
  product: 'VeloxTableGrid' as const,
  package: PACKAGE_NAME,
  version: VERSION,
});

export function exposeGlobalBrand(): void {
  if (typeof globalThis === 'undefined') return;
  const target = globalThis as Record<string, unknown>;
  if ('__VELOX_TABLE_GRID__' in target) return;
  try {
    Object.defineProperty(target, '__VELOX_TABLE_GRID__', {
      value: VELOX_TABLE_GRID_INFO,
      writable: false,
      configurable: false,
      enumerable: true,
    });
  } catch {
    // Ignore if globalThis is frozen/sealed by a host sandbox.
  }
}

exposeGlobalBrand();
