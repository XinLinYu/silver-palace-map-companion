import { elevationBadgeSvg } from '../elevationIcons';
import { getResolvedLocale, t, type ResolvedLocale } from '../i18n';
import { iconHtml } from '../icons';
import { renderNativeMedallionHtml } from '../markerVisuals';
import type { AppConfig } from '../types';

function pickL<T>(zhCN: T, zhTW: T, enUS: T): T {
  const loc: ResolvedLocale = getResolvedLocale();
  if (loc === 'en-US') return enUS;
  if (loc === 'zh-TW') return zhTW;
  return zhCN;
}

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
  getTitle?: () => string;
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
  /** Ensure the left sidebar is expanded before spotlighting (without forcing legend tab). */
  requireSidebarOpen?: boolean;
  /** Prepare the CollectionPanel in a deterministic non-destructive guide demo state. */
  collectionGuideMode?: 'entry' | 'route-form' | 'phone-start' | 'phone-qr';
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
    getTitle: () =>
      pickL('切地下地图，搜宝箱与密码', '切地下地圖，搜寶箱與密碼', 'Switch Underground Maps & Search'),
    targetSelectors: ['#selMapLayer', '#selDistrictJump', '.search-combo'],
    spotlightPadding: 2,
    preferredPlacement: 'bottom',
    renderDescription: () =>
      pickL(
        `点左侧下拉可以切换<strong>地面 / 地下下水道</strong>，或直接跳到指定城区。<br/>右侧搜索框支持直接搜宝箱名、区域名，输入<strong>「密码」</strong>还能一键找出带密码的保险箱。`,
        `點左側下拉可以切換<strong>地面 / 地下下水道</strong>，或直接跳到指定城區。<br/>右側搜尋框支援直接搜寶箱名、區域名，輸入<strong>「密碼」</strong>還能一鍵找出帶密碼的保險箱。`,
        `Use the left dropdowns to switch between <strong>Surface / Underground Sewers</strong> or jump to any district.<br/>Search by chest name, district, or type <strong>"password"</strong> to find locked safes.`,
      ),
  },
  {
    id: 'v130_marker_actions',
    addedIn: '1.3.0',
    title: '点位右键，一秒标收集',
    getTitle: () =>
      pickL('点位右键，一秒标收集', '點位右鍵，一秒標收集', 'Right-Click to Mark Collected'),
    mapMarkerTarget: { preferElevationBadge: false },
    preferredPlacement: 'auto',
    renderDescription: () =>
      pickL(
        `地图上<strong>左键</strong>点开看实景位置图和保险箱密码，<strong>右键点一下就能直接标为已收集</strong>。<br/>按住 <kbd class="guide-kbd">Shift</kbd> + 左键拖框，还能一次批量标完一整片区域。`,
        `地圖上<strong>左鍵</strong>點開看實景位置圖和保險箱密碼，<strong>右鍵點一下就能直接標為已收集</strong>。<br/>按住 <kbd class="guide-kbd">Shift</kbd> + 左鍵拖框，還能一次批次標完一整片區域。`,
        `<strong>Left-click</strong> a marker to inspect screenshots and safe passwords, or <strong>right-click</strong> to mark it collected instantly.<br/>Hold <kbd class="guide-kbd">Shift</kbd> + drag to box-select and clear an entire area.`,
      ),
    renderPreview: () => renderMarkerActionsPreview(),
  },
  {
    id: 'v130_elevation_badges',
    addedIn: '1.3.0',
    title: '高度角标，少走弯路',
    getTitle: () =>
      pickL('高度角标，少走弯路', '高度角標，少走彎路', 'Elevation Badges & Quick Filter'),
    mapMarkerTarget: { preferElevationBadge: true },
    preferredPlacement: 'auto',
    renderDescription: () =>
      pickL(
        `点位角落的小图标会提示它在<strong>空中、高处屋顶、建筑室内还是低处水渠</strong>，找宝箱不用上下白跑。<br/>地图左上角快捷筛选条也能随时按高度或「仅带密码」一键过滤。`,
        `點位角落的小圖示會提示它在<strong>空中、高處屋頂、建築室內還是低處水渠</strong>，找寶箱不用上下白跑。<br/>地圖左上角快捷篩選條也能隨時按高度或「僅帶密碼」一鍵篩選。`,
        `Corner badges indicate whether an item is <strong>Airborne, High/Roof, Indoors, or Low/Canal</strong>.<br/>Use the top-left Quick Filter bar anytime to filter by elevation or password-locked items.`,
      ),
    renderPreview: () => renderElevationPreview(),
  },
  {
    id: 'v130_track_nearest',
    addedIn: '1.3.0',
    title: '追踪最近收集品',
    getTitle: () => pickL('追踪最近收集品', '追蹤最近收集品', 'Track Nearest Collectible'),
    targetSelectors: ['#btnFindNearest'],
    spotlightPadding: 2,
    preferredPlacement: 'bottom',
    renderDescription: (cfg) => {
      const hk = escapeHtml(cfg.hotkeyFindNearest || 'Alt+N');
      return pickL(
        `不知道下一个去哪拿？点这里或在游戏里按 <kbd class="guide-kbd">${hk}</kbd>，自动锁定离你最近的未收集品并画虚线指路。<br/>目标在地下下水道时，会先带你去最近的下水道入口；标完还会自动接下一个。`,
        `不知道下一個去哪拿？點這裡或在遊戲裡按 <kbd class="guide-kbd">${hk}</kbd>，自動鎖定離你最近的未收集品並畫虛線指路。<br/>目標在地下下水道時，會先帶你去最近的下水道入口；標完還會自動接下一個。`,
        `Click here or press <kbd class="guide-kbd">${hk}</kbd> in-game to lock onto the nearest uncollected item with a dashed guide line.<br/>Underground targets guide you to the closest sewer entrance first and auto-advance when done.`,
      );
    },
    renderPreview: () => renderTrackNearestPreview(),
  },
  {
    id: 'v130_defer_later',
    addedIn: '1.3.0',
    title: '拿不到？先标「稍后再拿」',
    getTitle: () =>
      pickL('拿不到？先标「稍后再拿」', '拿不到？先標「稍後再拿」', 'Tag Unreachable Items for Later'),
    targetSelectors: ['.preset-btn.is-deferred-preset'],
    spotlightPadding: 2,
    preferredPlacement: 'right',
    requireSidebarLegend: true,
    renderDescription: () =>
      pickL(
        `遇到缺前置、等时间或暂时打不过的点位，在详情卡点时钟图标（或地图上 <kbd class="guide-kbd">Alt+右键</kbd>）就能标为<strong>稍后再拿</strong>。<br/>它不会算进完成度，点这里随时把暂存的点位集中清完。`,
        `遇到缺前置、等時間或暫時打不過的點位，在詳情卡點時鐘圖示（或地圖上 <kbd class="guide-kbd">Alt+右鍵</kbd>）就能標為<strong>稍後再拿</strong>。<br/>它不會算進完成度，點這裡隨時把暫存的點位集中清完。`,
        `For quest-locked, timed, or tough spots, click the clock icon (or <kbd class="guide-kbd">Alt+Right-Click</kbd>) to tag as <strong>Collect Later</strong>.<br/>Click this preset anytime to clear your deferred backlog.`,
      ),
    renderPreview: () => renderDeferredPreview(),
  },
  {
    id: 'v130_floating_minimap',
    addedIn: '1.3.0',
    title: '收起即变悬浮小地图',
    getTitle: () => pickL('收起即变悬浮小地图', '收起即變懸浮小地圖', 'Collapse into Floating Minimap'),
    targetSelectors: ['#btnPill'],
    spotlightPadding: 2,
    preferredPlacement: 'bottom',
    renderDescription: (cfg) => {
      const hk = escapeHtml(cfg.hotkeyToggle || 'Alt+M');
      return pickL(
        `点这里或按 <kbd class="guide-kbd">${hk}</kbd> 收起大窗，就会变成常驻游戏上方的<strong>悬浮小地图</strong>，实时显示周围未收集点和指北针。<br/>平时跑图完全不挡鼠标；按住 <kbd class="guide-kbd">Alt</kbd> 呼出指针后，就能拖动、缩放或直接点图标标收集。`,
        `點這裡或按 <kbd class="guide-kbd">${hk}</kbd> 收起大窗，就會變成常駐遊戲上方的<strong>懸浮小地圖</strong>，即時顯示周圍未收集點和指北針。<br/>平時跑圖完全不擋滑鼠；按住 <kbd class="guide-kbd">Alt</kbd> 呼出指標後，就能拖動、縮放或直接點圖示標收集。`,
        `Click here or press <kbd class="guide-kbd">${hk}</kbd> to collapse into a click-through <strong>Floating Minimap</strong> with nearby items and a live compass.<br/>Hold <kbd class="guide-kbd">Alt</kbd> to drag, resize, or mark items right from the overlay.`,
      );
    },
    renderPreview: () => renderFloatingMinimapPreview(),
  },
  {
    id: 'v130_proximity_hud',
    addedIn: '1.3.0',
    title: '靠近提醒 HUD（游戏内自动出现）',
    getTitle: () =>
      pickL(
        '靠近提醒 HUD（游戏内自动出现）',
        '靠近提醒 HUD（遊戲內自動出現）',
        'Proximity HUD & Quick Peek',
      ),
    preferredPlacement: 'center',
    renderDescription: (cfg) => {
      const mod = escapeHtml(cfg.hudHotkeyModifier || 'Alt');
      const peek = escapeHtml(cfg.hotkeyQuickPeek || 'Alt+Q');
      return pickL(
        `在游戏里走近未收集品时，屏幕角落会自动弹出<strong>靠近提醒 HUD</strong>，提示方向、距离与密码。<br/>直接按 <kbd class="guide-kbd">${mod}+1~5</kbd> 标收集（<kbd class="guide-kbd">${mod}+X</kbd> 撤销），按住 <kbd class="guide-kbd">${peek}</kbd> 还可不切窗瞬时快览攻略大图。`,
        `在遊戲裡走近未收集品時，螢幕角落會自動彈出<strong>靠近提醒 HUD</strong>，提示方向、距離與密碼。<br/>直接按 <kbd class="guide-kbd">${mod}+1~5</kbd> 標收集（<kbd class="guide-kbd">${mod}+X</kbd> 復原），按住 <kbd class="guide-kbd">${peek}</kbd> 還可不切窗瞬時快覽攻略大圖。`,
        `When approaching uncollected items, the <strong>Proximity HUD</strong> shows direction, distance, and safe codes.<br/>Press <kbd class="guide-kbd">${mod}+1~5</kbd> to collect (<kbd class="guide-kbd">${mod}+X</kbd> undo), or hold <kbd class="guide-kbd">${peek}</kbd> to Quick Peek the guide photo without leaving the game.`,
      );
    },
    renderPreview: (cfg) => renderProximityHudPreview(cfg),
  },
  {
    id: 'v130_hotkeys_settings',
    addedIn: '1.3.0',
    title: '常用快捷键与个性化设置',
    getTitle: () =>
      pickL('常用快捷键与个性化设置', '常用快速鍵與個人化設定', 'Hotkeys, Language & Settings'),
    targetSelectors: ['#btnSettings'],
    spotlightPadding: 2,
    preferredPlacement: 'bottom',
    renderDescription: () =>
      pickL(
        `记住下面几个常用按键，玩游戏时几乎不用切窗口。<br/>所有快捷键、语言切换、悬浮小地图、HUD 距离和配色都能在设置里随时调；想重看引导点旁边的 <kbd class="guide-kbd">?</kbd> 即可。`,
        `記住下面幾個常用按鍵，玩遊戲時幾乎不用切視窗。<br/>所有快速鍵、語言切換、懸浮小地圖、HUD 距離和配色都能在設定裡隨時調；想重看引導點旁邊的 <kbd class="guide-kbd">?</kbd> 即可。`,
        `Keep these hotkeys handy to play without alt-tabbing.<br/>Customize hotkeys, interface language, minimap, HUD range, and theme in Settings anytime; click <kbd class="guide-kbd">?</kbd> to replay this guide.`,
      ),
    renderPreview: (cfg) => renderHotkeysSummaryPreview(cfg),
  },
  {
    id: 'v140_route_entry',
    addedIn: '1.4.0',
    title: '路线规划：一键排好清图顺序',
    getTitle: () =>
      pickL('路线规划：一键排好清图顺序', '路線規劃：一鍵排好清圖順序', 'Route Planning: Optimal Sweep Order'),
    targetSelectors: ['#btnOpenRoutePanel'],
    spotlightPadding: 3,
    preferredPlacement: 'right',
    requireSidebarOpen: true,
    collectionGuideMode: 'entry',
    renderDescription: () =>
      pickL(
        `点击左侧这里的<strong>路线规划</strong>，即可根据你的实时位置自动规划收集路径，接下来一步步看怎么设置。`,
        `點擊左側這裡的<strong>路線規劃</strong>，即可依你的即時位置自動規劃收集路徑，接下來一步步看怎麼設定。`,
        `Click <strong>Plan route</strong> here to automatically optimize your collection order from your live position. Let's walk through the setup.`,
      ),
  },
  {
    id: 'v140_route_mode',
    addedIn: '1.4.0',
    title: '第一步：选择路线规划模式',
    getTitle: () =>
      pickL('第一步：选择路线规划模式', '第一步：選擇路線規劃模式', 'Step 1: Choose Route Mode'),
    targetSelectors: ['#spRouteModeSelect'],
    spotlightPadding: 3,
    preferredPlacement: 'right',
    requireSidebarOpen: true,
    scrollTargetIntoView: true,
    collectionGuideMode: 'route-form',
    renderDescription: () =>
      pickL(
        `先在这里选择规划策略：支持<strong>最短清图</strong>、<strong>最高价值</strong>与<strong>收益优先</strong>；选择后两种模式时，还可以自定义目标点数上限。`,
        `先在這裡選擇規劃策略：支援<strong>最短清圖</strong>、<strong>最高價值</strong>與<strong>收益優先</strong>；選擇後兩種模式時，還可以自訂目標點數上限。`,
        `Pick your strategy here: <strong>Short sweep</strong>, <strong>Highest value</strong>, or <strong>Crystals per metre</strong>. Value and efficiency modes also let you cap the number of stops.`,
      ),
  },
  {
    id: 'v140_route_options',
    addedIn: '1.4.0',
    title: '第二步：设置范围、层级与筛选',
    getTitle: () =>
      pickL('第二步：设置范围、层级与筛选', '第二步：設定範圍、層級與篩選', 'Step 2: Set Scope, Layer & Filter'),
    targetSelectors: ['#spRouteOptionsGroup'],
    spotlightPadding: 4,
    preferredPlacement: 'right',
    requireSidebarOpen: true,
    scrollTargetIntoView: true,
    collectionGuideMode: 'route-form',
    renderDescription: () =>
      pickL(
        `下面这三个选项依次用来决定：要跑的<strong>城区范围</strong>（当前城区 / 自选城区 / 全地图）、<strong>地表或地下层级</strong>，以及<strong>跟随筛选 / 忽略筛选 / 只跑稍后再拿</strong>。`,
        `下面這三個選項依序用來決定：要跑的<strong>城區範圍</strong>（目前城區 / 自選城區 / 全地圖）、<strong>地表或地下層級</strong>，以及<strong>跟隨篩選 / 忽略篩選 / 只跑稍後再拿</strong>。`,
        `Configure these three controls in order: <strong>District scope</strong> (Here / Choose / City), <strong>Map layer</strong> (All / Surface / Underground), and <strong>Marker filter</strong> (Follow filters / Ignore / Deferred only).`,
      ),
  },
  {
    id: 'v140_route_preview',
    addedIn: '1.4.0',
    title: '第三步：点击「预览路线」',
    getTitle: () =>
      pickL('第三步：点击「预览路线」', '第三步：點擊「預覽路線」', 'Step 3: Preview & Start Route'),
    targetSelectors: ['#btnRoutePreview'],
    spotlightPadding: 3,
    preferredPlacement: 'right',
    requireSidebarOpen: true,
    scrollTargetIntoView: true,
    collectionGuideMode: 'route-form',
    renderDescription: () =>
      pickL(
        `选好条件后点击<strong>预览路线</strong>，就能在地图上看到路线连线、点数、里程与晶体预估；点击开始后，大地图、HUD、悬浮小地图和手机端会同步追踪第一站，收完自动推进。`,
        `選好條件後點擊<strong>預覽路線</strong>，就能在地圖上看到路線連線、點數、里程與晶體預估；點擊開始後，大地圖、HUD、懸浮小地圖和手機端會同步追蹤第一站，收完自動推進。`,
        `Click <strong>Preview</strong> to inspect the path, stops, distance, and crystal total. Once started, the main map, HUD, floating minimap, and phone stay synced and auto-advance as you collect.`,
      ),
  },
  {
    id: 'v140_phone_entry',
    addedIn: '1.4.0',
    title: '手机地图：局域网扫码同步',
    getTitle: () =>
      pickL('手机地图：局域网扫码同步', '手機地圖：區域網路掃碼同步', 'Phone Map: Sync to Your Phone'),
    targetSelectors: ['#btnOpenPhonePanel'],
    spotlightPadding: 3,
    preferredPlacement: 'right',
    requireSidebarOpen: true,
    collectionGuideMode: 'entry',
    renderDescription: () =>
      pickL(
        `想在手机上同步看白银城大地图？点击左侧的<strong>手机地图</strong>，无需安装任何 App，局域网扫码就能直接用。`,
        `想在手機上同步看白銀城大地圖？點擊左側的<strong>手機地圖</strong>，無需安裝任何 App，區域網路掃碼就能直接用。`,
        `Want the interactive map on your phone? Click <strong>Phone map</strong> here — no app install needed, just scan over your local Wi-Fi.`,
      ),
  },
  {
    id: 'v140_phone_start',
    addedIn: '1.4.0',
    title: '第一步：点击「开启共享」',
    getTitle: () =>
      pickL('第一步：点击「开启共享」', '第一步：點擊「開啟共享」', 'Step 1: Start Sharing'),
    targetSelectors: ['#btnPhoneShare'],
    spotlightPadding: 3,
    preferredPlacement: 'right',
    requireSidebarOpen: true,
    scrollTargetIntoView: true,
    collectionGuideMode: 'phone-start',
    renderDescription: () =>
      pickL(
        `确保电脑和手机连在同一 Wi-Fi 或热点下，选好上方局域网地址后点击<strong>开启共享</strong>，软件会立即生成专属配对二维码。`,
        `確保電腦和手機連在同一 Wi-Fi 或熱點下，選好上方區域網路位址後點擊<strong>開啟共享</strong>，軟體會立即產生專屬配對行動條碼。`,
        `Make sure your PC and phone share the same Wi-Fi or hotspot, pick your LAN address above, and click <strong>Start sharing</strong> to generate a one-time pairing QR code.`,
      ),
  },
  {
    id: 'v140_phone_qr',
    addedIn: '1.4.0',
    title: '第二步：用手机扫描二维码',
    getTitle: () =>
      pickL('第二步：用手机扫描二维码', '第二步：用手機掃描行動條碼', 'Step 2: Scan the QR Code'),
    targetSelectors: ['#spPhoneQrImg'],
    spotlightPadding: 4,
    preferredPlacement: 'right',
    requireSidebarOpen: true,
    scrollTargetIntoView: true,
    collectionGuideMode: 'phone-qr',
    renderDescription: () =>
      pickL(
        `用手机相机或浏览器扫描这个<strong>二维码</strong>即可连接。在手机上同样可以追踪、稍后再拿、标收集、写备忘和规划路线，所有操作与电脑实时同步。`,
        `用手機相機或瀏覽器掃描這個<strong>行動條碼</strong>即可連線。在手機上同樣可以追蹤、稍後再拿、標收集、寫備忘和規劃路線，所有操作與電腦即時同步。`,
        `Scan this <strong>QR code</strong> with your phone camera or browser to pair. You can track, defer, mark collected, write notes, and plan routes right from your phone with real-time sync.`,
      ),
  },
];

