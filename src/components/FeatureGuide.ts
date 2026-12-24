import { elevationBadgeSvg } from '../elevationIcons';
import { iconHtml } from '../icons';
import { renderNativeMedallionHtml } from '../markerVisuals';
import type { AppConfig } from '../types';

export type GuidePlacement = 'bottom' | 'right' | 'left' | 'top' | 'center' | 'auto';

export interface SpotlightTargetRect {
  x: number;
  y: number;
  width: number;
  height: number;
  borderRadius: number;
  shape: 'rect' | 'circle';
  markerId?: string;
}

export interface FeatureGuideStep {
  id: string;
  addedIn: string;
  title: string;
  /** Contiguous DOM selectors whose exact union rect will be spotlighted. */
  targetSelectors?: string[];
  /** Pick a real visible marker on the live map canvas (no camera movement). */
  mapMarkerTarget?: {
    preferElevationBadge?: boolean;
  };
  /** Tight outer padding around the target rect (px). Defaults to 2px for crisp no-bleed fit. */
  spotlightPadding?: number;
  preferredPlacement: GuidePlacement;
  /** Ensure the left sidebar is expanded on the 'legend' tab before spotlighting. */
  requireSidebarLegend?: boolean;
  /** Scroll target elements into view inside any scrollable modal/panel before measuring. */
  scrollTargetIntoView?: boolean;
  /** Optional static screenshot override (e.g. '/onboarding/hud.webp'). */
  imageSrc?: string;
  imageAlt?: string;
  renderDescription: (config: AppConfig) => string;
  renderPreview?: (config: AppConfig) => string;
}

export interface FeatureGuideCallbacks {
  getConfig: () => AppConfig;
  resolveMapMarkerTarget: (opts: {
    stepId: string;
    preferElevationBadge?: boolean;
    excludeMarkerIds?: ReadonlySet<string>;
  }) => SpotlightTargetRect | null;
  onBeforeStep: (step: FeatureGuideStep) => void;
  onFinish: (presentedIds: string[], reason: 'complete' | 'skip') => void;
}

export const FEATURE_GUIDE_STEPS: readonly FeatureGuideStep[] = [
  {
    id: 'v130_map_search',
    addedIn: '1.3.0',
    title: '切地下地图，搜宝箱与密码',
    targetSelectors: ['#selMapLayer', '#selDistrictJump', '.search-combo'],
    spotlightPadding: 2,
    preferredPlacement: 'bottom',
    renderDescription: () =>
      `点左侧下拉可以切换<strong>地面 / 地下下水道</strong>，或直接跳到指定城区。<br/>右侧搜索框支持直接搜宝箱名、区域名，输入<strong>「密码」</strong>还能一键找出带密码的保险箱。`,
  },
  {
    id: 'v130_marker_actions',
    addedIn: '1.3.0',
    title: '点位右键，一秒标收集',
    mapMarkerTarget: { preferElevationBadge: false },
    preferredPlacement: 'auto',
    renderDescription: () =>
      `地图上<strong>左键</strong>点开看实景位置图和保险箱密码，<strong>右键点一下就能直接标为已收集</strong>。<br/>按住 <kbd class="guide-kbd">Shift</kbd> + 左键拖框，还能一次批量标完一整片区域。`,
    renderPreview: () => renderMarkerActionsPreview(),
  },
  {
    id: 'v130_elevation_badges',
    addedIn: '1.3.0',
    title: '高度角标，少走弯路',
    mapMarkerTarget: { preferElevationBadge: true },
    preferredPlacement: 'auto',
    renderDescription: () =>
      `点位角落的小图标会提示它在<strong>空中、高处屋顶、建筑室内还是低处水渠</strong>，找宝箱不用上下白跑。<br/>在设置的「显示与轨迹」里，也能按高度筛选只看某一层。`,
    renderPreview: () => renderElevationPreview(),
  },
  {
    id: 'v130_track_nearest',
    addedIn: '1.3.0',
    title: '追踪最近收集品',
    targetSelectors: ['#btnFindNearest'],
    spotlightPadding: 2,
    preferredPlacement: 'bottom',
    renderDescription: (cfg) =>
      `不知道下一个去哪拿？点这里或在游戏里按 <kbd class="guide-kbd">${escapeHtml(cfg.hotkeyFindNearest || 'Alt+N')}</kbd>，自动锁定离你最近的未收集品并画虚线指路。<br/>目标在地下下水道时，会先带你去最近的下水道入口；标完还会自动接下一个。`,
    renderPreview: () => renderTrackNearestPreview(),
  },
  {
    id: 'v130_defer_later',
    addedIn: '1.3.0',
    title: '拿不到？先标「稍后再拿」',
    targetSelectors: ['.preset-btn.is-deferred-preset'],
    spotlightPadding: 2,
    preferredPlacement: 'right',
    requireSidebarLegend: true,
    renderDescription: () =>
      `遇到缺前置、等时间或暂时打不过的点位，在详情卡点时钟图标（或地图上 <kbd class="guide-kbd">Alt+右键</kbd>）就能标为<strong>稍后再拿</strong>。<br/>它不会算进完成度，点这里随时把暂存的点位集中清完。`,
    renderPreview: () => renderDeferredPreview(),
  },
  {
    id: 'v130_floating_minimap',
    addedIn: '1.3.0',
    title: '收起即变悬浮小地图',
    targetSelectors: ['#btnPill'],
    spotlightPadding: 2,
    preferredPlacement: 'bottom',
    renderDescription: (cfg) =>
      `点这里或按 <kbd class="guide-kbd">${escapeHtml(cfg.hotkeyToggle || 'Alt+M')}</kbd> 收起大窗，就会变成常驻游戏上方的<strong>悬浮小地图</strong>，实时显示周围未收集点和指北针。<br/>平时跑图完全不挡鼠标；按住 <kbd class="guide-kbd">Alt</kbd> 呼出指针后，就能拖动、缩放或直接点图标标收集。`,
    renderPreview: () => renderFloatingMinimapPreview(),
  },
  {
    id: 'v130_proximity_hud',
    addedIn: '1.3.0',
    title: '靠近提醒 HUD（游戏内自动出现）',
    preferredPlacement: 'center',
    renderDescription: (cfg) => {
      const mod = escapeHtml(cfg.hudHotkeyModifier || 'Alt');
      return `在游戏里走近未收集品时，屏幕角落会自动弹出<strong>靠近提醒 HUD</strong>，实时提示方向、距离和保险箱密码。<br/>不用切出游戏，直接按 <kbd class="guide-kbd">${mod}+1~5</kbd> 就能标为已收集，标错了按 <kbd class="guide-kbd">${mod}+X</kbd> 立刻撤销。`;
    },
    renderPreview: (cfg) => renderProximityHudPreview(cfg),
  },
  {
    id: 'v130_hotkeys_settings',
    addedIn: '1.3.0',
    title: '常用快捷键与个性化设置',
    targetSelectors: ['#btnSettings'],
    spotlightPadding: 2,
    preferredPlacement: 'bottom',
    renderDescription: () =>
      `记住下面几个常用按键，玩游戏时几乎不用切窗口。<br/>所有快捷键、悬浮小地图、HUD 提醒距离和主题配色都在设置里随时调；以后想重看引导点旁边的 <kbd class="guide-kbd">?</kbd> 即可。`,
    renderPreview: (cfg) => renderHotkeysSummaryPreview(cfg),
  },
];

