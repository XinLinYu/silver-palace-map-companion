export type ElevationLevel = 'air' | 'high' | 'indoor' | 'ground' | 'low' | 'unknown';

export type ElevationFilter = 'all' | 'elevated' | 'indoor' | 'ground' | 'low' | 'unknown';

export type ThemeMode = 'dark' | 'light';

export type AccentPreset = 'cobalt' | 'silver-teal' | 'amber' | 'emerald' | 'violet' | 'rose';

export type HudRadiusPreset = 'near' | 'medium' | 'far';

export type HudHotkeyModifier = 'Alt' | 'Ctrl+Alt' | 'Shift+Alt';

export type CaptureBackendMode = 'auto' | 'gdi' | 'wgc';

export type CollapseMode = 'radar' | 'pill';

export type HudDeferredMode = 'hide' | 'demote';

export type LocalePreference = 'auto' | 'zh-CN' | 'zh-TW' | 'en-US';

export type QuickPeekMode = 'hold' | 'toggle';

export type MinigameKind = 'coffee' | 'redvine';

export type MinigameRunMode = 'visualHint' | 'autoExecute';

export interface InputPrivilegeStatus {
  gameFound: boolean;
  canSendInput: boolean;
  uipiBlocked: boolean;
  message: string;
}

export interface OverlayAnnotation {
  id: string;
  normRect: [number, number, number, number];
  kind: string;
  badge: string;
  tone: string;
  detail: string | null;
}

export interface QteTelemetry {
  zoneTopNorm: number;
  zoneBotNorm: number;
  pointerYNorm: number | null;
  predictedYNorm: number | null;
  velocityNormPerSec: number;
  readyToHit: boolean;
}

export interface RedvineAdvice {
  shop: boolean;
  cost: number | null;
  balance: number | null;
  applied: string;
  action: string;
  item: string;
  slot: number;
  round: number;
  rounds: number;
  target: number;
  money: number;
  score: { kind: number; chips: number; mult: number; points: number; estimated: boolean } | null;
  odds: number | null;
  cards: string;
  alternative: string;
  order: number[];
  cardOrder?: number[];
  cardOrderPoints?: number | null;
  reason: string;
  learned: number;
}

export interface RedvineOverlayMeta {
  mode: MinigameRunMode;
  phaseLabel: string;
  summary: string;
  hotkeyToggle: string;
  hotkeyStop: string;
}

export interface RedvineLibraryEntry {
  name: string;
  confirmed: boolean;
  blocked: boolean;
  detail: string;
  uses: number;
}

export interface RedvineContactSummary {
  name: string;
  growth: number;
  extra: number;
  needsSync: boolean;
}

export interface RedvineStateSnapshot {
  deck: number;
  deckName: string;
  levels: number[];
  known: boolean[];
  remaining: number;
  total: number;
  estimated: boolean;
  round: number;
  rounds: number;
  contacts: RedvineContactSummary[];
}

export interface CoffeeSessionStats {
  ordersCompleted: number;
  heatsDone: number;
  frothTaps: number;
  retries: number;
}

export interface MinigameOverlayPayload {
  redvine?: RedvineAdvice;
  active: boolean;
  game: MinigameKind;
  mode: MinigameRunMode;
  phaseLabel: string;
  summary: string;
  hotkeyToggle: string;
  hotkeyStop: string;
  stopReason: string | null;
  clientRect: [number, number, number, number];
  annotations: OverlayAnnotation[];
  qteTelemetry: QteTelemetry | null;
  coffeeStats?: CoffeeSessionStats | null;
}

export interface MinigameOverlayBootstrapPayload {
  themeMode: ThemeMode;
  accentPreset: AccentPreset;
  locale: string;
  payload: MinigameOverlayPayload;
}

export interface MinigameStatusPayload {
  active: boolean;
  game: MinigameKind;
  mode: MinigameRunMode;
  phaseLabel: string;
  summary: string;
  lastStopReason: string | null;
  privilege: InputPrivilegeStatus;
  coffeeStats?: CoffeeSessionStats | null;
}

export interface MinigameDiagnosticResult {
  ok: boolean;
  game: MinigameKind;
  phaseLabel: string;
  summary: string;
  detectedItems: string[];
  clientSize: [number, number];
  captureBackend: string;
  elapsedMs: number;
}

export type DeferredReasonPreset = '缺前置' | '等时间' | '找不到' | '打不过';