export const CALIBRATION_GUIDE_STEPS: readonly FeatureGuideStep[] = [
  {
    id: 'v130_calib_auto',
    addedIn: '1.3.0',
    title: '先点「一键自动侦测」试试',
    getTitle: () =>
      pickL('先点「一键自动侦测」试试', '先點「一鍵自動偵測」試試', 'Try "Auto-Detect" First'),
    targetSelectors: ['#btnDiagAutoDetect'],
    spotlightPadding: 3,
    preferredPlacement: 'bottom',
    scrollTargetIntoView: true,
    renderDescription: () =>
      pickL(
        `进游戏大世界后，先点这里就行，助手会自动帮你找到左上角的小地图并框出来。<br/>如果助手窗口正好挡住了游戏，点它之后会自动闪隐一下帮你抓图。`,
        `進遊戲大世界後，先點這裡就行，助手會自動幫你找到左上角的小地圖並框出來。<br/>如果助手視窗正好擋住了遊戲，點它之後會自動閃隱一下幫你抓圖。`,
        `Once in the open world, click here to automatically locate the top-left minimap ring.<br/>If this window covers the game, it will briefly hide to capture a clean frame.`,
      ),
  },
  {
    id: 'v130_calib_manual',
    addedIn: '1.3.0',
    title: '定位还是不准就手动拖圆圈',
    getTitle: () =>
      pickL('定位还是不准就手动拖圆圈', '定位還是不準就手動拖圓圈', 'Fine-Tune by Dragging the Circle'),
    targetSelectors: ['#diagCanvasWrap', '.diag-empty-stage', '.diag-slider-grid'],
    spotlightPadding: 4,
    preferredPlacement: 'right',
    scrollTargetIntoView: true,
    renderDescription: () =>
      pickL(
        `如果自动校准后人物位置还是对不上，直接在预览图里<strong>按住绿圈拖到小地图正中间</strong>，再用鼠标滚轮或拖右下角圆点把圈调成和小地图一样大。<br/>下面三个滑块也能用来一点点微调。`,
        `如果自動校準後人物位置還是對不上，直接在預覽圖裡<strong>按住綠圈拖到小地圖正中間</strong>，再用滑鼠滾輪或拖右下角圓點把圈調成和小地圖一樣大。<br/>下面三個滑桿也能用來一點點微調。`,
        `If tracking is still slightly off, <strong>drag the green circle onto the minimap center</strong> and scroll or drag the handle dot to match its radius.<br/>You can also fine-tune with the three sliders below.`,
      ),
    renderPreview: () => renderManualCalibrationPreview(),
  },
  {
    id: 'v130_calib_save',
    addedIn: '1.3.0',
    title: '对齐以后记得点这里保存',
    getTitle: () =>
      pickL('对齐以后记得点这里保存', '對齊以後記得點這裡儲存', 'Save Once Aligned'),
    targetSelectors: ['#btnDiagSave'],
    spotlightPadding: 3,
    preferredPlacement: 'top',
    scrollTargetIntoView: true,
    renderDescription: () =>
      pickL(
        `看绿圈和小地图边缘贴合好、右侧也显示识别成功以后，点一下<strong>保存校准</strong>就会立刻生效。<br/>保存过一次之后，以后每次打开软件就不会再弹出这个提醒了。`,
        `看綠圈和小地圖邊緣貼合好、右側也顯示辨識成功以後，點一下<strong>儲存校準</strong>就會立刻生效。<br/>儲存過一次之後，以後每次打開軟體就不會再彈出這個提醒了。`,
        `When the green circle aligns with the minimap bezel and tests OK on the right, click <strong>Save</strong> to apply immediately.<br/>Once saved, this prompt won't appear on future launches.`,
      ),
  },
];