export const CALIBRATION_GUIDE_STEPS: readonly FeatureGuideStep[] = [
  {
    id: 'v130_calib_auto',
    addedIn: '1.3.0',
    title: '先点「一键自动侦测」试试',
    targetSelectors: ['#btnDiagAutoDetect'],
    spotlightPadding: 3,
    preferredPlacement: 'bottom',
    scrollTargetIntoView: true,
    renderDescription: () =>
      `进游戏大世界后，先点这里就行，助手会自动帮你找到左上角的小地图并框出来。<br/>如果助手窗口正好挡住了游戏，点它之后会自动闪隐一下帮你抓图。`,
  },
  {
    id: 'v130_calib_manual',
    addedIn: '1.3.0',
    title: '定位还是不准就手动拖圆圈',
    targetSelectors: ['#diagCanvasWrap', '.diag-empty-stage', '.diag-slider-grid'],
    spotlightPadding: 4,
    preferredPlacement: 'right',
    scrollTargetIntoView: true,
    renderDescription: () =>
      `如果自动校准后人物位置还是对不上，直接在预览图里<strong>按住绿圈拖到小地图正中间</strong>，再用鼠标滚轮或拖右下角圆点把圈调成和小地图一样大。<br/>下面三个滑块也能用来一点点微调。`,
    renderPreview: () => renderManualCalibrationPreview(),
  },
  {
    id: 'v130_calib_save',
    addedIn: '1.3.0',
    title: '对齐以后记得点这里保存',
    targetSelectors: ['#btnDiagSave'],
    spotlightPadding: 3,
    preferredPlacement: 'top',
    scrollTargetIntoView: true,
    renderDescription: () =>
      `看绿圈和小地图边缘贴合好、右侧也显示识别成功以后，点一下<strong>保存校准</strong>就会立刻生效。<br/>保存过一次之后，以后每次打开软件就不会再弹出这个提醒了。`,
  },
];

export const CALIBRATION_ENTRY_GUIDE_STEPS: readonly FeatureGuideStep[] = [
  {
    id: 'v130_calib_entry_settings',
    addedIn: '1.3.0',
    title: '想校准时，点右上角「设置」',
    targetSelectors: ['#btnSettings'],
    spotlightPadding: 3,
    preferredPlacement: 'bottom',
    renderDescription: () =>
      `现在还没进游戏也没关系，等进大世界以后随时都能再校。<br/>记一下入口：平时想重新校准，先点右上角这个<strong>设置图标</strong>。`,
  },
  {
    id: 'v130_calib_entry_tab',
    addedIn: '1.3.0',
    title: '在左侧找到「定位与校准」',
    targetSelectors: ['[data-settings-tab="tracking"]'],
    spotlightPadding: 3,
    preferredPlacement: 'right',
    scrollTargetIntoView: true,
    renderDescription: () =>
      `打开设置以后，点左边这一栏的<strong>定位与校准</strong>，跟人物定位、截屏方式和小地图校准有关的都在这里面。`,
  },
  {
    id: 'v130_calib_entry_open',
    addedIn: '1.3.0',
    title: '点这里就能重新打开校准窗口',
    targetSelectors: ['#btnOpenDiagnosticModal'],
    spotlightPadding: 3,
    preferredPlacement: 'left',
    scrollTargetIntoView: true,
    renderDescription: () =>
      `进到游戏大世界之后，点一下这个<strong>打开校准界面</strong>，就能回到刚才的小地图校准窗口，点自动侦测或者手动拖圆圈保存就行。`,
  },
];

export function getUnseenGuideSteps(seenIds: readonly string[]): FeatureGuideStep[] {
  const seen = new Set(seenIds);
  return FEATURE_GUIDE_STEPS.filter((step) => !seen.has(step.id));
}

export function getUnseenCalibrationGuideSteps(seenIds: readonly string[]): FeatureGuideStep[] {
  const seen = new Set(seenIds);
  return CALIBRATION_GUIDE_STEPS.filter((step) => !seen.has(step.id));
}

export function getUnseenCalibrationEntryGuideSteps(seenIds: readonly string[]): FeatureGuideStep[] {
  const seen = new Set(seenIds);
  return CALIBRATION_ENTRY_GUIDE_STEPS.filter((step) => !seen.has(step.id));
}

export function getAllGuideStepIds(): string[] {
  return FEATURE_GUIDE_STEPS.map((s) => s.id);
}

export class FeatureGuide {
  private host: HTMLElement;
  private callbacks: FeatureGuideCallbacks;

  private activeSteps: FeatureGuideStep[] = [];
  private currentIndex = 0;
  private visible = false;
  private finishLabel = '完成';
  private pickedMarkerIdsByStep = new Map<string, string>();
  private resizeRafId: number | null = null;
  private settleTimer: number | null = null;
  private closeTimer: number | null = null;

