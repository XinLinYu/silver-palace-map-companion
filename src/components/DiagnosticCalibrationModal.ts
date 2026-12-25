import { invoke } from '@tauri-apps/api/core';
import {
  activeBackendLabel,
  backendConfigLabel,
  diagnosticStageDetail,
  diagnosticStageLabel,
  roiSourceLabel,
} from '../diagnosticLabels';
import { getResolvedLocale, t } from '../i18n';
import { iconHtml } from '../icons';
import type {
  AppConfig,
  AutoCalibrateResult,
  CaptureBackendMode,
  DiagnosticPreviewPayload,
  MinimapRoiCalibration,
  RoiTestResult,
  TrackingDiagnosticSnapshot,
} from '../types';

export interface DiagnosticCalibrationCallbacks {
  onClose: () => void;
  onChangeCaptureBackend: (mode: CaptureBackendMode) => Promise<void>;
  onConfigUpdated: (cfg: AppConfig) => void;
  onCalibrationSaved?: (cfg: AppConfig, aspectBucket: string) => void;
  onOpenGuide?: () => void;
  onRendered?: () => void;
  onNotice: (msg: string) => void;
}

export class DiagnosticCalibrationModal {
  private el: HTMLElement;
  private callbacks: DiagnosticCalibrationCallbacks;

  private visible = false;
  private closeTimer: number | null = null;
  private autoRefreshTimer: number | null = null;
  private wheelTestTimer: number | null = null;
  private autoRefreshEnabled = false;
  private busy = false;
  private openEpoch = 0;
  private pendingRefresh: { hideBriefly: boolean; syncDraft: boolean } | null = null;
  private draggingMode: 'none' | 'move' | 'resize' = 'none';

  private captureBackend: CaptureBackendMode = 'auto';
  private diagnostic: TrackingDiagnosticSnapshot | null = null;
  private preview: DiagnosticPreviewPayload | null = null;
  private testResult: RoiTestResult | null = null;
  private draftRoi: MinimapRoiCalibration = {
    cxRatio: 0.0995,
    cyRatio: 0.1316,
    rRatio: 0.0711,
    manual: false,
    refResolution: '1920x1080',
  };
  private dirty = false;
  private statusMessage: string | null = null;

  constructor(container: HTMLElement, callbacks: DiagnosticCalibrationCallbacks) {
    this.el = container;
    this.callbacks = callbacks;
  }

  public isVisible(): boolean {
    return this.visible;
  }

  public open(config: AppConfig): void {
    if (this.closeTimer !== null) {
      window.clearTimeout(this.closeTimer);
      this.closeTimer = null;
    }
    this.captureBackend = config.captureBackend ?? 'auto';
    this.openEpoch += 1;
    this.visible = true;
    this.dirty = false;
    this.pendingRefresh = null;
    this.statusMessage = null;
    this.el.hidden = false;
    this.render(true);
    void this.refreshPreview(false, true, true);
  }

  public close(instant = false): void {
    if (!this.visible && this.el.hidden) return;
    this.openEpoch += 1;
    this.visible = false;
    this.stopAutoRefresh();
    if (this.wheelTestTimer !== null) {
      window.clearTimeout(this.wheelTestTimer);
      this.wheelTestTimer = null;
    }
    this.pendingRefresh = null;
    this.draggingMode = 'none';
    void invoke('clear_diagnostic_preview_cache').catch(() => {});
    if (this.closeTimer !== null) {
      window.clearTimeout(this.closeTimer);
      this.closeTimer = null;
    }
    if (instant) {
      this.el.hidden = true;
      this.el.innerHTML = '';
      return;
    }
    const backdrop = this.el.querySelector('.modal-backdrop');
    backdrop?.classList.remove('is-open');
    backdrop?.classList.add('is-closing');
    this.closeTimer = window.setTimeout(() => {
      this.el.hidden = true;
      this.el.innerHTML = '';
      this.closeTimer = null;
    }, 170);
  }

  /** Injects a synthetic preview payload in selftest mode to audit pixel-exact SVG circle alignment & UI states. */
  public applySyntheticPreviewForTest(payload: DiagnosticPreviewPayload): void {
    this.openEpoch += 1;
    this.preview = payload;
    this.diagnostic = payload.diagnostic;
    this.draftRoi = { ...payload.activeRoi };
    this.testResult = payload.testResult;
    this.statusMessage = payload.message;
    this.dirty = false;
    if (this.visible) {
      this.render(false);
    }
  }

  public syncBackendConfig(mode: CaptureBackendMode): void {
    this.captureBackend = mode;
    if (this.visible) {
      this.render(false);
    }
  }

  public refreshLocale(): void {
    if (this.visible) {
      this.render(false);
    }
  }

  private stopAutoRefresh(): void {
    if (this.autoRefreshTimer !== null) {
      window.clearInterval(this.autoRefreshTimer);
      this.autoRefreshTimer = null;
    }
  }

  private startAutoRefresh(): void {
    this.stopAutoRefresh();
    if (!this.autoRefreshEnabled || !this.visible) return;
    this.autoRefreshTimer = window.setInterval(() => {
      if (!this.visible || this.busy || this.draggingMode !== 'none') return;
      void this.refreshPreview(false, false);
    }, 1400);
  }

