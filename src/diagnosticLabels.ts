import { t } from './i18n';
import type { CaptureBackendMode } from './types';

export function backendConfigLabel(mode: CaptureBackendMode | string): string {
  switch (mode) {
    case 'gdi':
      return t('diag.backendCfgGdi');
    case 'wgc':
      return t('diag.backendCfgWgc');
    default:
      return t('diag.backendCfgAuto');
  }
}

export function activeBackendLabel(backend: string): string {
  switch (backend) {
    case 'wgc_hdr':
      return t('diag.activeWgcHdr');
    case 'wgc_sdr':
      return t('diag.activeWgcSdr');
    default:
      return t('diag.activeGdi');
  }
}

export function roiSourceLabel(source: string): string {
  switch (source) {
    case 'manual':
      return t('diag.roiManual');
    case 'auto':
      return t('diag.roiAuto');
    default:
      return t('diag.roiDefault');
  }
}

export function diagnosticStageLabel(stage: string | undefined, fallback?: string): string {
  switch (stage) {
    case 'tracking':
      return t('diag.stageTracking');
    case 'in_room':
      return t('diag.stageInRoom');
    case 'occluded_self':
      return t('diag.stageOccludedSelf');
    case 'occluded_other':
      return t('diag.stageOccludedOther');
    case 'no_game':
      return t('diag.stageNoGame');
    case 'no_chevron':
      return t('diag.stageNoChevron');
    case 'no_bezel':
      return t('diag.stageNoBezel');
    case 'unmatched':
      return t('diag.stageUnmatched');
    case 'capture_error':
      return t('diag.stageCaptureError');
    case 'index_building':
      return t('diag.stageIndexBuilding');
    case 'idle':
      return t('diag.stageIdle');
    default:
      return fallback || t('diag.stageIdle');
  }
}

export function diagnosticStageDetail(stage: string | undefined, fallback?: string): string {
  switch (stage) {
    case 'tracking':
      return t('diag.detailTracking');
    case 'in_room':
      return t('diag.detailInRoom');
    case 'occluded_self':
      return t('diag.detailOccludedSelf');
    case 'occluded_other':
      return t('diag.detailOccludedOther');
    case 'no_game':
      return t('diag.detailNoGame');
    case 'no_chevron':
      return t('diag.detailNoChevron');
    case 'no_bezel':
      return t('diag.detailNoBezel');
    case 'unmatched':
      return t('diag.detailUnmatched');
    case 'capture_error':
      return t('diag.detailCaptureError');
    case 'index_building':
      return t('diag.detailIndexBuilding');
    case 'idle':
      return t('diag.detailIdle');
    default:
      return fallback || t('diag.detailIdle');
  }
}