  private overlayEl: HTMLElement | null = null;
  private scrimSvgEl: SVGSVGElement | null = null;
  private scrimPathEl: SVGPathElement | null = null;
  private ringEl: HTMLElement | null = null;
  private cardEl: HTMLElement | null = null;
  private arrowEl: HTMLElement | null = null;
  private titleEl: HTMLElement | null = null;
  private countEl: HTMLElement | null = null;
  private descEl: HTMLElement | null = null;
  private previewHostEl: HTMLElement | null = null;
  private dotsEl: HTMLElement | null = null;
  private btnSkipEl: HTMLButtonElement | null = null;
  private btnPrevEl: HTMLButtonElement | null = null;
  private btnNextEl: HTMLButtonElement | null = null;

  private readonly handleResizeBound = () => {
    if (!this.visible) return;
    if (this.resizeRafId !== null) return;
    this.resizeRafId = requestAnimationFrame(() => {
      this.resizeRafId = null;
      this.reposition();
    });
  };

  constructor(host: HTMLElement, callbacks: FeatureGuideCallbacks) {
    this.host = host;
    this.callbacks = callbacks;
    window.addEventListener('resize', this.handleResizeBound);
  }

  public isVisible(): boolean {
    return this.visible;
  }

  public getCurrentStepIndex(): number {
    return this.currentIndex;
  }

  public getActiveStepCount(): number {
    return this.activeSteps.length;
  }

  public start(steps: readonly FeatureGuideStep[], instant = false, finishLabel = '完成'): boolean {
    if (steps.length === 0) return false;
    if (this.closeTimer !== null) {
      window.clearTimeout(this.closeTimer);
      this.closeTimer = null;
    }
    this.activeSteps = [...steps];
    this.currentIndex = 0;
    this.finishLabel = finishLabel;
    this.pickedMarkerIdsByStep.clear();
    this.visible = true;

    this.mountDom();
    this.host.hidden = false;
    // Blur underlying input/button so Space or Enter never accidentally activates controls behind the guide scrim
    if (document.activeElement instanceof HTMLElement && !this.cardEl?.contains(document.activeElement)) {
      document.activeElement.blur();
    }
    this.renderCurrentStep();
    this.btnNextEl?.focus({ preventScroll: true });

    if (this.overlayEl) {
      this.overlayEl.classList.remove('is-closing');
      if (instant) {
        this.overlayEl.classList.add('is-open');
      } else {
        this.overlayEl.classList.remove('is-open');
        void this.overlayEl.offsetWidth;
        this.overlayEl.classList.add('is-open');
      }
    }
    return true;
  }

  public next(): void {
    if (!this.visible) return;
    if (this.currentIndex < this.activeSteps.length - 1) {
      this.currentIndex += 1;
      this.renderCurrentStep();
    } else {
      this.finish('complete');
    }
  }

  public prev(): void {
    if (!this.visible || this.currentIndex <= 0) return;
    this.currentIndex -= 1;
    this.renderCurrentStep();
  }

  public skip(instant = false): void {
    if (!this.visible) return;
    this.finish('skip', instant);
  }

  public handleKeydown(e: KeyboardEvent): boolean {
    if (!this.visible) return false;
    if (e.key === 'Escape') {
      e.preventDefault();
      e.stopPropagation();
      this.finish('skip');
      return true;
    }
    if (e.key === 'ArrowRight') {
      e.preventDefault();
      e.stopPropagation();
      this.next();
      return true;
    }
    if (e.key === 'Enter') {
      const active = document.activeElement;
      if (active instanceof HTMLButtonElement && this.cardEl?.contains(active)) {
        // Respect focused button (e.g., Skip or Previous) instead of overriding Enter
        return false;
      }
      e.preventDefault();
      e.stopPropagation();
      this.next();
      return true;
    }
    if (e.key === 'Tab' && this.cardEl) {
      const focusables = [this.btnSkipEl, this.btnPrevEl, this.btnNextEl].filter(
        (b): b is HTMLButtonElement => Boolean(b && !b.hidden && !b.disabled),
      );
      if (focusables.length > 0) {
        e.preventDefault();
        e.stopPropagation();
        const curIdx = focusables.indexOf(document.activeElement as HTMLButtonElement);
        const nextIdx = e.shiftKey
          ? curIdx <= 0
            ? focusables.length - 1
            : curIdx - 1
          : (curIdx + 1) % focusables.length;
        focusables[nextIdx].focus({ preventScroll: true });
        return true;
      }
    }
    if (e.key === ' ') {
      const active = document.activeElement;
      if (!(active instanceof HTMLButtonElement && this.cardEl?.contains(active))) {
        e.preventDefault();
        e.stopPropagation();
        return true;
      }
    }
    if (e.key === 'ArrowLeft') {
      e.preventDefault();
      e.stopPropagation();
      this.prev();
      return true;
    }
    return false;
  }

  public reposition(): void {
    if (!this.visible || !this.scrimSvgEl || !this.scrimPathEl || !this.ringEl || !this.cardEl || !this.arrowEl) {
      return;
    }
    const step = this.activeSteps[this.currentIndex];
    if (!step) return;

    const vw = window.innerWidth;
    const vh = window.innerHeight;
    if (vw <= 0 || vh <= 0) return;

    this.scrimSvgEl.setAttribute('viewBox', `0 0 ${vw} ${vh}`);
    const rect = this.resolveTargetRect(step);
    this.scrimPathEl.setAttribute('d', buildEvenOddScrimPath(vw, vh, rect));

    if (rect) {
      this.ringEl.style.opacity = '1';
      this.ringEl.style.left = `${rect.x}px`;
      this.ringEl.style.top = `${rect.y}px`;
      this.ringEl.style.width = `${rect.width}px`;
      this.ringEl.style.height = `${rect.height}px`;
      this.ringEl.style.borderRadius = rect.shape === 'circle' ? '9999px' : `${rect.borderRadius}px`;
    } else {
      this.ringEl.style.opacity = '0';
    }

    const cardW = this.cardEl.offsetWidth || Math.min(396, vw - 28);
    const cardH = this.cardEl.offsetHeight || 220;
    const placed = computeCardPlacement(vw, vh, cardW, cardH, rect, step.preferredPlacement);

    this.cardEl.style.left = `${Math.round(placed.left)}px`;
    this.cardEl.style.top = `${Math.round(placed.top)}px`;

    this.arrowEl.className = 'guide-arrow';
    this.arrowEl.style.left = '';
    this.arrowEl.style.top = '';
    if (placed.arrowSide) {
      this.arrowEl.style.display = 'block';
      this.arrowEl.classList.add(`is-${placed.arrowSide}`);
      if (placed.arrowSide === 'top' || placed.arrowSide === 'bottom') {
        this.arrowEl.style.left = `${Math.round(placed.arrowOffset)}px`;
      } else {
        this.arrowEl.style.top = `${Math.round(placed.arrowOffset)}px`;
      }
    } else {
      this.arrowEl.style.display = 'none';
    }
  }