  private async refreshPreview(
    hideBriefly: boolean,
    syncDraft: boolean,
    queueIfBusy = false,
  ): Promise<void> {
    if (this.busy) {
      if (queueIfBusy) {
        this.pendingRefresh = { hideBriefly, syncDraft };
      }
      return;
    }
    this.busy = true;
    this.updateBusyState();
    const epoch = this.openEpoch;
    try {
      const prevOk = Boolean(this.preview?.ok && this.preview.imageDataUrl);
      const prevWideW = this.preview?.wideRect[2] ?? 0;
      const prevWideH = this.preview?.wideRect[3] ?? 0;
      const prevBackend = this.diagnostic?.activeBackend ?? '';

      const res = await invoke<DiagnosticPreviewPayload>('capture_diagnostic_preview', {
        hideWindowBriefly: hideBriefly,
      });
      if (!this.visible || this.openEpoch !== epoch) return;
      this.preview = res;
      this.diagnostic = res.diagnostic;
      if (syncDraft || !this.dirty) {
        this.draftRoi = { ...res.activeRoi };
        this.dirty = false;
      }
      this.testResult = res.testResult;
      this.statusMessage = res.message;
      // If user requested hide-briefly on single-screen GDI, keep static snapshot for calm calibration
      if (hideBriefly && this.autoRefreshEnabled) {
        this.autoRefreshEnabled = false;
        this.stopAutoRefresh();
      }
      const sameStageShape =
        prevOk &&
        res.ok &&
        Boolean(res.imageDataUrl) &&
        res.wideRect[2] === prevWideW &&
        res.wideRect[3] === prevWideH &&
        res.diagnostic.activeBackend === prevBackend;
      if (sameStageShape && this.patchLivePreviewInPlace()) {
        this.patchOverlayInPlace();
      } else {
        this.render(false);
      }
    } catch (err) {
      if (!this.visible || this.openEpoch !== epoch) return;
      this.statusMessage = t('diag.errRefreshPreview', { err: String(err) });
      this.render(false);
    } finally {
      this.busy = false;
      this.updateBusyState();
      const nextReq = this.pendingRefresh;
      this.pendingRefresh = null;
      if (nextReq && this.visible) {
        void this.refreshPreview(nextReq.hideBriefly, nextReq.syncDraft, false);
      }
    }
  }

  private async runAutoDetect(): Promise<void> {
    if (this.busy) return;
    const epoch = this.openEpoch;
    if (!this.preview?.ok) {
      await this.refreshPreview(Boolean(this.preview?.occludedBySelf), true);
      if (!this.visible || this.openEpoch !== epoch || !this.preview?.ok) return;
    }
    this.busy = true;
    this.updateBusyState();
    try {
      const res = await invoke<AutoCalibrateResult>('auto_calibrate_minimap_roi');
      if (!this.visible || this.openEpoch !== epoch) return;
      this.statusMessage = res.message;
      if (res.found && res.calibration) {
        this.draftRoi = { ...res.calibration };
        this.dirty = true;
        this.testResult = res.testResult;
      }
      this.render(false);
    } catch (err) {
      if (!this.visible || this.openEpoch !== epoch) return;
      this.statusMessage = String(err);
      this.render(false);
    } finally {
      this.busy = false;
      this.updateBusyState();
    }
  }

  private async runTestDraft(): Promise<void> {
    if (this.busy || !this.preview?.ok) return;
    const epoch = this.openEpoch;
    this.busy = true;
    this.updateBusyState();
    try {
      const res = await invoke<RoiTestResult>('test_minimap_roi_calibration', {
        cxRatio: this.draftRoi.cxRatio,
        cyRatio: this.draftRoi.cyRatio,
        rRatio: this.draftRoi.rRatio,
      });
      if (!this.visible || this.openEpoch !== epoch) return;
      this.testResult = res;
      this.statusMessage = res.message;
      if (!this.patchLivePreviewInPlace()) {
        this.render(false);
      }
    } catch (err) {
      if (!this.visible || this.openEpoch !== epoch) return;
      this.statusMessage = String(err);
      this.render(false);
    } finally {
      this.busy = false;
      this.updateBusyState();
    }
  }

  private async saveCalibration(): Promise<void> {
    if (this.busy) return;
    const epoch = this.openEpoch;
    const bucket = this.preview?.aspectBucket ?? this.diagnostic?.aspectBucket ?? '16:9';
    const cw = this.preview?.clientRect[2] || this.diagnostic?.clientWidth || 1920;
    const ch = this.preview?.clientRect[3] || this.diagnostic?.clientHeight || 1080;
    const payload: MinimapRoiCalibration = {
      cxRatio: this.draftRoi.cxRatio,
      cyRatio: this.draftRoi.cyRatio,
      rRatio: this.draftRoi.rRatio,
      manual: true,
      refResolution: `${cw}x${ch}`,
    };
    this.busy = true;
    this.updateBusyState();
    try {
      const nextCfg = await invoke<AppConfig>('save_minimap_roi_calibration', {
        aspectBucket: bucket,
        calibration: payload,
      });
      this.dirty = false;
      this.callbacks.onConfigUpdated(nextCfg);
      if (this.preview) {
        this.preview.roiSource = 'manual';
        this.preview.activeRoi = { ...payload };
      }
      if (this.diagnostic) {
        this.diagnostic.roiSource = 'manual';
        this.diagnostic.activeRoi = { ...payload };
      }
      if (this.callbacks.onCalibrationSaved) {
        this.callbacks.onCalibrationSaved(nextCfg, bucket);
      } else {
        this.callbacks.onNotice(t('diag.savedNotice', { bucket }));
      }
      if (!this.visible || this.openEpoch !== epoch) return;
      await this.runTestDraftQuiet();
      if (!this.visible || this.openEpoch !== epoch) return;
      this.render(false);
    } catch (err) {
      if (!this.visible || this.openEpoch !== epoch) return;
      this.statusMessage = t('diag.errSaveCalib', { err: String(err) });
      this.render(false);
    } finally {
      this.busy = false;
      this.updateBusyState();
    }
  }

  private async runTestDraftQuiet(): Promise<void> {
    if (!this.preview?.ok) return;
    try {
      this.testResult = await invoke<RoiTestResult>('test_minimap_roi_calibration', {
        cxRatio: this.draftRoi.cxRatio,
        cyRatio: this.draftRoi.cyRatio,
        rRatio: this.draftRoi.rRatio,
      });
      this.statusMessage = this.testResult.message;
    } catch {
      // ignore
    }
  }