export const CALIBRATION_ENTRY_GUIDE_STEPS: readonly FeatureGuideStep[] = [
  {
    id: 'v130_calib_entry_settings',
    addedIn: '1.3.0',
    title: '想校准时，点右上角「设置」',
    getTitle: () =>
      pickL('想校准时，点右上角「设置」', '想校準時，點右上角「設定」', 'Open Settings Anytime'),
    targetSelectors: ['#btnSettings'],
    spotlightPadding: 3,
    preferredPlacement: 'bottom',
    renderDescription: () =>
      pickL(
        `现在还没进游戏也没关系，等进大世界以后随时都能再校。<br/>记一下入口：平时想重新校准，先点右上角这个<strong>设置图标</strong>。`,
        `現在還沒進遊戲也沒關係，等進大世界以後隨時都能再校。<br/>記一下入口：平時想重新校準，先點右上角這個<strong>設定圖示</strong>。`,
        `Not in-game yet? No problem — you can calibrate anytime after entering the open world.<br/>Start by clicking the <strong>Settings</strong> button at the top right.`,
      ),
  },
  {
    id: 'v130_calib_entry_tab',
    addedIn: '1.3.0',
    title: '在左侧找到「定位与校准」',
    getTitle: () =>
      pickL('在左侧找到「定位与校准」', '在左側找到「定位與校準」', 'Select "Tracking" Tab'),
    targetSelectors: ['[data-settings-tab="tracking"]'],
    spotlightPadding: 3,
    preferredPlacement: 'right',
    scrollTargetIntoView: true,
    renderDescription: () =>
      pickL(
        `打开设置以后，点左边这一栏的<strong>定位与校准</strong>，跟人物定位、截屏方式和小地图校准有关的都在这里面。`,
        `打開設定以後，點左邊這一欄的<strong>定位與校準</strong>，跟人物定位、擷取方式和小地圖校準有關的都在這裡面。`,
        `In Settings, select <strong>Tracking</strong> on the left rail for capture backend and minimap calibration tools.`,
      ),
  },
  {
    id: 'v130_calib_entry_open',
    addedIn: '1.3.0',
    title: '点这里就能重新打开校准窗口',
    getTitle: () =>
      pickL('点这里就能重新打开校准窗口', '點這裡就能重新打開校準視窗', 'Reopen Calibration Here'),
    targetSelectors: ['#btnOpenDiagnosticModal'],
    spotlightPadding: 3,
    preferredPlacement: 'left',
    scrollTargetIntoView: true,
    renderDescription: () =>
      pickL(
        `进到游戏大世界之后，点一下这个<strong>打开校准界面</strong>，就能回到刚才的小地图校准窗口，点自动侦测或者手动拖圆圈保存就行。`,
        `進到遊戲大世界之後，點一下這個<strong>打開校準介面</strong>，就能回到剛才的小地圖校準視窗，點自動偵測或者手動拖圓圈儲存就行。`,
        `Once inside the open world, click <strong>Open Calibration</strong> here to return to the live preview and save your minimap circle.`,
      ),
  },
];