  private finish(reason: 'complete' | 'skip', instant = false): void {
    const presentedIds = this.activeSteps.map((s) => s.id);
    this.visible = false;
    this.activeSteps = [];
    this.currentIndex = 0;
    this.pickedMarkerIdsByStep.clear();
    if (this.settleTimer !== null) {
      window.clearTimeout(this.settleTimer);
      this.settleTimer = null;
    }
    if (this.closeTimer !== null) {
      window.clearTimeout(this.closeTimer);
      this.closeTimer = null;
    }

    if (instant || !this.overlayEl) {
      this.host.hidden = true;
      this.host.innerHTML = '';
      this.clearRefs();
    } else {
      this.overlayEl.classList.remove('is-open');
      this.overlayEl.classList.add('is-closing');
      this.closeTimer = window.setTimeout(() => {
        this.closeTimer = null;
        if (!this.visible) {
          this.host.hidden = true;
          this.host.innerHTML = '';
          this.clearRefs();
        }
      }, 170);
    }

    this.callbacks.onFinish(presentedIds, reason);
  }

  private clearRefs(): void {
    this.overlayEl = null;
    this.scrimSvgEl = null;
    this.scrimPathEl = null;
    this.ringEl = null;
    this.cardEl = null;
    this.arrowEl = null;
    this.titleEl = null;
    this.countEl = null;
    this.descEl = null;
    this.previewHostEl = null;
    this.dotsEl = null;
    this.btnSkipEl = null;
    this.btnPrevEl = null;
    this.btnNextEl = null;
  }

  private mountDom(): void {
    if (this.overlayEl && this.host.contains(this.overlayEl)) return;
    this.host.innerHTML = `
      <div class="guide-overlay" id="featureGuideOverlay">
        <svg class="guide-scrim-svg" id="guideScrimSvg" aria-hidden="true">
          <path class="guide-scrim-path" id="guideScrimPath" fill-rule="evenodd" d=""></path>
        </svg>
        <div class="guide-spotlight-ring" id="guideSpotlightRing"></div>
        <div class="guide-card" id="guideCard" role="dialog" aria-modal="true" aria-labelledby="guideTitle">
          <div class="guide-arrow" id="guideArrow"></div>
          <div class="guide-card-head">
            <div class="guide-title-wrap">
              <span class="guide-title-dot" aria-hidden="true"></span>
              <h3 class="guide-title" id="guideTitle"></h3>
            </div>
            <span class="guide-step-count" id="guideStepCount"></span>
          </div>
          <div class="guide-body">
            <div class="guide-desc" id="guideDesc"></div>
            <div class="guide-preview-host" id="guidePreviewHost"></div>
          </div>
          <div class="guide-dots" id="guideDots"></div>
          <div class="guide-footer">
            <button type="button" class="guide-skip-link" id="btnGuideSkip">跳过</button>
            <div class="guide-footer-actions">
              <button type="button" class="guide-prev-btn" id="btnGuidePrev">上一步</button>
              <button type="button" class="guide-next-btn" id="btnGuideNext">下一步</button>
            </div>
          </div>
        </div>
      </div>
    `;

    this.overlayEl = this.host.querySelector('#featureGuideOverlay');
    this.scrimSvgEl = this.host.querySelector('#guideScrimSvg');
    this.scrimPathEl = this.host.querySelector('#guideScrimPath');
    this.ringEl = this.host.querySelector('#guideSpotlightRing');
    this.cardEl = this.host.querySelector('#guideCard');
    this.arrowEl = this.host.querySelector('#guideArrow');
    this.titleEl = this.host.querySelector('#guideTitle');
    this.countEl = this.host.querySelector('#guideStepCount');
    this.descEl = this.host.querySelector('#guideDesc');
    this.previewHostEl = this.host.querySelector('#guidePreviewHost');
    this.dotsEl = this.host.querySelector('#guideDots');
    this.btnSkipEl = this.host.querySelector('#btnGuideSkip');
    this.btnPrevEl = this.host.querySelector('#btnGuidePrev');
    this.btnNextEl = this.host.querySelector('#btnGuideNext');

    this.btnSkipEl?.addEventListener('click', () => this.finish('skip'));
    this.btnPrevEl?.addEventListener('click', () => this.prev());
    this.btnNextEl?.addEventListener('click', () => this.next());

    // Prevent accidental dismissal when clicking the dark backdrop; nudge card gently instead
    this.scrimSvgEl?.addEventListener('click', () => {
      if (!this.cardEl) return;
      this.cardEl.classList.remove('is-nudge');
      void this.cardEl.offsetWidth;
      this.cardEl.classList.add('is-nudge');
    });
  }

