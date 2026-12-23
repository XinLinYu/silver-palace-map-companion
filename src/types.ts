export type ElevationLevel = 'air' | 'high' | 'indoor' | 'ground' | 'low' | 'unknown';

export type ElevationFilter = 'all' | 'elevated' | 'indoor' | 'ground' | 'low' | 'unknown';

export type ThemeMode = 'dark' | 'light';

export type AccentPreset = 'cobalt' | 'silver-teal' | 'amber' | 'emerald' | 'violet' | 'rose';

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

export interface AppBootstrapPayload {
  config: AppConfig;
  progress: ProgressSummary;
  pack: PackData | null;
  visionReady: boolean;
  miniPillMode: boolean;
  hotkeyWarning: string | null;
  selftestMode: boolean;
  playerPose: PlayerPosePayload;
  trackingAvailability: TrackingAvailabilityPayload;
  updateStatus: UpdateStatusPayload;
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