export function getUnseenGuideSteps(seenIds: readonly string[]): FeatureGuideStep[] {
  const seen = new Set(seenIds);
  return FEATURE_GUIDE_STEPS.filter((step) => !seen.has(step.id));
}

export function getGuideStepsAddedInVersion(
  version: string,
  seenIds: readonly string[] = [],
): FeatureGuideStep[] {
  const cleanVer = version.trim().replace(/^[vV]/, '');
  const seen = new Set(seenIds);
  return FEATURE_GUIDE_STEPS.filter((step) => step.addedIn === cleanVer && !seen.has(step.id));
}

export function getGuideStepIdsBeforeVersion(version: string): string[] {
  const cleanVer = version.trim().replace(/^[vV]/, '');
  return FEATURE_GUIDE_STEPS.filter((step) => step.addedIn !== cleanVer).map((s) => s.id);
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

  public start(steps: readonly FeatureGuideStep[], instant = false, finishLabel?: string): boolean {
    if (steps.length === 0) return false;
    if (this.closeTimer !== null) {
      window.clearTimeout(this.closeTimer);
      this.closeTimer = null;
    }
    this.activeSteps = [...steps];
    this.currentIndex = 0;
    this.finishLabel = finishLabel ?? t('guide.done');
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
            <button type="button" class="guide-skip-link" id="btnGuideSkip">${escapeHtml(t('guide.skip'))}</button>
            <div class="guide-footer-actions">
              <button type="button" class="guide-prev-btn" id="btnGuidePrev">${escapeHtml(t('guide.prev'))}</button>
              <button type="button" class="guide-next-btn" id="btnGuideNext">${escapeHtml(t('guide.next'))}</button>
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

    const resolvedTitle = step.getTitle ? step.getTitle() : step.title;
    if (this.titleEl) this.titleEl.textContent = resolvedTitle;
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
            <img class="guide-preview-img" src="${escapeHtml(step.imageSrc)}" alt="${escapeHtml(step.imageAlt ?? resolvedTitle)}" />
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
    if (this.btnSkipEl) {
      this.btnSkipEl.textContent = t('guide.skip');
    }
    if (this.btnPrevEl) {
      this.btnPrevEl.textContent = t('guide.prev');
      this.btnPrevEl.hidden = this.currentIndex === 0;
    }
    if (this.btnNextEl) {
      this.btnNextEl.textContent =
        this.currentIndex === this.activeSteps.length - 1 ? this.finishLabel : t('guide.next');
    }

    if (this.settleTimer !== null) {
      window.clearTimeout(this.settleTimer);
      this.settleTimer = null;
    }

    requestAnimationFrame(() => {
      if (!this.visible) return;
      this.reposition();
      // Re-measure after sidebar slide transition (300ms transform) or modal entrance animation (240ms)
      // finishes so spotlight cutout aligns to the exact final pixel without transition lag.
      if (step.requireSidebarLegend || step.requireSidebarOpen) {
        const sb = document.querySelector<HTMLElement>('.sidebar');
        const readSidebarTx = (): number => {
          if (!sb) return 0;
          const tr = getComputedStyle(sb).transform;
          if (!tr || tr === 'none') return 0;
          try {
            return Math.abs(new DOMMatrixReadOnly(tr).m41);
          } catch {
            return 0;
          }
        };
        const isSliding = readSidebarTx() > 0.5;
        if (isSliding && this.ringEl) {
          const ring = this.ringEl;
          ring.style.transition = 'none';
          const deadline = performance.now() + 420;
          const trackSlide = () => {
            if (!this.visible) return;
            this.reposition();
            if (readSidebarTx() > 0.5 && performance.now() < deadline) {
              requestAnimationFrame(trackSlide);
            } else {
              this.reposition();
              requestAnimationFrame(() => {
                if (this.ringEl === ring) ring.style.transition = '';
              });
            }
          };
          requestAnimationFrame(trackSlide);
        }
        const onEnd = (ev: TransitionEvent) => {
          if (ev.target !== sb || ev.propertyName !== 'transform') return;
          sb?.removeEventListener('transitionend', onEnd);
          if (this.visible) this.reposition();
        };
        sb?.addEventListener('transitionend', onEnd);
        this.settleTimer = window.setTimeout(() => {
          this.settleTimer = null;
          sb?.removeEventListener('transitionend', onEnd);
          this.reposition();
        }, 380);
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

    if (step.requireSidebarLegend || step.requireSidebarOpen || step.scrollTargetIntoView) {
      // Center target vertically inside scrollable panels so sticky headers never cover the top edge
      matchedEls[0].scrollIntoView({
        block: step.scrollTargetIntoView ? 'center' : 'nearest',
        inline: 'nearest',
      });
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
              let topBound = ar.top;
              if (anc.classList.contains('sp-panel')) {
                const stickyHdr = anc.querySelector<HTMLElement>(':scope > header');
                if (stickyHdr) {
                  topBound = Math.max(topBound, stickyHdr.getBoundingClientRect().bottom);
                }
              }
              t = Math.max(t, topBound);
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
  const t1 = pickL('左键点开', '左鍵點開', 'Left-Click');
  const s1 = pickL('看实景图与密码', '看實景圖與密碼', 'Photo & Password');
  const t2 = pickL('右键单击', '右鍵單擊', 'Right-Click');
  const s2 = pickL('一秒标已收集', '一秒標已收集', 'Mark Collected');
  const t3 = pickL('Shift+左键', 'Shift+左鍵', 'Shift+Drag');
  const s3 = pickL('框选批量标完', '框選批次標完', 'Batch Clear');
  return `
    <div class="guide-preview-box gp-pad">
      <div class="gp-actions-grid">
        <div class="gp-action-tile">
          <div class="gp-medallion-wrap">
            ${renderNativeMedallionHtml('chest_safe', 36, false)}
          </div>
          <div class="gp-tile-title">${escapeHtml(t1)}</div>
          <div class="gp-tile-sub">${escapeHtml(s1)}</div>
        </div>
        <div class="gp-action-tile is-accent">
          <div class="gp-medallion-wrap">
            ${renderNativeMedallionHtml('chest_gold', 36, false)}
            <span class="gp-corner-badge is-done">${iconHtml('check', 10)}</span>
          </div>
          <div class="gp-tile-title">${escapeHtml(t2)}</div>
          <div class="gp-tile-sub">${escapeHtml(s2)}</div>
        </div>
        <div class="gp-action-tile">
          <div class="gp-box-select-demo">×6</div>
          <div class="gp-tile-title">${escapeHtml(t3)}</div>
          <div class="gp-tile-sub">${escapeHtml(s3)}</div>
        </div>
      </div>
    </div>
  `;
}

function renderElevationPreview(): string {
  const items: Array<{ cls: string; level: 'air' | 'high' | 'indoor' | 'low' | 'unknown'; name: string; sub: string }> = [
    { cls: 'is-air', level: 'air', name: pickL('空中', '空中', 'Air'), sub: pickL('气球悬空', '氣球懸空', 'Balloon') },
    { cls: 'is-high', level: 'high', name: pickL('高处', '高處', 'High'), sub: pickL('屋顶露台', '屋頂露台', 'Rooftop') },
    { cls: 'is-indoor', level: 'indoor', name: pickL('室内', '室內', 'Indoor'), sub: pickL('进屋寻找', '進屋尋找', 'Inside') },
    { cls: 'is-low', level: 'low', name: pickL('低处', '低處', 'Low'), sub: pickL('桥下水渠', '橋下水渠', 'Canal') },
    { cls: 'is-unknown', level: 'unknown', name: pickL('存疑?', '存疑?', 'Check?'), sub: pickL('可手改', '可手改', 'Editable') },
  ];
  return `
    <div class="guide-preview-box gp-pad">
      <div class="gp-elev-grid">
        ${items
          .map(
            (it) => `
            <div class="gp-elev-tile ${it.cls}">
              ${elevationBadgeSvg(it.level, 15)}
              <span class="gp-elev-name">${escapeHtml(it.name)}</span>
              <span class="gp-elev-sub">${escapeHtml(it.sub)}</span>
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
          <span class="gp-track-who">${escapeHtml(pickL('你', '你', 'You'))}</span>
        </div>
        <div class="gp-track-line-col">
          <span class="gp-track-hint">${escapeHtml(pickL('虚线直引 · 标完自动接下一个', '虛線直引 · 標完自動接下一個', 'Dashed guide · Auto-advances'))}</span>
          <span class="gp-track-dash"></span>
        </div>
        <div class="gp-track-target">
          ${renderNativeMedallionHtml('chest_gold', 34, false)}
          <div class="gp-track-target-text">
            <span class="gp-track-name">${escapeHtml(pickL('黄金宝箱', '黃金寶箱', 'Gold Chest'))}</span>
            <span class="gp-track-sewer">${escapeHtml(pickL('地下先引至入口', '地下先引至入口', 'Sewer entry first'))}</span>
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
          <div class="gp-defer-head">${escapeHtml(pickL('地图显示琥珀金时钟角标，可选原因：', '地圖顯示琥珀金時鐘角標，可選原因：', 'Shows amber clock badge with optional tags:'))}</div>
          <div class="gp-defer-pills">
            <span class="gp-defer-pill is-active">${escapeHtml(pickL('缺前置', '缺前置', 'Quest Req'))}</span>
            <span class="gp-defer-pill">${escapeHtml(pickL('等时间', '等時間', 'Time Gate'))}</span>
            <span class="gp-defer-pill">${escapeHtml(pickL('找不到', '找不到', 'Can\'t Find'))}</span>
            <span class="gp-defer-pill">${escapeHtml(pickL('打不过', '打不過', 'Too Tough'))}</span>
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
          <span class="gp-radar-district">${escapeHtml(pickL('中心环塔', '中心環塔', 'Central Toroid'))}</span>
        </div>
        <div class="gp-radar-notes">
          <span class="gp-scene-tag">${escapeHtml(pickL('游戏画面内实景效果', '遊戲畫面內實景效果', 'In-Game Overlay Preview'))}</span>
          <div class="gp-note-list">
            <div class="gp-note-line"><span class="gp-note-dot is-red"></span><span>${escapeHtml(pickL('右上角红尖指北针实时指北', '右上角紅尖指北針即時指北', 'Live True-North compass needle'))}</span></div>
            <div class="gp-note-line"><span class="gp-note-dot is-sky"></span><span>${escapeHtml(pickL('跑图鼠标完全穿透不误触', '跑圖滑鼠完全穿透不誤觸', 'Click-through while exploring'))}</span></div>
            <div class="gp-note-line"><span class="gp-note-dot is-amber"></span><span>${escapeHtml(pickL('按住 Alt 可拖动缩放和标收集', '按住 Alt 可拖動縮放和標收集', 'Hold Alt to move, resize, or mark'))}</span></div>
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
        <span class="gp-scene-tag">${escapeHtml(pickL('游戏画面角落自动浮现（默认停靠在小地图正下方）', '遊戲畫面角落自動浮現（預設停靠在小地圖正下方）', 'Auto-appears below the Floating Minimap'))}</span>
        <div class="gp-hud-card">
          <div class="gp-hud-head">
            <div class="gp-hud-head-left">
              <span class="gp-hud-title">${escapeHtml(t('hud.title'))}</span>
              <span class="gp-hud-region">${escapeHtml(pickL('中心环塔', '中心環塔', 'Central Toroid'))}</span>
            </div>
            <span class="gp-hud-tip">${escapeHtml(pickL('按住 Alt 交互', '按住 Alt 互動', 'Hold Alt'))}</span>
          </div>
          <div class="gp-hud-pin">
            <div class="gp-hud-pin-left">
              <span class="gp-hud-pin-tag">${escapeHtml(t('hud.stageDirect'))}</span>
              <span class="gp-hud-pin-name">${escapeHtml(pickL('屋顶黄金宝箱', '屋頂黃金寶箱', 'Rooftop Gold Chest'))}</span>
            </div>
            <span class="gp-hud-pin-dist">${escapeHtml(pickL('右前方 · 24m', '右前方 · 24m', 'Front-Right · 24m'))}</span>
          </div>
          <div class="gp-hud-item">
            <div class="gp-hud-item-top">
              <div class="gp-hud-item-left">
                ${renderNativeMedallionHtml('chest_safe', 22, false)}
                <span class="gp-hud-item-name">${escapeHtml(pickL('密室保险箱', '密室保險箱', 'Hidden Safe'))}</span>
                <span class="gp-hud-elev">${escapeHtml(pickL('室内', '室內', 'Indoor'))}</span>
              </div>
              <div class="gp-hud-item-right">
                <span class="gp-hud-dir">${escapeHtml(pickL('左前 · 很近', '左前 · 很近', 'Front-L · Close'))}</span>
                <kbd class="guide-kbd">${mod}+1</kbd>
              </div>
            </div>
            <div class="gp-hud-pwd">
              <span class="gp-hud-pwd-label">${escapeHtml(t('hud.pwdLabel'))}</span>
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
  const hkPeek = escapeHtml(cfg.hotkeyQuickPeek || 'Alt+Q');
  const hudMod = escapeHtml(cfg.hudHotkeyModifier || 'Alt');
  return `
    <div class="guide-preview-box gp-pad">
      <div class="gp-keys-grid">
        <div class="gp-key-row">
          <span class="gp-key-label">${escapeHtml(pickL('展开 / 收起地图', '展開 / 收起地圖', 'Toggle Map'))}</span>
          <kbd class="guide-kbd">${hkToggle}</kbd>
        </div>
        <div class="gp-key-row">
          <span class="gp-key-label">${escapeHtml(pickL('对齐游戏大地图', '對齊遊戲大地圖', 'Sync Game Map'))}</span>
          <kbd class="guide-kbd">${hkSync}</kbd>
        </div>
        <div class="gp-key-row">
          <span class="gp-key-label">${escapeHtml(pickL('寻找最近收集品', '尋找最近收集品', 'Track Nearest'))}</span>
          <kbd class="guide-kbd">${hkFind}</kbd>
        </div>
        <div class="gp-key-row">
          <span class="gp-key-label">${escapeHtml(pickL('攻略大图快览', '攻略大圖快覽', 'Quick Peek Photo'))}</span>
          <kbd class="guide-kbd">${hkPeek}</kbd>
        </div>
        <div class="gp-key-row">
          <span class="gp-key-label">${escapeHtml(pickL('HUD 快捷标收集', 'HUD 快捷標收集', 'HUD Quick-Mark'))}</span>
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
          <span class="gp-scene-tag">${escapeHtml(pickL('手动微调示意', '手動微調示意', 'Manual Alignment'))}</span>
          <div class="gp-note-list">
            <div class="gp-note-line"><span class="gp-note-dot is-emerald"></span><span>${escapeHtml(pickL('按住绿圈拖到小地图正中间', '按住綠圈拖到小地圖正中間', 'Drag green circle to center'))}</span></div>
            <div class="gp-note-line"><span class="gp-note-dot is-sky"></span><span>${escapeHtml(pickL('拖右下绿点或滚轮调圈大小', '拖右下綠點或滾輪調圈大小', 'Drag handle or scroll to resize'))}</span></div>
            <div class="gp-note-line"><span class="gp-note-dot is-amber"></span><span>${escapeHtml(pickL('也可用下方滑块精细微调', '也可用下方滑桿精細微調', 'Use sliders for fine tuning'))}</span></div>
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