  private renderCurrentStep(): void {
    const step = this.activeSteps[this.currentIndex];
    if (!step) return;

    this.callbacks.onBeforeStep(step);
    const config = this.callbacks.getConfig();

    if (this.titleEl) this.titleEl.textContent = step.title;
    if (this.countEl) {
      this.countEl.textContent = `${this.currentIndex + 1} / ${this.activeSteps.length}`;
    }
    if (this.descEl) {
      this.descEl.innerHTML = step.renderDescription(config);
    }
    if (this.previewHostEl) {
      if (step.imageSrc) {
        this.previewHostEl.innerHTML = `
          <div class="guide-preview-box is-image">
            <img class="guide-preview-img" src="${escapeHtml(step.imageSrc)}" alt="${escapeHtml(step.imageAlt ?? step.title)}" />
          </div>
        `;
      } else if (step.renderPreview) {
        this.previewHostEl.innerHTML = step.renderPreview(config);
      } else {
        this.previewHostEl.innerHTML = '';
      }
    }
    if (this.dotsEl) {
      this.dotsEl.innerHTML = this.activeSteps
        .map(
          (_, idx) =>
            `<span class="guide-dot ${idx === this.currentIndex ? 'is-active' : ''}"></span>`,
        )
        .join('');
    }
    if (this.btnPrevEl) {
      this.btnPrevEl.hidden = this.currentIndex === 0;
    }
    if (this.btnNextEl) {
      this.btnNextEl.textContent =
        this.currentIndex === this.activeSteps.length - 1 ? this.finishLabel : '下一步';
    }

    if (this.settleTimer !== null) {
      window.clearTimeout(this.settleTimer);
      this.settleTimer = null;
    }

    requestAnimationFrame(() => {
      this.reposition();
      // Re-measure after sidebar slide transition (300ms) or modal entrance animation (240ms spModalRise)
      // finishes so spotlight cutout aligns to the exact final pixel.
      if (step.requireSidebarLegend) {
        const sb = document.querySelector<HTMLElement>('.sidebar');
        const onEnd = () => {
          if (this.visible) this.reposition();
        };
        sb?.addEventListener('transitionend', onEnd, { once: true });
        this.settleTimer = window.setTimeout(() => {
          this.settleTimer = null;
          sb?.removeEventListener('transitionend', onEnd);
          this.reposition();
        }, 340);
      } else if (step.scrollTargetIntoView || step.targetSelectors?.length) {
        const modalCard = document.querySelector<HTMLElement>('.modal-backdrop.is-open .modal-card');
        const onAnimEnd = () => {
          if (this.visible) this.reposition();
        };
        modalCard?.addEventListener('animationend', onAnimEnd, { once: true });
        this.settleTimer = window.setTimeout(() => {
          this.settleTimer = null;
          modalCard?.removeEventListener('animationend', onAnimEnd);
          this.reposition();
        }, 280);
      }
    });
  }

  private resolveTargetRect(step: FeatureGuideStep): SpotlightTargetRect | null {
    if (step.mapMarkerTarget) {
      const exclude = new Set<string>();
      for (const [sid, mid] of this.pickedMarkerIdsByStep) {
        if (sid !== step.id) exclude.add(mid);
      }
      const picked = this.callbacks.resolveMapMarkerTarget({
        stepId: step.id,
        preferElevationBadge: step.mapMarkerTarget.preferElevationBadge,
        excludeMarkerIds: exclude,
      });
      if (picked?.markerId) {
        this.pickedMarkerIdsByStep.set(step.id, picked.markerId);
      }
      return picked;
    }

    const selectors = step.targetSelectors;
    if (!selectors || selectors.length === 0) return null;

    // Pass 1: collect matched elements and perform any needed scrolling BEFORE measuring any rects,
    // so scrolling a later element never shifts an already-measured sibling out of sync.
    const matchedEls: HTMLElement[] = [];
    for (const sel of selectors) {
      const el = document.querySelector<HTMLElement>(sel);
      if (el) matchedEls.push(el);
    }
    if (matchedEls.length === 0) return null;

    if (step.requireSidebarLegend || step.scrollTargetIntoView) {
      // Scroll primary target first; if multiple targets span a container, keep the primary in view
      matchedEls[0].scrollIntoView({ block: 'nearest', inline: 'nearest' });
    }

    // Pass 2: measure every matched element clipped to any scrollable/clipped ancestor container
    let minL = Infinity;
    let minT = Infinity;
    let maxR = -Infinity;
    let maxB = -Infinity;
    let firstRadius = 7;
    let matchedAny = false;

    for (const el of matchedEls) {
      const raw = el.getBoundingClientRect();
      if (raw.width <= 0 || raw.height <= 0) continue;

      let l = raw.left;
      let t = raw.top;
      let r = raw.right;
      let b = raw.bottom;

      let anc = el.parentElement;
      while (anc && anc !== document.body && anc !== document.documentElement) {
        const st = getComputedStyle(anc);
        const clipX = st.overflowX === 'auto' || st.overflowX === 'scroll' || st.overflowX === 'hidden';
        const clipY = st.overflowY === 'auto' || st.overflowY === 'scroll' || st.overflowY === 'hidden';
        if (clipX || clipY) {
          const ar = anc.getBoundingClientRect();
          if (ar.width > 0 && ar.height > 0) {
            if (clipX) {
              l = Math.max(l, ar.left);
              r = Math.min(r, ar.right);
            }
            if (clipY) {
              t = Math.max(t, ar.top);
              b = Math.min(b, ar.bottom);
            }
          }
        }
        anc = anc.parentElement;
      }

      if (r - l < 4 || b - t < 4) continue;
      if (!matchedAny) {
        const parsed = parseFloat(getComputedStyle(el).borderTopLeftRadius);
        if (Number.isFinite(parsed) && parsed >= 0) {
          firstRadius = parsed;
        }
        matchedAny = true;
      }
      minL = Math.min(minL, l);
      minT = Math.min(minT, t);
      maxR = Math.max(maxR, r);
      maxB = Math.max(maxB, b);
    }

    if (!matchedAny || !Number.isFinite(minL)) return null;

    // Tight 2px padding keeps the spotlight ring strictly around the target without grazing neighbors
    const pad = step.spotlightPadding ?? 2;
    const x = Math.max(1, Math.floor(minL) - pad);
    const y = Math.max(1, Math.floor(minT) - pad);
    const right = Math.min(window.innerWidth - 1, Math.ceil(maxR) + pad);
    const bottom = Math.min(window.innerHeight - 1, Math.ceil(maxB) + pad);
    const width = Math.max(8, right - x);
    const height = Math.max(8, bottom - y);

    return {
      x,
      y,
      width,
      height,
      borderRadius: Math.round(firstRadius + pad),
      shape: 'rect',
    };
  }
}