export interface CustomFilterPreset {
  id: string;
  name: string;
  hiddenItemIds: string[];
  elevationFilter: ElevationFilter;
  onlyWithPassword: boolean;
}

export interface MinimapRoiCalibration {
  cxRatio: number;
  cyRatio: number;
  rRatio: number;
  manual: boolean;
  refResolution: string;
}

export interface WindowRect {
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface AppConfig {
  configVersion?: number;
  hotkeyToggle: string;
  hotkeySync: string;
  hotkeyFindNearest: string;
  hotkeyQuickPeek: string;
  quickPeekMode: QuickPeekMode;
  locale: LocalePreference;
  onlyWithPassword: boolean;
  onlyDeferred: boolean;
  quickFilterCollapsed: boolean;
  customFilterPresets: CustomFilterPreset[];
  autoSyncViewport: boolean;
  liveTrackPlayer: boolean;
  followPlayerCenter: boolean;
  showPlayerTrail: boolean;
  trailWindowMinutes: number;
  hideCollected: boolean;
  showElevationBadges: boolean;
  alwaysOnTop: boolean;
  windowOpacity: number;
  uiScale: number;
  activePackDir: string | null;
  onlineCacheMode: boolean;
  hiddenItemIds: string[];
  expandedBounds: WindowRect | null;
  pillPosition: [number, number] | null;
  collapseMode: CollapseMode;
  radarBounds: WindowRect | null;
  radarRotateWithHeading: boolean;
  radarZoom: number;
  radarOpacity: number;
  themeMode: ThemeMode;
  accentPreset: AccentPreset;
  hudEnabled: boolean;
  hudAlwaysShowDualScreen: boolean;
  hudRadiusPreset: HudRadiusPreset;
  hudRadiusFrac: number;
  hudMaxItems: number;
  hudHotkeyEnabled: boolean;
  hudHotkeyModifier: HudHotkeyModifier;
  hudBounds: WindowRect | null;
  hudDeferredMode: HudDeferredMode;
  navAutoNext: boolean;
  elevationFilter: ElevationFilter;
  captureBackend: CaptureBackendMode;
  minimapRoiProfiles: Record<string, MinimapRoiCalibration>;
  minimapCalibrationCompleted: boolean;
  onboardingCalibrationDismissed?: boolean;
  seenGuideIds: string[];
  lastSeenAppVersion?: string | null;
  hotkeyMinigameToggle?: string;
  hotkeyMinigameStop?: string;
  minigameSelected?: MinigameKind;
  minigameMode?: MinigameRunMode;
  minigameAutoRiskAccepted?: boolean;
  coffeeQteLeadMs?: number;
  coffeeActionKey?: string;
  coffeeAutoSelect?: boolean;
  coffeeAutoHeat?: boolean;
  coffeeAutoFroth?: boolean;
  redvineDeck?: number;
}

export interface ConfigPatch {
  hotkeyToggle?: string;
  hotkeySync?: string;
  hotkeyFindNearest?: string;
  hotkeyQuickPeek?: string;
  quickPeekMode?: QuickPeekMode;
  locale?: LocalePreference;
  onlyWithPassword?: boolean;
  onlyDeferred?: boolean;
  quickFilterCollapsed?: boolean;
  customFilterPresets?: CustomFilterPreset[];
  autoSyncViewport?: boolean;
  liveTrackPlayer?: boolean;
  followPlayerCenter?: boolean;
  showPlayerTrail?: boolean;
  trailWindowMinutes?: number;
  hideCollected?: boolean;
  showElevationBadges?: boolean;
  alwaysOnTop?: boolean;
  windowOpacity?: number;
  uiScale?: number;
  activePackDir?: string | null;
  onlineCacheMode?: boolean;
  hiddenItemIds?: string[];
  expandedBounds?: WindowRect | null;
  pillPosition?: [number, number] | null;
  collapseMode?: CollapseMode;
  radarBounds?: WindowRect | null;
  radarRotateWithHeading?: boolean;
  radarZoom?: number;
  radarOpacity?: number;
  themeMode?: ThemeMode;
  accentPreset?: AccentPreset;
  hudEnabled?: boolean;
  hudAlwaysShowDualScreen?: boolean;
  hudRadiusPreset?: HudRadiusPreset;
  hudRadiusFrac?: number;
  hudMaxItems?: number;
  hudHotkeyEnabled?: boolean;
  hudHotkeyModifier?: HudHotkeyModifier;
  hudBounds?: WindowRect | null;
  hudDeferredMode?: HudDeferredMode;
  navAutoNext?: boolean;
  elevationFilter?: ElevationFilter;
  captureBackend?: CaptureBackendMode;
  minimapRoiProfiles?: Record<string, MinimapRoiCalibration>;
  minimapCalibrationCompleted?: boolean;
  onboardingCalibrationDismissed?: boolean;
  seenGuideIds?: string[];
  lastSeenAppVersion?: string | null;
  hotkeyMinigameToggle?: string;
  hotkeyMinigameStop?: string;
  minigameSelected?: MinigameKind;
  minigameMode?: MinigameRunMode;
  minigameAutoRiskAccepted?: boolean;
  coffeeQteLeadMs?: number;
  coffeeActionKey?: string;
  coffeeAutoSelect?: boolean;
  coffeeAutoHeat?: boolean;
  coffeeAutoFroth?: boolean;
  redvineDeck?: number;
}

export type TrackingAvailabilityStatus = 'idle' | 'tracking' | 'in_room' | 'unavailable';

export interface TrackingAvailabilityPayload {
  status: TrackingAvailabilityStatus;
  episodeId: number;
}

export type AppUpdateState =
  | 'idle'
  | 'checking'
  | 'upToDate'
  | 'downloading'
  | 'ready'
  | 'error';

export interface UpdateStatusPayload {
  state: AppUpdateState;
  currentVersion: string;
  latestVersion: string | null;
  notes: string | null;
  pubDate: string | null;
  progressPct: number;
  downloadedBytes: number;
  totalBytes: number;
  error: string | null;
  stagedPath: string | null;
  checkedAtMs: number | null;
}

export interface ExpandPreparePayload {
  seq: number;
  wasPill: boolean;
  isMaximized: boolean;
  centerOnPlayer: boolean;
  playerPose: PlayerPosePayload;
  trackingAvailability: TrackingAvailabilityPayload;
}

export interface ThemeChangedPayload {
  themeMode: ThemeMode;
  accentPreset: AccentPreset;
}

export interface TrailPoint {
  lat: number;
  lng: number;
  timestampMs: number;
}

export interface TrailSegment {
  targetKind: string;
  sceneId: string | null;
  floorId: string | null;
  points: TrailPoint[];
}

export interface PlayerPosePayload {
  matched: boolean;
  trackingActive: boolean;
  targetKind: string;
  sceneId: string | null;
  floorId: string | null;
  latLng: [number, number] | null;
  headingDeg: number;
  confidence: number;
  teleported: boolean;
  updatedAtMs: number;
  segments: TrailSegment[];
  trailIncremental?: boolean;
  trailStartMs?: number;
}

export interface PillWindowMetrics {
  logicalWidth: number;
  logicalHeight: number;
  isVisible: boolean;
  hasLayered: boolean;
  hasTransparentFlag: boolean;
  hasNoactivate: boolean;
  clickThroughState: boolean;
  ownProcessForeground: boolean;
}

export interface ProgressSnapshotMeta {
  index: number;
  reason: string;
  timestampMs: number;
  count: number;
}

export interface ProgressSummary {
  storageStatus?: 'normal' | 'recovered' | 'damaged' | 'readOnly' | 'backupFailed';
  collectedIds: string[];
  notes: Record<string, string>;
  elevationOverrides: Record<string, ElevationLevel>;
  deferred: Record<string, string>;
  history: ProgressSnapshotMeta[];
}

export interface ImportSummary {
  importedCollected: number;
  importedNotes: number;
  summary: ProgressSummary;
}

export interface RewardEntry {
  name: string;
  count: number;
}

export interface CategoryItemDef {
  id: string;
  name: string;
  icon: string;
  color: string;
  markerSize?: number;
  visible: boolean;
}

export interface CategoryDef {
  id: string;
  name: string;
  icon: string;
  expanded: boolean;
  items: CategoryItemDef[];
}

export interface IndoorPlacement {
  s: string;
  f: string;
  x: number;
  y: number;
}

export type CrystalStatus = 'fixed' | 'excluded' | 'verified' | 'estimated' | 'pending' | 'disputed' | 'unknown';

export interface RouteOptions {
  mode: 'shortest' | 'value' | 'efficiency';
  filter: 'visible' | 'all' | 'deferred';
  layer: 'both' | 'surface' | 'indoor';
  current: boolean;
  districts: string[];
  limit: number;
  excludePending: boolean;
}

export interface RoutePlan {
  token: number;
  ids: string[];
  remaining: string[];
  running: boolean;
  options: RouteOptions;
  meters: number;
  partial: boolean;
}

export interface MarkerRecord {
  crystal?: {
    value: number | null;
    status: CrystalStatus;
    raw: number | null;
    evidence: string | null;
    template: boolean;
  };
  id: string;
  categoryId: string;
  itemId: string;
  name: string;
  pos: [number, number];
  note: string | null;
  rewards: RewardEntry[];
  image: string | null;
  title: string | null;
  rewardNote: string | null;
  resolvedRegion: string;
  objective: string | null;
  indoor: IndoorPlacement | null;
  provisional: boolean;
  range: [number, number][] | null;
  passwords: string[];
}

export interface DistrictRegion {
  id: string;
  name: string;
  points: [number, number][];
  visible: boolean;
}

export interface IndoorFloor {
  id: string;
  label: string;
  img: string;
  w: number;
  h: number;
  box?: [number, number, number, number];
}

export interface IndoorEntry {
  id: string;
  pos: [number, number];
  img?: string;
}

export interface IndoorScene {
  region?: string | null;
  id: string;
  name: string;
  floors: IndoorFloor[];
  entries: IndoorEntry[];
}

export interface IndoorData {
  scenes: IndoorScene[];
}

export interface PackData {
  packDir: string;
  mapWidth: number;
  mapHeight: number;
  categories: CategoryDef[];
  markers: MarkerRecord[];
  regions: DistrictRegion[];
  indoor: IndoorData;
  totalMarkers: number;
}

export interface ViewportMatchResult {
  matched: boolean;
  targetKind: string;
  sceneId: string | null;
  floorId: string | null;
  leafletBounds: [[number, number], [number, number]] | null;
  centerLatLng: [number, number] | null;
  pixelRect: [number, number, number, number] | null;
  scaleMapPerScreen: number | null;
  inliers: number;
  confidence: number;
  elapsedMs: number;
  message: string;
  playerLatLng?: [number, number] | null;
  playerMapPixel?: [number, number] | null;
  playerHeadingDeg?: number | null;
}

export interface DownloadProgress {
  current: number;
  total: number;
  file: string;
  stage: string;
}

export type PackUpdateState =
  | 'idle'
  | 'checking'
  | 'upToDate'
  | 'downloading'
  | 'ready'
  | 'updated'
  | 'error';

export interface PackUpdateStatusPayload {
  state: PackUpdateState;
  currentRef: string | null;
  latestRef: string | null;
  totalMarkers: number | null;
  previousMarkers: number | null;
  progressPct: number;
  file: string | null;
  stage: string | null;
  error: string | null;
  checkedAtMs: number | null;
}

export interface PackUpdatedPayload {
  pack: PackData;
  revision: string;
  totalMarkers: number;
  previousMarkers: number;
  mapImagesChanged: boolean;
  silent: boolean;
}

export interface AppBootstrapPayload {
  config: AppConfig;
  progress: ProgressSummary;
  pack: PackData | null;
  visionReady: boolean;
  miniPillMode: boolean;
  hotkeyWarning: string | null;
  hudHotkeyWarning: string | null;
  selftestMode: boolean;
  currentAppVersion?: string;
  upgradedFromVersion?: string | null;
  playerPose: PlayerPosePayload;
  trackingAvailability: TrackingAvailabilityPayload;
  navigationState: NavigationStatePayload;
  updateStatus: UpdateStatusPayload;
  packUpdateStatus: PackUpdateStatusPayload;
}

export type GameCategoryId =
  | 'chest'
  | 'explore'
  | 'collect'
  | 'errand'
  | 'anecdote'
  | 'gather';

export interface MarkerVisualSpec {
  itemId: string;
  categoryId: GameCategoryId;
  iconUrl: string;
  iconCrop: [number, number, number, number];
  ringColor: string;
  glowColor: string;
  baseSize: number;
  countsForRegionProgress: boolean;
}

export type ActiveMapView =
  | { kind: 'surface' }
  | { kind: 'indoor'; sceneId: string; floorId: string };

export interface WindowAnimEvent {
  kind: 'idle' | 'maximizing' | 'unmaximizing' | 'minimizing' | 'minimized' | 'restoring' | 'to-pill' | 'from-pill' | 'hiding';
  isMaximized: boolean;
  durationMs: number;
}

export type NavigationStage = 'direct' | 'to_sewer_entry' | 'switch_floor';

export interface NavigationStatePayload {
  active: boolean;
  markerId: string | null;
  itemId: string | null;
  name: string | null;
  region: string | null;
  elevationLevel: ElevationLevel | null;
  elevationShortLabel: string | null;
  passwords: string[];
  targetKind: 'surface' | 'indoor';
  sceneId: string | null;
  floorId: string | null;
  floorLabel: string | null;
  /** Real marker lat/lng in its own layer */
  markerLatLng: [number, number] | null;
  /** Effective guidance coordinate in the player's current layer (e.g., nearest sewer entry when on surface) */
  effectiveKind: 'surface' | 'indoor';
  effectiveLatLng: [number, number] | null;
  stage: NavigationStage;
  stageLabel: string;
  stageSubtext: string | null;
  distanceMeters: number | null;
  autoMode: boolean;
  entryId?: string | null;
  entryImage?: string | null;
  entrySceneName?: string | null;
}

export interface ProximityHudPinnedItem {
  markerId: string;
  slotIndex: number | null;
  inProximity: boolean;
  itemId: string;
  name: string;
  region: string;
  elevationLevel: ElevationLevel;
  elevationShortLabel: string;
  stage: NavigationStage;
  stageLabel: string;
  stageSubtext: string | null;
  relDeg: number;
  sectorIdx?: number | null;
  dirLabel: string;
  distanceMeters?: number | null;
  distanceText: string;
  showArrow: boolean;
  passwords: string[];
  floorLabel?: string | null;
  entryId?: string | null;
  entrySceneName?: string | null;
  image?: string | null;
  noteExcerpt?: string | null;
  warningText?: string | null;
}

export interface ProximityHudItem {
  id: string;
  slotIndex: number;
  itemId: string;
  name: string;
  region: string;
  elevationLevel: ElevationLevel;
  elevationShortLabel: string;
  elevationDetailTag: string;
  relDeg: number;
  sectorIdx?: number | null;
  dirLabel: string;
  distanceTierKey?: string;
  distanceTier: string;
  showArrow: boolean;
  deadzone: boolean;
  inRoom: boolean;
  passwords: string[];
  warningText: string | null;
  noteExcerpt: string | null;
  image: string | null;
  isDemoted: boolean;
  isDeferred: boolean;
}

export type QuickPeekSourceKind =
  | 'pinned_sewer_entry'
  | 'pinned_marker'
  | 'nearby_marker'
  | 'empty';

export interface QuickPeekPayload {
  visible: boolean;
  sourceKind: QuickPeekSourceKind;
  markerId: string | null;
  itemId: string | null;
  name: string;
  region: string;
  elevationLevel: ElevationLevel;
  stage: NavigationStage;
  floorLabel: string | null;
  distanceMeters: number | null;
  distanceTierKey: string | null;
  distanceText: string;
  passwords: string[];
  warningText: string | null;
  noteExcerpt: string | null;
  image: string | null;
  entryId: string | null;
  entrySceneName: string | null;
  mode: QuickPeekMode;
  hotkeyLabel: string;
}

export interface QuickPeekBootstrapPayload {
  themeMode: ThemeMode;
  accentPreset: AccentPreset;
  locale: LocalePreference;
  packRevision: string;
  payload: QuickPeekPayload;
}

export interface PillBootstrapPayload {
  locale: LocalePreference;
}

export interface ProximityHudUndo {
  markerId: string;
  itemId?: string;
  name: string;
  elevationLevel: ElevationLevel;
  elevationShortLabel: string;
  expiresAtMs: number;
  remainingMs: number;
}

export interface ProximityHudRouteInfo {
  mode: RouteOptions['mode'];
  totalStops: number;
  remainingStops: number;
  completedStops: number;
  remainingCrystals: number;
  meters: number;
  nextStopName?: string | null;
}

export interface ProximityHudPayload {
  visible: boolean;
  inRoom: boolean;
  regionLabel: string;
  hotkeyEnabled: boolean;
  hotkeyModifier: HudHotkeyModifier;
  hotkeyConflictSlots: number[];
  undoHotkeyConflict: boolean;
  route?: ProximityHudRouteInfo | null;
  pinned: ProximityHudPinnedItem | null;
  items: ProximityHudItem[];
  undo: ProximityHudUndo | null;
  updatedAtMs: number;
}

export interface HudGeometry {
  x: number;
  y: number;
  width: number;
  maxHeight: number;
  visibleHeight: number;
  avoidedMinimap: boolean;
}

export interface HudBootstrapPayload {
  themeMode: ThemeMode;
  accentPreset: AccentPreset;
  locale?: LocalePreference;
  packRevision?: string;
  interactive: boolean;
  geometry: HudGeometry;
  snapshot: ProximityHudPayload;
}

export interface RadarGeometry {
  x: number;
  y: number;
  width: number;
  height: number;
  avoidedMinimap: boolean;
}

export interface RadarMarkerBrief {
  id: string;
  itemId: string;
  name: string;
  region: string;
  lat: number;
  lng: number;
  sceneId: string | null;
  floorId: string | null;
  elevationLevel: ElevationLevel;
  elevationShortLabel: string;
  passwords: string[];
  isDeferred: boolean;
}

export interface RadarSceneEntry {
  sceneId: string;
  sceneName: string;
  lat: number;
  lng: number;
}

export interface RadarFloorInfo {
  sceneId: string;
  sceneName: string;
  floorId: string;
  floorLabel: string;
  img: string;
  w: number;
  h: number;
}

export interface RadarMarkersDeltaPayload {
  removeIds: string[];
  upsert: RadarMarkerBrief[];
}

export interface RadarRouteStop {
  id: string;
  lat: number;
  lng: number;
  sceneId: string | null;
  floorId: string | null;
  isEntry: boolean;
  num: number;
}

export interface RadarRoutePayload {
  active: boolean;
  mode: RouteOptions['mode'];
  remainingCount: number;
  totalCount: number;
  remainingCrystals: number;
  meters: number;
  stops: RadarRouteStop[];
}

export interface RadarBootstrapPayload {
  themeMode: ThemeMode;
  accentPreset: AccentPreset;
  locale?: LocalePreference;
  visible?: boolean;
  interactive: boolean;
  geometry: RadarGeometry;
  rotateWithHeading: boolean;
  zoom: number;
  opacity: number;
  showPlayerTrail: boolean;
  trailWindowMinutes: number;
  showElevationBadges: boolean;
  mapWidth: number;
  mapHeight: number;
  packRevision: string;
  floors: RadarFloorInfo[];
  sewerEntries: RadarSceneEntry[];
  markers: RadarMarkerBrief[];
  playerPose: PlayerPosePayload;
  trackingAvailability: TrackingAvailabilityPayload;
  navigationState: NavigationStatePayload;
  route?: RadarRoutePayload | null;
}

export interface TrackingDiagnosticSnapshot {
  captureBackendConfig: CaptureBackendMode;
  activeBackend: 'gdi' | 'wgc_sdr' | 'wgc_hdr' | string;
  autoFallbackReason: string | null;
  hdrSupported: boolean;
  hdrEnabled: boolean;
  sdrWhiteNits: number;
  wgcSupported: boolean;
  wgcBorderlessSupported: boolean;
  gameDetected: boolean;
  gameTitle: string | null;
  clientWidth: number;
  clientHeight: number;
  aspectBucket: string;
  roiSource: 'default' | 'auto' | 'manual' | string;
  activeRoi: MinimapRoiCalibration;
  stage: string;
  stageLabel: string;
  stageDetail: string;
  confidence: number;
  captureMs: number;
  matchMs: number;
  northUp: boolean | null;
  targetKind: string;
  updatedAtMs: number;
}

export interface RoiTestResult {
  chevronOk: boolean;
  bezelOk: boolean;
  interiorOk: boolean;
  mapMatched: boolean;
  confidence: number;
  targetKind: string;
  stage: string;
  message: string;
  refinedCxRatio: number | null;
  refinedCyRatio: number | null;
  bezelHitRatio: number;
}

export interface DiagnosticPreviewPayload {
  ok: boolean;
  message: string;
  occludedBySelf: boolean;
  imageDataUrl: string | null;
  previewWidth: number;
  previewHeight: number;
  wideRect: [number, number, number, number];
  clientRect: [number, number, number, number];
  aspectBucket: string;
  roiSource: string;
  activeRoi: MinimapRoiCalibration;
  defaultRoi: MinimapRoiCalibration;
  testResult: RoiTestResult | null;
  diagnostic: TrackingDiagnosticSnapshot;
}

export interface AutoCalibrateResult {
  found: boolean;
  message: string;
  aspectBucket: string;
  calibration: MinimapRoiCalibration | null;
  testResult: RoiTestResult | null;
}

export interface HotkeyProbeResult {
  ok: boolean;
  canonical: string | null;
  error: string | null;
  conflictKind: 'invalid' | 'peer' | 'hud' | 'os' | null;
}