  private async resetCalibration(): Promise<void> {
    if (this.busy) return;
    const bucket = this.preview?.aspectBucket ?? this.diagnostic?.aspectBucket ?? '16:9';
    this.busy = true;
    this.updateBusyState();
    try {
      const nextCfg = await invoke<AppConfig>('reset_minimap_roi_calibration', {
        aspectBucket: bucket,
      });
      this.dirty = false;
      this.callbacks.onConfigUpdated(nextCfg);
      if (this.preview) {
        this.draftRoi = { ...this.preview.defaultRoi };
        this.preview.roiSource = 'default';
        this.preview.activeRoi = { ...this.preview.defaultRoi };
      }
      if (this.diagnostic) {
        this.diagnostic.roiSource = 'default';
      }
      this.callbacks.onNotice(t('diag.resetNotice', { bucket }));
      await this.runTestDraftQuiet();
      this.render(false);
    } catch (err) {
      this.statusMessage = t('diag.errResetCalib', { err: String(err) });
      this.render(false);
    } finally {
      this.busy = false;
      this.updateBusyState();
    }
  }

  private async copyDiagnosticSummary(): Promise<void> {
    const d = this.diagnostic;
    if (!d) return;
    const hdrText = d.hdrEnabled
      ? t('diag.hdrOn', { nits: d.sdrWhiteNits })
      : d.hdrSupported
        ? t('diag.hdrSupportedOff')
        : t('diag.hdrOff');
    const wgcText = d.wgcSupported
      ? d.wgcBorderlessSupported
        ? t('diag.wgcBorderless')
        : t('diag.wgcYellowBorder')
      : t('diag.wgcUnsupported');
    const gameText = d.gameDetected
      ? `${d.gameTitle ?? t('diag.metricRecognized')} (${d.clientWidth}x${d.clientHeight}, ${d.aspectBucket})`
      : t('diag.metricNotDetected');
    const lines = [
      `=== ${t('app.title')} · ${t('diag.modalTitle')} ===`,
      `${t('settings.diagStatus')}: ${diagnosticStageLabel(d.stage, d.stageLabel)} (${d.stage})`,
      `${t('settings.captureBackend')}: ${backendConfigLabel(d.captureBackendConfig)} -> ${activeBackendLabel(d.activeBackend)}`,
      d.autoFallbackReason ? `Fallback: ${d.autoFallbackReason}` : null,
      `${t('diag.metricHdr')}: ${hdrText}`,
      `${t('diag.metricWgc')}: ${wgcText}`,
      `${t('diag.metricGameWindow')}: ${gameText}`,
      `${t('diag.metricRoiSource')}: ${roiSourceLabel(d.roiSource)} (cx=${(d.activeRoi.cxRatio * 100).toFixed(2)}%, cy=${(d.activeRoi.cyRatio * 100).toFixed(2)}%, r=${(d.activeRoi.rRatio * 100).toFixed(2)}%)`,
      `${t('diag.metricLatency')}: conf ${(d.confidence * 100).toFixed(0)}%, cap ${d.captureMs.toFixed(1)}ms, match ${d.matchMs.toFixed(1)}ms`,
    ].filter(Boolean);
    try {
      await navigator.clipboard.writeText(lines.join('\n'));
      this.callbacks.onNotice(t('diag.copiedSummary'));
    } catch {
      this.callbacks.onNotice(t('diag.copySummaryFail'));
    }
  }

  private updateBusyState(): void {
    const p = this.preview;
    const roiSrc = p?.roiSource ?? this.diagnostic?.roiSource ?? 'default';
    this.el.querySelectorAll<HTMLButtonElement>('[data-diag-action]').forEach((btn) => {
      if (this.busy) {
        btn.disabled = true;
        return;
      }
      if (btn.id === 'btnDiagTest') {
        btn.disabled = !p?.ok;
      } else if (btn.id === 'btnDiagSave') {
        btn.disabled = !p?.ok && !this.dirty;
      } else if (btn.id === 'btnDiagReset') {
        btn.disabled = roiSrc === 'default' && !this.dirty;
      } else {
        btn.disabled = false;
      }
    });
  }

  /** Patches preview image, verdict chips, and telemetry cards in place without destroying DOM/focus/scroll. */
  private patchLivePreviewInPlace(): boolean {
    const d = this.diagnostic;
    const p = this.preview;
    const imgEl = this.el.querySelector<HTMLImageElement>('#diagPreviewImg');
    const verdictHost = this.el.querySelector<HTMLElement>('#diagVerdictHost');
    const rightCol = this.el.querySelector<HTMLElement>('#diagRightStatusHost');
    if (!verdictHost || !rightCol) return false;
    if (imgEl && p?.ok && p.imageDataUrl && imgEl.src !== p.imageDataUrl) {
      imgEl.src = p.imageDataUrl;
    }
    verdictHost.innerHTML = this.renderVerdictHtml();
    rightCol.innerHTML = this.renderStatusAndMetricsHtml(d, p?.roiSource ?? d?.roiSource ?? 'default');
    this.updateBusyState();
    this.callbacks.onRendered?.();
    return true;
  }

  /** Computes SVG overlay coordinates of the draft circle inside the preview image box (viewBox = wideW × wideH). */
  private computeOverlayGeometry(): {
    wideW: number;
    wideH: number;
    cxLocal: number;
    cyLocal: number;
    rPx: number;
    cxClient: number;
    cyClient: number;
    clientW: number;
    clientH: number;
  } {
    const p = this.preview;
    const cw = Math.max(1, p?.clientRect[2] || this.diagnostic?.clientWidth || 1920);
    const ch = Math.max(1, p?.clientRect[3] || this.diagnostic?.clientHeight || 1080);
    const ww = Math.max(1, p?.wideRect[2] || Math.round(cw * 0.44));
    const wh = Math.max(1, p?.wideRect[3] || Math.round(ch * 0.44));
    const offX = p ? p.wideRect[0] - p.clientRect[0] : 0;
    const offY = p ? p.wideRect[1] - p.clientRect[1] : 0;
    const minDim = Math.min(cw, ch);
    const cxClient = this.draftRoi.cxRatio * cw;
    const cyClient = this.draftRoi.cyRatio * ch;
    const rPx = this.draftRoi.rRatio * minDim;
    return {
      wideW: ww,
      wideH: wh,
      cxLocal: cxClient - offX,
      cyLocal: cyClient - offY,
      rPx,
      cxClient,
      cyClient,
      clientW: cw,
      clientH: ch,
    };
  }