function buildEvenOddScrimPath(vw: number, vh: number, rect: SpotlightTargetRect | null): string {
  const outer = `M0,0 H${vw} V${vh} H0 Z`;
  if (!rect) return outer;
  const { x, y, width: w, height: h, borderRadius: r, shape } = rect;
  if (shape === 'circle') {
    const cx = x + w / 2;
    const cy = y + h / 2;
    const rad = Math.min(w, h) / 2;
    const hole = `M${cx - rad},${cy} A${rad},${rad} 0 1,0 ${cx + rad},${cy} A${rad},${rad} 0 1,0 ${cx - rad},${cy} Z`;
    return `${outer} ${hole}`;
  }
  const rad = Math.min(r, w / 2, h / 2);
  const hole =
    `M${x + rad},${y} H${x + w - rad} Q${x + w},${y} ${x + w},${y + rad} ` +
    `V${y + h - rad} Q${x + w},${y + h} ${x + w - rad},${y + h} ` +
    `H${x + rad} Q${x},${y + h} ${x},${y + h - rad} ` +
    `V${y + rad} Q${x},${y} ${x + rad},${y} Z`;
  return `${outer} ${hole}`;
}

type ArrowSide = 'top' | 'bottom' | 'left' | 'right' | null;

function computeCardPlacement(
  vw: number,
  vh: number,
  cardW: number,
  cardH: number,
  rect: SpotlightTargetRect | null,
  preferred: GuidePlacement,
): { left: number; top: number; arrowSide: ArrowSide; arrowOffset: number } {
  const margin = 14;
  const gap = 14;

  if (!rect || preferred === 'center') {
    return {
      left: Math.max(margin, (vw - cardW) / 2),
      top: Math.max(margin, (vh - cardH) / 2),
      arrowSide: null,
      arrowOffset: 0,
    };
  }

  const cx = rect.x + rect.width / 2;
  const cy = rect.y + rect.height / 2;

  const spaceRight = vw - (rect.x + rect.width) - margin;
  const spaceLeft = rect.x - margin;
  const spaceBottom = vh - (rect.y + rect.height) - margin;
  const spaceTop = rect.y - margin;

  let order: Array<'bottom' | 'right' | 'left' | 'top'>;
  if (preferred === 'auto') {
    const ranked: Array<{ dir: 'bottom' | 'right' | 'left' | 'top'; room: number; fits: boolean }> = [
      { dir: 'right', room: spaceRight, fits: spaceRight >= cardW + gap },
      { dir: 'left', room: spaceLeft, fits: spaceLeft >= cardW + gap },
      { dir: 'bottom', room: spaceBottom, fits: spaceBottom >= cardH + gap },
      { dir: 'top', room: spaceTop, fits: spaceTop >= cardH + gap },
    ];
    ranked.sort((a, b) => Number(b.fits) - Number(a.fits) || b.room - a.room);
    order = ranked.map((x) => x.dir);
  } else if (preferred === 'right') {
    order = ['right', 'left', 'bottom', 'top'];
  } else if (preferred === 'left') {
    order = ['left', 'right', 'bottom', 'top'];
  } else if (preferred === 'top') {
    order = ['top', 'bottom', 'right', 'left'];
  } else {
    order = ['bottom', 'top', 'right', 'left'];
  }

  let chosen: 'bottom' | 'right' | 'left' | 'top' | null = null;
  for (const dir of order) {
    if (
      (dir === 'bottom' && spaceBottom >= cardH + gap) ||
      (dir === 'top' && spaceTop >= cardH + gap) ||
      (dir === 'right' && spaceRight >= cardW + gap) ||
      (dir === 'left' && spaceLeft >= cardW + gap)
    ) {
      chosen = dir;
      break;
    }
  }

  const placeForDir = (dir: 'bottom' | 'right' | 'left' | 'top') => {
    let left = Math.max(margin, (vw - cardW) / 2);
    let top = Math.max(margin, (vh - cardH) / 2);
    let arrowSide: ArrowSide = null;
    let arrowOffset = 0;

    if (dir === 'bottom') {
      top = clamp(rect.y + rect.height + gap, margin, Math.max(margin, vh - cardH - margin));
      left = clamp(cx - cardW / 2, margin, Math.max(margin, vw - cardW - margin));
      arrowSide = 'top';
      arrowOffset = clamp(cx - left - 6, 18, Math.max(18, cardW - 30));
    } else if (dir === 'top') {
      top = clamp(rect.y - cardH - gap, margin, Math.max(margin, vh - cardH - margin));
      left = clamp(cx - cardW / 2, margin, Math.max(margin, vw - cardW - margin));
      arrowSide = 'bottom';
      arrowOffset = clamp(cx - left - 6, 18, Math.max(18, cardW - 30));
    } else if (dir === 'right') {
      left = clamp(rect.x + rect.width + gap, margin, Math.max(margin, vw - cardW - margin));
      top = clamp(cy - cardH / 2, margin, Math.max(margin, vh - cardH - margin));
      arrowSide = 'left';
      arrowOffset = clamp(cy - top - 6, 18, Math.max(18, cardH - 30));
    } else {
      left = clamp(rect.x - cardW - gap, margin, Math.max(margin, vw - cardW - margin));
      top = clamp(cy - cardH / 2, margin, Math.max(margin, vh - cardH - margin));
      arrowSide = 'right';
      arrowOffset = clamp(cy - top - 6, 18, Math.max(18, cardH - 30));
    }

    const ox = Math.max(0, Math.min(left + cardW, rect.x + rect.width) - Math.max(left, rect.x));
    const oy = Math.max(0, Math.min(top + cardH, rect.y + rect.height) - Math.max(top, rect.y));
    const overlapArea = ox * oy;
    if (overlapArea > 0) {
      arrowSide = null;
    }
    return { left, top, arrowSide, arrowOffset, overlapArea };
  };

  if (chosen) {
    const best = placeForDir(chosen);
    return { left: best.left, top: best.top, arrowSide: best.arrowSide, arrowOffset: best.arrowOffset };
  }

  // Fallback for tight viewports (e.g. 680x460): pick the side with minimum overlap with the spotlight cutout
  let bestFallback = placeForDir(order[0]);
  for (let i = 1; i < order.length; i++) {
    const cand = placeForDir(order[i]);
    if (cand.overlapArea < bestFallback.overlapArea) {
      bestFallback = cand;
    }
  }
  return {
    left: bestFallback.left,
    top: bestFallback.top,
    arrowSide: bestFallback.arrowSide,
    arrowOffset: bestFallback.arrowOffset,
  };
}

