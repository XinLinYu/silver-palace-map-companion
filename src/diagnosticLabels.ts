import type { CaptureBackendMode } from './types';

export function backendConfigLabel(mode: CaptureBackendMode | string): string {
  switch (mode) {
    case 'gdi':
      return '仅 GDI';
    case 'wgc':
      return '强制 WGC';
    default:
      return '自动';
  }
}

export function activeBackendLabel(backend: string): string {
  switch (backend) {
    case 'wgc_hdr':
      return 'WGC（HDR 色调映射）';
    case 'wgc_sdr':
      return 'WGC（窗口直采）';
    default:
      return 'GDI（标准极速）';
  }
}

export function roiSourceLabel(source: string): string {
  switch (source) {
    case 'manual':
      return '手动已校准';
    case 'auto':
      return '后台自动适配';
    default:
      return '默认 16:9 公式';
  }
}