  /** Fast in-place SVG & readout sync while dragging or sliding without rebuilding the modal DOM. */
  private patchOverlayInPlace(): void {
    const g = this.computeOverlayGeometry();
    const circle = this.el.querySelector<SVGCircleElement>('#diagRoiCircle');
    const outer = this.el.querySelector<SVGRectElement>('#diagRoiBox');
    const hLine = this.el.querySelector<SVGLineElement>('#diagCrossH');
    const vLine = this.el.querySelector<SVGLineElement>('#diagCrossV');
    const dot = this.el.querySelector<SVGCircleElement>('#diagCenterDot');
    const handle = this.el.querySelector<SVGCircleElement>('#diagResizeHandle');
    if (circle) {
      circle.setAttribute('cx', g.cxLocal.toFixed(1));
      circle.setAttribute('cy', g.cyLocal.toFixed(1));
      circle.setAttribute('r', g.rPx.toFixed(1));
    }
    if (outer) {
      const half = g.rPx * 1.44;
      outer.setAttribute('x', (g.cxLocal - half).toFixed(1));
      outer.setAttribute('y', (g.cyLocal - half).toFixed(1));
      outer.setAttribute('width', (half * 2).toFixed(1));
      outer.setAttribute('height', (half * 2).toFixed(1));
    }
    if (hLine) {
      hLine.setAttribute('x1', (g.cxLocal - 10).toFixed(1));
      hLine.setAttribute('x2', (g.cxLocal + 10).toFixed(1));
      hLine.setAttribute('y1', g.cyLocal.toFixed(1));
      hLine.setAttribute('y2', g.cyLocal.toFixed(1));
    }
    if (vLine) {
      vLine.setAttribute('x1', g.cxLocal.toFixed(1));
      vLine.setAttribute('x2', g.cxLocal.toFixed(1));
      vLine.setAttribute('y1', (g.cyLocal - 10).toFixed(1));
      vLine.setAttribute('y2', (g.cyLocal + 10).toFixed(1));
    }
    if (dot) {
      dot.setAttribute('cx', g.cxLocal.toFixed(1));
      dot.setAttribute('cy', g.cyLocal.toFixed(1));
    }
    if (handle) {
      handle.setAttribute('cx', (g.cxLocal + g.rPx * 0.7071).toFixed(1));
      handle.setAttribute('cy', (g.cyLocal + g.rPx * 0.7071).toFixed(1));
    }

    const inpCx = this.el.querySelector<HTMLInputElement>('#rngDiagCx');
    const inpCy = this.el.querySelector<HTMLInputElement>('#rngDiagCy');
    const inpR = this.el.querySelector<HTMLInputElement>('#rngDiagR');
    if (inpCx && document.activeElement !== inpCx) {
      inpCx.value = String(Math.round(this.draftRoi.cxRatio * 10000));
    }
    if (inpCy && document.activeElement !== inpCy) {
      inpCy.value = String(Math.round(this.draftRoi.cyRatio * 10000));
    }
    if (inpR && document.activeElement !== inpR) {
      inpR.value = String(Math.round(this.draftRoi.rRatio * 10000));
    }

    const valCx = this.el.querySelector('#valDiagCx');
    const valCy = this.el.querySelector('#valDiagCy');
    const valR = this.el.querySelector('#valDiagR');
    if (valCx) valCx.textContent = `${Math.round(g.cxClient)}px (${(this.draftRoi.cxRatio * 100).toFixed(1)}%)`;
    if (valCy) valCy.textContent = `${Math.round(g.cyClient)}px (${(this.draftRoi.cyRatio * 100).toFixed(1)}%)`;
    if (valR) valR.textContent = `${Math.round(g.rPx)}px (${(this.draftRoi.rRatio * 100).toFixed(1)}%)`;

    const roiSrcEl = this.el.querySelector('#valDiagRoiSrc');
    if (roiSrcEl) {
      const roiSrc = this.preview?.roiSource ?? this.diagnostic?.roiSource ?? 'default';
      roiSrcEl.textContent = `${roiSourceLabel(roiSrc)}${this.dirty ? t('diag.unsavedTag') : ''}`;
    }
    if (!this.busy) {
      this.updateBusyState();
    }
  }

  private resolveLocalizedVerdictMessage(): string {
    const tr = this.testResult;
    if (getResolvedLocale() === 'zh-CN') {
      return this.statusMessage ?? tr?.message ?? '';
    }
    if (tr) {
      if (tr.mapMatched) {
        return t('diag.verdictMatched', { pct: Math.round(tr.confidence * 100) });
      }
      if (tr.stage === 'in_room') {
        return t('diag.verdictInRoom');
      }
      if (!tr.chevronOk) {
        return t('diag.verdictNoChevron');
      }
      if (!tr.bezelOk) {
        return t('diag.verdictNoBezel');
      }
      return t('diag.verdictUnmatched');
    }
    if (this.preview?.ok) {
      return t('diag.verdictPreviewReady');
    }
    const stage = this.diagnostic?.stage;
    if (stage) {
      return diagnosticStageDetail(stage, this.statusMessage ?? undefined);
    }
    return this.statusMessage ?? '';
  }

