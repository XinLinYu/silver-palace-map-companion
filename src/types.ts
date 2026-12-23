export type ElevationLevel = 'air' | 'high' | 'indoor' | 'ground' | 'low' | 'unknown';

export type ElevationFilter = 'all' | 'elevated' | 'indoor' | 'ground' | 'low' | 'unknown';

export type ThemeMode = 'dark' | 'light';

export type AccentPreset = 'cobalt' | 'silver-teal' | 'amber' | 'emerald' | 'violet' | 'rose';

export type HudRadiusPreset = 'near' | 'medium' | 'far';

export type HudHotkeyModifier = 'Alt' | 'Ctrl+Alt' | 'Shift+Alt';

export type CaptureBackendMode = 'auto' | 'gdi' | 'wgc';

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
  autoSyncViewport: boolean;
  liveTrackPlayer: boolean;
  followPlayerCenter: boolean;
  showPlayerTrail: boolean;
  trailWindowMinutes: number;
  hideCollected: boolean;
  showElevationBadges: boolean;
  alwaysOnTop: boolean;
  windowOpacity: number;
  activePackDir: string | null;
  onlineCacheMode: boolean;
  hiddenItemIds: string[];
  expandedBounds: WindowRect | null;
  pillPosition: [number, number] | null;
  themeMode: ThemeMode;
  accentPreset: AccentPreset;
  hudEnabled: boolean;
  hudAlwaysShowDualScreen: boolean;
  hudRadiusPreset: HudRadiusPreset;
  hudMaxItems: number;
  hudHotkeyEnabled: boolean;
  hudHotkeyModifier: HudHotkeyModifier;
  hudBounds: WindowRect | null;
  elevationFilter: ElevationFilter;
  captureBackend: CaptureBackendMode;
  minimapRoiProfiles: Record<string, MinimapRoiCalibration>;
}

export interface ConfigPatch {
  hotkeyToggle?: string;
  hotkeySync?: string;
  autoSyncViewport?: boolean;
  liveTrackPlayer?: boolean;
  followPlayerCenter?: boolean;
  showPlayerTrail?: boolean;
  trailWindowMinutes?: number;
  hideCollected?: boolean;
  showElevationBadges?: boolean;
  alwaysOnTop?: boolean;
  windowOpacity?: number;
  activePackDir?: string | null;
  onlineCacheMode?: boolean;
  hiddenItemIds?: string[];
  expandedBounds?: WindowRect | null;
  pillPosition?: [number, number] | null;
  themeMode?: ThemeMode;
  accentPreset?: AccentPreset;
  hudEnabled?: boolean;
  hudAlwaysShowDualScreen?: boolean;
  hudRadiusPreset?: HudRadiusPreset;
  hudMaxItems?: number;
  hudHotkeyEnabled?: boolean;
  hudHotkeyModifier?: HudHotkeyModifier;
  hudBounds?: WindowRect | null;
  elevationFilter?: ElevationFilter;
  captureBackend?: CaptureBackendMode;
  minimapRoiProfiles?: Record<string, MinimapRoiCalibration>;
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
  collectedIds: string[];
  notes: Record<string, string>;
  elevationOverrides: Record<string, ElevationLevel>;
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

export interface MarkerRecord {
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
  playerPose: PlayerPosePayload;
  trackingAvailability: TrackingAvailabilityPayload;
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
  dirLabel: string;
  distanceTier: string;
  showArrow: boolean;
  deadzone: boolean;
  inRoom: boolean;
  passwords: string[];
  warningText: string | null;
  noteExcerpt: string | null;
  image: string | null;
  isDemoted: boolean;
}

export interface ProximityHudUndo {
  markerId: string;
  name: string;
  elevationLevel: ElevationLevel;
  elevationShortLabel: string;
  expiresAtMs: number;
  remainingMs: number;
}

export interface ProximityHudPayload {
  visible: boolean;
  inRoom: boolean;
  regionLabel: string;
  hotkeyEnabled: boolean;
  hotkeyModifier: HudHotkeyModifier;
  hotkeyConflictSlots: number[];
  undoHotkeyConflict: boolean;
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
  interactive: boolean;
  geometry: HudGeometry;
  snapshot: ProximityHudPayload;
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