function renderMarkerActionsPreview(): string {
  return `
    <div class="guide-preview-box gp-pad">
      <div class="gp-actions-grid">
        <div class="gp-action-tile">
          <div class="gp-medallion-wrap">
            ${renderNativeMedallionHtml('chest_safe', 36, false)}
          </div>
          <div class="gp-tile-title">左键点开</div>
          <div class="gp-tile-sub">看实景图与密码</div>
        </div>
        <div class="gp-action-tile is-accent">
          <div class="gp-medallion-wrap">
            ${renderNativeMedallionHtml('chest_gold', 36, false)}
            <span class="gp-corner-badge is-done">${iconHtml('check', 10)}</span>
          </div>
          <div class="gp-tile-title">右键单击</div>
          <div class="gp-tile-sub">一秒标已收集</div>
        </div>
        <div class="gp-action-tile">
          <div class="gp-box-select-demo">×6</div>
          <div class="gp-tile-title">Shift+左键</div>
          <div class="gp-tile-sub">框选批量标完</div>
        </div>
      </div>
    </div>
  `;
}

function renderElevationPreview(): string {
  const items: Array<{ cls: string; level: 'air' | 'high' | 'indoor' | 'low' | 'unknown'; name: string; sub: string }> = [
    { cls: 'is-air', level: 'air', name: '空中', sub: '气球悬空' },
    { cls: 'is-high', level: 'high', name: '高处', sub: '屋顶露台' },
    { cls: 'is-indoor', level: 'indoor', name: '室内', sub: '进屋寻找' },
    { cls: 'is-low', level: 'low', name: '低处', sub: '桥下水渠' },
    { cls: 'is-unknown', level: 'unknown', name: '存疑?', sub: '可手改' },
  ];
  return `
    <div class="guide-preview-box gp-pad">
      <div class="gp-elev-grid">
        ${items
          .map(
            (it) => `
            <div class="gp-elev-tile ${it.cls}">
              ${elevationBadgeSvg(it.level, 15)}
              <span class="gp-elev-name">${it.name}</span>
              <span class="gp-elev-sub">${it.sub}</span>
            </div>
          `,
          )
          .join('')}
      </div>
    </div>
  `;
}

function renderTrackNearestPreview(): string {
  return `
    <div class="guide-preview-box gp-pad">
      <div class="gp-track-strip">
        <div class="gp-track-node">
          <span class="gp-player-chip">
            <svg width="12" height="12" viewBox="0 0 16 16" aria-hidden="true"><polygon points="8,2 13,13 8,10 3,13" fill="#fbbf24"/></svg>
          </span>
          <span class="gp-track-who">你</span>
        </div>
        <div class="gp-track-line-col">
          <span class="gp-track-hint">虚线直引 · 标完自动接下一个</span>
          <span class="gp-track-dash"></span>
        </div>
        <div class="gp-track-target">
          ${renderNativeMedallionHtml('chest_gold', 34, false)}
          <div class="gp-track-target-text">
            <span class="gp-track-name">黄金宝箱</span>
            <span class="gp-track-sewer">地下先引至入口</span>
          </div>
        </div>
      </div>
    </div>
  `;
}

function renderDeferredPreview(): string {
  return `
    <div class="guide-preview-box gp-pad">
      <div class="gp-defer-row">
        <div class="gp-medallion-wrap">
          ${renderNativeMedallionHtml('chest_gold', 38, false)}
          <span class="gp-corner-badge is-clock">${iconHtml('clock', 10)}</span>
        </div>
        <div class="gp-defer-body">
          <div class="gp-defer-head">地图显示琥珀金时钟角标，可选原因：</div>
          <div class="gp-defer-pills">
            <span class="gp-defer-pill is-active">缺前置</span>
            <span class="gp-defer-pill">等时间</span>
            <span class="gp-defer-pill">找不到</span>
            <span class="gp-defer-pill">打不过</span>
          </div>
        </div>
      </div>
    </div>
  `;
}

function renderFloatingMinimapPreview(): string {
  return `
    <div class="guide-preview-box">
      <div class="gp-game-scene gp-radar-scene">
        <div class="gp-radar-card">
          <svg class="gp-radar-map-svg" viewBox="0 0 140 140" aria-hidden="true">
            <rect width="140" height="140" fill="#151b28"/>
            <g stroke="#29354d" stroke-width="1.2" opacity="0.82">
              <path d="M0 42 H140 M0 92 H140 M46 0 V140 M96 0 V140"/>
              <circle cx="70" cy="70" r="30" fill="none" stroke="#364665"/>
            </g>
            <path d="M36 106 Q54 88 70 70" stroke="#38bdf8" stroke-width="2.4" fill="none" opacity="0.75" stroke-linecap="round"/>
            <line x1="70" y1="70" x2="106" y2="38" stroke="#60a5fa" stroke-width="1.8" stroke-dasharray="4 3"/>
            <circle cx="106" cy="38" r="7.5" fill="#2b2416" stroke="#f5c451" stroke-width="1.5"/>
            <circle cx="38" cy="52" r="6.5" fill="#182235" stroke="#93c5fd" stroke-width="1.4"/>
            <circle cx="104" cy="102" r="6.5" fill="#2b1728" stroke="#f472b6" stroke-width="1.4"/>
            <g transform="translate(70,70) rotate(38)">
              <polygon points="0,-7.5 5.5,5.5 0,2.8 -5.5,5.5" fill="#fbbf24" stroke="#0f172a" stroke-width="1.1"/>
            </g>
          </svg>
          <div class="gp-radar-compass">
            <svg width="24" height="24" viewBox="0 0 36 36" aria-hidden="true">
              <polygon points="18,5 21,18 15,18" fill="#ef4444"/>
              <polygon points="18,31 21,18 15,18" fill="#64748b"/>
              <circle cx="18" cy="18" r="2" fill="#f8fafc"/>
              <text x="18" y="10" text-anchor="middle" fill="#fef2f2" font-size="8" font-weight="800">N</text>
            </svg>
          </div>
          <span class="gp-radar-district">中央广场</span>
        </div>
        <div class="gp-radar-notes">
          <span class="gp-scene-tag">游戏画面内实景效果</span>
          <div class="gp-note-list">
            <div class="gp-note-line"><span class="gp-note-dot is-red"></span><span>右上角红尖指北针实时指北</span></div>
            <div class="gp-note-line"><span class="gp-note-dot is-sky"></span><span>跑图鼠标完全穿透不误触</span></div>
            <div class="gp-note-line"><span class="gp-note-dot is-amber"></span><span>按住 Alt 可拖动缩放和标收集</span></div>
          </div>
        </div>
      </div>
    </div>
  `;
}