  private renderVerdictHtml(): string {
    const verdictMsg = this.resolveLocalizedVerdictMessage();
    if (this.testResult) {
      const mapChipText = this.testResult.mapMatched
        ? t('diag.chipMapMatched', { pct: Math.round(this.testResult.confidence * 100) })
        : this.testResult.stage === 'in_room'
          ? t('diag.chipInRoom')
          : t('diag.chipUnmatched');
      return `
      <div class="diag-verdict-card">
        <div class="diag-verdict-chips">
          <span class="diag-chip ${this.testResult.chevronOk ? 'is-ok' : 'is-fail'}">${iconHtml(this.testResult.chevronOk ? 'check' : 'x', 12)}<span>${escapeHtml(t('diag.chipArrow'))}</span></span>
          <span class="diag-chip ${this.testResult.bezelOk ? 'is-ok' : 'is-fail'}">${iconHtml(this.testResult.bezelOk ? 'check' : 'x', 12)}<span>${escapeHtml(t('diag.chipBezel'))}</span></span>
          <span class="diag-chip ${this.testResult.mapMatched ? 'is-ok' : this.testResult.stage === 'in_room' ? 'is-warn' : 'is-fail'}">${iconHtml(this.testResult.mapMatched ? 'check' : 'alertTriangle', 12)}<span>${escapeHtml(mapChipText)}</span></span>
        </div>
        <div class="diag-verdict-msg">${escapeHtml(verdictMsg)}</div>
      </div>
    `;
    }
    if (verdictMsg) {
      return `<div class="diag-verdict-card"><div class="diag-verdict-msg">${escapeHtml(verdictMsg)}</div></div>`;
    }
    return '';
  }

  private renderStatusAndMetricsHtml(d: TrackingDiagnosticSnapshot | null, roiSrc: string): string {
    const stageTone = getStageTone(d?.stage ?? 'idle');
    const stageTitle = d ? diagnosticStageLabel(d.stage, d.stageLabel) : t('diag.detectingStatus');
    const gameWinText = d?.gameDetected
      ? `${d.gameTitle ?? t('diag.metricRecognized')} (${d.clientWidth}×${d.clientHeight})`
      : t('diag.metricNotDetected');
    const hdrText = d?.hdrEnabled
      ? t('diag.hdrOn', { nits: d.sdrWhiteNits })
      : d?.hdrSupported
        ? t('diag.hdrSupportedOff')
        : t('diag.hdrOff');
    const wgcText = d?.wgcSupported
      ? d.wgcBorderlessSupported
        ? t('diag.wgcBorderless')
        : t('diag.wgcYellowBorder')
      : t('diag.wgcUnsupported');
    const roiText = `${roiSourceLabel(roiSrc)}${this.dirty ? t('diag.unsavedTag') : ''}`;
    const modeText =
      d?.northUp === true
        ? t('diag.modeNorthUp')
        : d?.northUp === false
          ? t('diag.modeRotating')
          : t('diag.modePending');

    return `
      <div class="diag-status-banner is-${stageTone}">
        <span class="diag-status-dot"></span>
        <div class="diag-status-body">
          <div class="diag-status-title">${escapeHtml(stageTitle)}</div>
          <div class="diag-status-detail">${escapeHtml(d ? diagnosticStageDetail(d.stage, d.stageDetail) : '')}</div>
        </div>
      </div>

      <div id="diagVerdictHost">${this.renderVerdictHtml()}</div>

      <div class="diag-metrics-card">
        <div class="diag-metric-row">
          <span class="diag-metric-k">${escapeHtml(t('diag.metricGameWindow'))}</span>
          <span class="diag-metric-v" title="${escapeHtml(gameWinText)}">${escapeHtml(gameWinText)}</span>
        </div>
        <div class="diag-metric-row">
          <span class="diag-metric-k">${escapeHtml(t('diag.metricActiveBackend'))}</span>
          <span class="diag-metric-v" title="${escapeHtml(activeBackendLabel(d?.activeBackend ?? 'gdi'))}">${escapeHtml(activeBackendLabel(d?.activeBackend ?? 'gdi'))}</span>
        </div>
        ${
          d?.autoFallbackReason
            ? `<div class="diag-fallback-note">${iconHtml('alertTriangle', 12)}<span>${escapeHtml(d.autoFallbackReason)}</span></div>`
            : ''
        }
        <div class="diag-metric-row">
          <span class="diag-metric-k">${escapeHtml(t('diag.metricHdr'))}</span>
          <span class="diag-metric-v" title="${escapeHtml(hdrText)}">${escapeHtml(hdrText)}</span>
        </div>
        <div class="diag-metric-row">
          <span class="diag-metric-k">${escapeHtml(t('diag.metricWgc'))}</span>
          <span class="diag-metric-v" title="${escapeHtml(wgcText)}">${escapeHtml(wgcText)}</span>
        </div>
        <div class="diag-metric-row">
          <span class="diag-metric-k">${escapeHtml(t('diag.metricRoiSource'))}</span>
          <span class="diag-metric-v" id="valDiagRoiSrc" title="${escapeHtml(roiText)}">${escapeHtml(roiText)}</span>
        </div>
        <div class="diag-metric-row">
          <span class="diag-metric-k">${escapeHtml(t('diag.metricLatency'))}</span>
          <span class="diag-metric-v">${
            d ? `${d.captureMs.toFixed(1)} ms / ${d.matchMs.toFixed(1)} ms` : '--'
          }</span>
        </div>
        <div class="diag-metric-row">
          <span class="diag-metric-k">${escapeHtml(t('diag.metricMinimapMode'))}</span>
          <span class="diag-metric-v">${escapeHtml(modeText)}</span>
        </div>
      </div>
    `;
  }

  private render(justOpened: boolean): void {
    const savedScrollTop = justOpened ? 0 : (this.el.querySelector('.diag-modal-card')?.scrollTop ?? 0);
    const d = this.diagnostic;
    const p = this.preview;
    const g = this.computeOverlayGeometry();
    const bucket = p?.aspectBucket ?? d?.aspectBucket ?? '16:9';
    const roiSrc = p?.roiSource ?? d?.roiSource ?? 'default';
    const isWgcActive = d?.activeBackend === 'wgc_sdr' || d?.activeBackend === 'wgc_hdr';

    const emptyTitle = p?.occludedBySelf
      ? t('diag.emptyOccludedTitle')
      : d?.gameDetected
        ? t('diag.emptyNoPreviewTitle')
        : t('diag.emptyNoGameTitle');

    const previewStageHtml =
      p?.ok && p.imageDataUrl
        ? `
        <div class="diag-canvas-wrap" id="diagCanvasWrap">
          <div class="diag-canvas-stage" id="diagCanvasStage" style="aspect-ratio:${g.wideW}/${g.wideH};">
            <img class="diag-preview-img" id="diagPreviewImg" src="${p.imageDataUrl}" alt="${escapeHtml(t('diag.modalTitle'))}" draggable="false" />
            <svg class="diag-roi-svg" id="diagRoiSvg" viewBox="0 0 ${g.wideW} ${g.wideH}" preserveAspectRatio="none">
              <rect id="diagRoiBox" class="diag-roi-box" x="${(g.cxLocal - g.rPx * 1.44).toFixed(1)}" y="${(g.cyLocal - g.rPx * 1.44).toFixed(1)}" width="${(g.rPx * 2.88).toFixed(1)}" height="${(g.rPx * 2.88).toFixed(1)}" rx="6" />
              <circle id="diagRoiCircle" class="diag-roi-circle" cx="${g.cxLocal.toFixed(1)}" cy="${g.cyLocal.toFixed(1)}" r="${g.rPx.toFixed(1)}" />
              <line id="diagCrossH" class="diag-roi-cross" x1="${(g.cxLocal - 10).toFixed(1)}" y1="${g.cyLocal.toFixed(1)}" x2="${(g.cxLocal + 10).toFixed(1)}" y2="${g.cyLocal.toFixed(1)}" />
              <line id="diagCrossV" class="diag-roi-cross" x1="${g.cxLocal.toFixed(1)}" y1="${(g.cyLocal - 10).toFixed(1)}" x2="${g.cxLocal.toFixed(1)}" y2="${(g.cyLocal + 10).toFixed(1)}" />
              <circle id="diagCenterDot" class="diag-roi-center" cx="${g.cxLocal.toFixed(1)}" cy="${g.cyLocal.toFixed(1)}" r="4.5" />
              <circle id="diagResizeHandle" class="diag-roi-handle" cx="${(g.cxLocal + g.rPx * 0.7071).toFixed(1)}" cy="${(g.cyLocal + g.rPx * 0.7071).toFixed(1)}" r="8" />
            </svg>
          </div>
          <div class="diag-canvas-tip">${escapeHtml(t('diag.canvasTip'))}</div>
        </div>
      `
        : `
        <div class="diag-empty-stage">
          <div class="diag-empty-icon">${iconHtml(p?.occludedBySelf ? 'eyeOff' : 'monitor', 28)}</div>
          <div class="diag-empty-title">${escapeHtml(emptyTitle)}</div>
          <div class="diag-empty-desc">${escapeHtml(p?.message ?? t('diag.emptyDefaultDesc'))}</div>
          <div class="diag-empty-actions">
            ${
              p?.occludedBySelf
                ? `<button type="button" class="tb-btn primary" id="btnDiagSnapHide" data-diag-action="1">${iconHtml('scanEye', 15)}<span>${escapeHtml(t('diag.btnSnapHideLong'))}</span></button>
                   ${d?.wgcSupported ? `<button type="button" class="tb-btn" id="btnDiagSwitchWgc" data-diag-action="1">${iconHtml('sparkles', 15)}<span>${escapeHtml(t('diag.btnSwitchWgcLong'))}</span></button>` : ''}`
                : `<button type="button" class="tb-btn primary" id="btnDiagRefreshEmpty" data-diag-action="1">${iconHtml('refreshCw', 15)}<span>${escapeHtml(t('diag.btnRefreshEmpty'))}</span></button>`
            }
          </div>
        </div>
      `;

    this.el.innerHTML = `
      <div class="modal-backdrop ${justOpened ? 'is-open' : ''}" id="diagBackdrop">
        <div class="modal-card diag-modal-card">
          <div class="modal-header diag-header">
            <div class="diag-header-left">
              <div class="modal-title with-icon">
                ${iconHtml('activity', 17)}
                <span>${escapeHtml(t('diag.modalTitle'))}</span>
              </div>
              <span class="diag-aspect-pill">${escapeHtml(bucket)}</span>
            </div>
            <div class="diag-header-right">
              <div class="diag-backend-seg" title="${escapeHtml(t('diag.backendSwitchTip'))}">
                ${(['auto', 'gdi', 'wgc'] as CaptureBackendMode[])
                  .map((m) => {
                    const disabled = m === 'wgc' && d !== null && !d.wgcSupported;
                    return `<button type="button" class="dp-seg-btn ${this.captureBackend === m ? 'active' : ''}" data-diag-backend="${m}" ${disabled ? 'disabled' : ''}>${escapeHtml(backendConfigLabel(m))}</button>`;
                  })
                  .join('')}
              </div>
              <button type="button" class="tb-btn icon-only" id="btnDiagGuide" title="${escapeHtml(t('diag.modalGuide'))}">${iconHtml('helpCircle', 15)}</button>
              <button type="button" class="tb-btn icon-only" id="btnCloseDiag" title="${escapeHtml(t('app.close'))}">${iconHtml('x', 16)}</button>
            </div>
          </div>

          <div class="diag-body-grid">
            <div class="diag-left-col">
              <div class="diag-toolbar-row">
                <button type="button" class="tb-btn ${p?.occludedBySelf ? '' : 'primary'}" id="btnDiagRefresh" data-diag-action="1">
                  ${iconHtml('refreshCw', 14)}
                  <span>${escapeHtml(isWgcActive ? t('diag.btnRefreshLive') : t('diag.btnRefreshFrame'))}</span>
                </button>
                ${
                  !isWgcActive
                    ? `<button type="button" class="tb-btn ${p?.occludedBySelf ? 'primary' : ''}" id="btnDiagHideSnap" data-diag-action="1" title="${escapeHtml(t('diag.btnHideSnapTip'))}">
                         ${iconHtml('scanEye', 14)}
                         <span>${escapeHtml(t('diag.hideRefreshBtn'))}</span>
                       </button>`
                    : `<label class="diag-auto-toggle">
                         <input type="checkbox" class="sp-switch" id="chkDiagAutoRefresh" ${this.autoRefreshEnabled ? 'checked' : ''} />
                         <span>${escapeHtml(t('diag.autoRefresh'))}</span>
                       </label>`
                }
                <button type="button" class="tb-btn" id="btnDiagAutoDetect" data-diag-action="1" title="${escapeHtml(t('diag.btnAutoDetectTip'))}">
                  ${iconHtml('sparkles', 14)}
                  <span>${escapeHtml(t('diag.autoDetectBtn'))}</span>
                </button>
              </div>

              ${previewStageHtml}

              <div class="diag-slider-grid">
                <div class="diag-slider-item">
                  <div class="diag-slider-head">
                    <span>${escapeHtml(t('diag.sliderCx'))}</span>
                    <span id="valDiagCx">${Math.round(g.cxClient)}px (${(this.draftRoi.cxRatio * 100).toFixed(1)}%)</span>
                  </div>
                  <input type="range" class="dp-range" id="rngDiagCx" min="200" max="5500" step="5" value="${Math.round(this.draftRoi.cxRatio * 10000)}" />
                </div>
                <div class="diag-slider-item">
                  <div class="diag-slider-head">
                    <span>${escapeHtml(t('diag.sliderCy'))}</span>
                    <span id="valDiagCy">${Math.round(g.cyClient)}px (${(this.draftRoi.cyRatio * 100).toFixed(1)}%)</span>
                  </div>
                  <input type="range" class="dp-range" id="rngDiagCy" min="200" max="5000" step="5" value="${Math.round(this.draftRoi.cyRatio * 10000)}" />
                </div>
                <div class="diag-slider-item">
                  <div class="diag-slider-head">
                    <span>${escapeHtml(t('diag.sliderR'))}</span>
                    <span id="valDiagR">${Math.round(g.rPx)}px (${(this.draftRoi.rRatio * 100).toFixed(1)}%)</span>
                  </div>
                  <input type="range" class="dp-range" id="rngDiagR" min="300" max="1800" step="5" value="${Math.round(this.draftRoi.rRatio * 10000)}" />
                </div>
              </div>

              <div class="diag-calib-actions">
                <button type="button" class="tb-btn" id="btnDiagTest" data-diag-action="1" ${p?.ok ? '' : 'disabled'}>
                  ${iconHtml('crosshair', 14)}
                  <span>${escapeHtml(t('diag.btnTestRing'))}</span>
                </button>
                <button type="button" class="tb-btn primary" id="btnDiagSave" data-diag-action="1" ${p?.ok || this.dirty ? '' : 'disabled'}>
                  ${iconHtml('check', 14)}
                  <span>${escapeHtml(t('diag.btnSaveBucket', { bucket }))}</span>
                </button>
                <button type="button" class="tb-btn" id="btnDiagReset" data-diag-action="1" ${roiSrc === 'default' && !this.dirty ? 'disabled' : ''}>
                  ${iconHtml('rotateCcw', 14)}
                  <span>${escapeHtml(t('diag.resetBtn'))}</span>
                </button>
              </div>
            </div>

            <div class="diag-right-col">
              <div id="diagRightStatusHost" class="diag-right-status-host">
                ${this.renderStatusAndMetricsHtml(d, roiSrc)}
              </div>

              <div class="diag-right-foot">
                <button type="button" class="tb-btn" id="btnCopyDiagSummary">
                  ${iconHtml('copy', 14)}
                  <span>${escapeHtml(t('diag.btnCopySummary'))}</span>
                </button>
              </div>
            </div>
          </div>
        </div>
      </div>
    `;

    this.bindEvents();
    if (!justOpened && savedScrollTop > 0) {
      const card = this.el.querySelector('.diag-modal-card');
      if (card) card.scrollTop = savedScrollTop;
    }
    this.callbacks.onRendered?.();
  }