function renderProximityHudPreview(cfg: AppConfig): string {
  const mod = escapeHtml(cfg.hudHotkeyModifier || 'Alt');
  return `
    <div class="guide-preview-box">
      <div class="gp-game-scene gp-hud-scene">
        <span class="gp-scene-tag">游戏画面角落自动浮现（默认停靠在小地图正下方）</span>
        <div class="gp-hud-card">
          <div class="gp-hud-head">
            <div class="gp-hud-head-left">
              <span class="gp-hud-title">附近未收集</span>
              <span class="gp-hud-region">钟楼区</span>
            </div>
            <span class="gp-hud-tip">按住 Alt 交互</span>
          </div>
          <div class="gp-hud-pin">
            <div class="gp-hud-pin-left">
              <span class="gp-hud-pin-tag">正在追踪收集</span>
              <span class="gp-hud-pin-name">钟楼顶层黄金宝箱</span>
            </div>
            <span class="gp-hud-pin-dist">右前方 · 24m</span>
          </div>
          <div class="gp-hud-item">
            <div class="gp-hud-item-top">
              <div class="gp-hud-item-left">
                ${renderNativeMedallionHtml('chest_safe', 22, false)}
                <span class="gp-hud-item-name">酒馆密室保险箱</span>
                <span class="gp-hud-elev">室内</span>
              </div>
              <div class="gp-hud-item-right">
                <span class="gp-hud-dir">左前 · 很近</span>
                <kbd class="guide-kbd">${mod}+1</kbd>
              </div>
            </div>
            <div class="gp-hud-pwd">
              <span class="gp-hud-pwd-label">保险箱密码</span>
              <span class="gp-hud-pwd-code">4827</span>
            </div>
          </div>
        </div>
      </div>
    </div>
  `;
}

function renderHotkeysSummaryPreview(cfg: AppConfig): string {
  const hkToggle = escapeHtml(cfg.hotkeyToggle || 'Alt+M');
  const hkSync = escapeHtml(cfg.hotkeySync || 'Alt+S');
  const hkFind = escapeHtml(cfg.hotkeyFindNearest || 'Alt+N');
  const hudMod = escapeHtml(cfg.hudHotkeyModifier || 'Alt');
  return `
    <div class="guide-preview-box gp-pad">
      <div class="gp-keys-grid">
        <div class="gp-key-row">
          <span class="gp-key-label">展开 / 收起地图</span>
          <kbd class="guide-kbd">${hkToggle}</kbd>
        </div>
        <div class="gp-key-row">
          <span class="gp-key-label">对齐游戏大地图</span>
          <kbd class="guide-kbd">${hkSync}</kbd>
        </div>
        <div class="gp-key-row">
          <span class="gp-key-label">寻找最近收集品</span>
          <kbd class="guide-kbd">${hkFind}</kbd>
        </div>
        <div class="gp-key-row">
          <span class="gp-key-label">HUD 快捷标收集</span>
          <kbd class="guide-kbd">${hudMod}+1~5</kbd>
        </div>
      </div>
    </div>
  `;
}

function renderManualCalibrationPreview(): string {
  return `
    <div class="guide-preview-box">
      <div class="gp-game-scene gp-calib-scene">
        <div class="gp-calib-stage">
          <svg class="gp-calib-svg" viewBox="0 0 132 104" aria-hidden="true">
            <rect width="132" height="104" fill="#131926"/>
            <g stroke="#243149" stroke-width="1" opacity="0.7">
              <path d="M0 32 H132 M0 74 H132 M38 0 V104 M94 0 V104"/>
            </g>
            <circle cx="62" cy="52" r="32" fill="#1a2437" stroke="#94a3b8" stroke-width="2.4"/>
            <circle cx="62" cy="52" r="28" fill="none" stroke="#475569" stroke-width="1" stroke-dasharray="3 3"/>
            <polygon points="62,45 66.5,57 62,54.2 57.5,57" fill="#f8fafc"/>
            <rect x="20" y="10" width="84" height="84" rx="6" fill="none" stroke="#38bdf8" stroke-width="1.1" stroke-dasharray="4 3" opacity="0.72"/>
            <circle cx="62" cy="52" r="30.5" fill="none" stroke="#10b981" stroke-width="2.2"/>
            <line x1="54" y1="52" x2="70" y2="52" stroke="#10b981" stroke-width="1.3"/>
            <line x1="62" y1="44" x2="62" y2="60" stroke="#10b981" stroke-width="1.3"/>
            <circle cx="62" cy="52" r="2.8" fill="#10b981"/>
            <circle cx="83.6" cy="73.6" r="5.5" fill="#10b981" stroke="#0f172a" stroke-width="1.8"/>
          </svg>
        </div>
        <div class="gp-calib-notes">
          <span class="gp-scene-tag">手动微调示意</span>
          <div class="gp-note-list">
            <div class="gp-note-line"><span class="gp-note-dot is-emerald"></span><span>按住绿圈拖到小地图正中间</span></div>
            <div class="gp-note-line"><span class="gp-note-dot is-sky"></span><span>拖右下绿点或滚轮调圈大小</span></div>
            <div class="gp-note-line"><span class="gp-note-dot is-amber"></span><span>也可用下方滑块精细微调</span></div>
          </div>
        </div>
      </div>
    </div>
  `;
}

function clamp(v: number, min: number, max: number): number {
  return Math.max(min, Math.min(max, v));
}

function escapeHtml(text: string): string {
  return text
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;');
}