  private bindEvents(): void {
    this.el.querySelector('#btnDiagGuide')?.addEventListener('click', () => {
      this.callbacks.onOpenGuide?.();
    });
    this.el.querySelector('#btnCloseDiag')?.addEventListener('click', () => {
      this.callbacks.onClose();
    });
    this.el.querySelector('#diagBackdrop')?.addEventListener('click', (e) => {
      if (e.target === e.currentTarget && !this.busy) {
        this.callbacks.onClose();
      }
    });

    this.el.querySelectorAll<HTMLButtonElement>('[data-diag-backend]').forEach((btn) => {
      btn.addEventListener('click', async () => {
        const mode = btn.dataset.diagBackend as CaptureBackendMode | undefined;
        if (!mode || mode === this.captureBackend) return;
        this.captureBackend = mode;
        await this.callbacks.onChangeCaptureBackend(mode);
        await this.refreshPreview(false, false, true);
      });
    });

    this.el.querySelector('#btnDiagRefresh')?.addEventListener('click', () => {
      void this.refreshPreview(false, false);
    });
    this.el.querySelector('#btnDiagRefreshEmpty')?.addEventListener('click', () => {
      void this.refreshPreview(false, true);
    });
    this.el.querySelector('#btnDiagHideSnap')?.addEventListener('click', () => {
      void this.refreshPreview(true, false);
    });
    this.el.querySelector('#btnDiagSnapHide')?.addEventListener('click', () => {
      void this.refreshPreview(true, true);
    });
    this.el.querySelector('#btnDiagSwitchWgc')?.addEventListener('click', async () => {
      this.captureBackend = 'wgc';
      await this.callbacks.onChangeCaptureBackend('wgc');
      await this.refreshPreview(false, true, true);
    });
    this.el.querySelector('#chkDiagAutoRefresh')?.addEventListener('change', (e) => {
      this.autoRefreshEnabled = Boolean((e.currentTarget as HTMLInputElement | null)?.checked);
      if (this.autoRefreshEnabled) {
        this.startAutoRefresh();
      } else {
        this.stopAutoRefresh();
      }
    });
    this.el.querySelector('#btnDiagAutoDetect')?.addEventListener('click', () => {
      void this.runAutoDetect();
    });
    this.el.querySelector('#btnDiagTest')?.addEventListener('click', () => {
      void this.runTestDraft();
    });
    this.el.querySelector('#btnDiagSave')?.addEventListener('click', () => {
      void this.saveCalibration();
    });
    this.el.querySelector('#btnDiagReset')?.addEventListener('click', () => {
      void this.resetCalibration();
    });
    this.el.querySelector('#btnCopyDiagSummary')?.addEventListener('click', () => {
      void this.copyDiagnosticSummary();
    });

    // Precision sliders
    const bindSlider = (id: string, key: 'cxRatio' | 'cyRatio' | 'rRatio') => {
      const inp = this.el.querySelector<HTMLInputElement>(`#${id}`);
      inp?.addEventListener('input', () => {
        const v = Number(inp.value) / 10000;
        if (!Number.isFinite(v)) return;
        this.draftRoi[key] = v;
        this.dirty = true;
        this.patchOverlayInPlace();
      });
      inp?.addEventListener('change', () => {
        void this.runTestDraft();
      });
    };
    bindSlider('rngDiagCx', 'cxRatio');
    bindSlider('rngDiagCy', 'cyRatio');
    bindSlider('rngDiagR', 'rRatio');

    // Interactive SVG circle drag & resize
    const svgEl = this.el.querySelector<SVGSVGElement>('#diagRoiSvg');
    if (svgEl && this.preview?.ok) {
      const pointerToWide = (ev: PointerEvent | WheelEvent) => {
        const rect = svgEl.getBoundingClientRect();
        const g = this.computeOverlayGeometry();
        const sx = rect.width > 0 ? g.wideW / rect.width : 1;
        const sy = rect.height > 0 ? g.wideH / rect.height : 1;
        return {
          x: (ev.clientX - rect.left) * sx,
          y: (ev.clientY - rect.top) * sy,
          g,
        };
      };

      svgEl.addEventListener('pointerdown', (e) => {
        if (e.button !== 0 || !this.preview) return;
        const target = e.target as Element | null;
        const { x, y, g } = pointerToWide(e);
        const dist = Math.hypot(x - g.cxLocal, y - g.cyLocal);
        if (target?.id === 'diagResizeHandle' || Math.abs(dist - g.rPx) <= Math.max(12, g.rPx * 0.16)) {
          this.draggingMode = 'resize';
        } else {
          this.draggingMode = 'move';
          const offX = this.preview.wideRect[0] - this.preview.clientRect[0];
          const offY = this.preview.wideRect[1] - this.preview.clientRect[1];
          this.draftRoi.cxRatio = clamp((x + offX) / g.clientW, 0.02, 0.55);
          this.draftRoi.cyRatio = clamp((y + offY) / g.clientH, 0.02, 0.50);
          this.dirty = true;
          this.patchOverlayInPlace();
        }
        svgEl.setPointerCapture(e.pointerId);
        e.preventDefault();
      });

      svgEl.addEventListener('pointermove', (e) => {
        if (this.draggingMode === 'none' || !this.preview) return;
        const { x, y, g } = pointerToWide(e);
        const offX = this.preview.wideRect[0] - this.preview.clientRect[0];
        const offY = this.preview.wideRect[1] - this.preview.clientRect[1];
        if (this.draggingMode === 'move') {
          this.draftRoi.cxRatio = clamp((x + offX) / g.clientW, 0.02, 0.55);
          this.draftRoi.cyRatio = clamp((y + offY) / g.clientH, 0.02, 0.50);
        } else if (this.draggingMode === 'resize') {
          const newR = Math.hypot(x - g.cxLocal, y - g.cyLocal);
          const minDim = Math.min(g.clientW, g.clientH);
          this.draftRoi.rRatio = clamp(newR / minDim, 0.03, 0.18);
        }
        this.dirty = true;
        this.patchOverlayInPlace();
      });

      const finishDrag = (e: PointerEvent) => {
        if (this.draggingMode === 'none') return;
        this.draggingMode = 'none';
        try {
          if (svgEl.hasPointerCapture(e.pointerId)) {
            svgEl.releasePointerCapture(e.pointerId);
          }
        } catch {
          // ignore
        }
        void this.runTestDraft();
      };
      svgEl.addEventListener('pointerup', finishDrag);
      svgEl.addEventListener('pointercancel', finishDrag);

      svgEl.addEventListener(
        'wheel',
        (e) => {
          e.preventDefault();
          const step = e.deltaY < 0 ? 0.0025 : -0.0025;
          this.draftRoi.rRatio = clamp(this.draftRoi.rRatio + step, 0.03, 0.18);
          this.dirty = true;
          this.patchOverlayInPlace();
          if (this.wheelTestTimer !== null) {
            window.clearTimeout(this.wheelTestTimer);
          }
          this.wheelTestTimer = window.setTimeout(() => {
            this.wheelTestTimer = null;
            void this.runTestDraft();
          }, 260);
        },
        { passive: false },
      );
    }
  }
}

export { activeBackendLabel, backendConfigLabel, roiSourceLabel };

function getStageTone(stage: string): 'ok' | 'warn' | 'err' {
  if (stage === 'tracking') return 'ok';
  if (stage === 'in_room' || stage === 'occluded_self' || stage === 'index_building' || stage === 'idle') {
    return 'warn';
  }
  return 'err';
}

function clamp(v: number, lo: number, hi: number): number {
  return Math.max(lo, Math.min(hi, v));
}

function escapeHtml(text: string): string {
  return text
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;');
}
