// Typed wrappers around every Tauri command the backend exposes.
import { invoke } from '@tauri-apps/api/core';

export interface DashboardStats {
  snapshots: number;
  closedTabs: number;
  closedWindows: number;
  pinnedSites: number;
  visitEst: number;
  firstSnapshotMs: number | null;
  lastSnapshotMs: number | null;
  recoveryPoints: number;
}

export interface BrowserProfileRow {
  browser: string;
  profile: string;
  snapshots: number;
  lastSnapshotMs: number | null;
}

export interface ClosedTabRow {
  id: number;
  url: string;
  title: string;
  favicon: string | null;
  domain: string;
  pinned: boolean;
  browser: string;
  profile: string;
  openedMs: number | null;
  closedMs: number;
  lastActiveMs: number | null;
  activeMs: number;
  visitCount: number;
  groupName: string | null;
  groupColor: string | null;
  partOfClosedWindow: boolean;
  source: string;
  confidence: string;
  windowEventId: number | null;
  sourceBatchId: number | null;
}

export interface ClosedTabPage {
  rows: ClosedTabRow[];
  total: number;
}

export interface ClosedTabFilter {
  q?: string;
  pinnedOnly?: boolean;
  browser?: string;
  source?: string;
  dateFrom?: number;
  dateTo?: number;
  minActiveMs?: number;
  batchId?: number;
  limit?: number;
  offset?: number;
}

export interface ClosedWindowRow {
  id: number;
  browser: string;
  profile: string;
  windowId: string;
  closedMs: number;
  tabCount: number;
  pinnedCount: number;
  source: string;
  snapshotId: number | null;
  sourceBatchId: number | null;
}

export interface SnapshotRow {
  id: number;
  takenMs: number;
  browser: string;
  profile: string;
  tabCount: number;
  windowCount: number;
  reason: string;
  recoveryPoint: boolean;
  droppedCount: number;
}

export interface SnapshotTabHit {
  snapshotId: number;
  takenMs: number;
  browser: string;
  profile: string;
  tabCount: number;
  windowCount: number;
  droppedCount: number;
  reason: string;
  recoveryPoint: boolean;
  windowId: string;
  tabIndex: number;
  url: string;
  title: string;
  favicon: string | null;
  pinned: boolean;
  groupName: string | null;
  groupColor: string | null;
}

export interface TimelineChange {
  snapshotId: number;
  previousSnapshotId: number;
  added: number;
  removed: number;
  changed: number;
}

export interface TabRecord {
  url: string;
  title: string;
  favicon: string | null;
  pinned: boolean;
  tabIndex: number;
  windowId: string;
  groupName: string | null;
  groupColor: string | null;
  browser: string;
  profile: string;
  openedMs: number | null;
  closedMs: number | null;
  lastActiveMs: number | null;
  activeMs: number;
  visitCount: number;
  partOfClosedWindow: boolean;
  incognito: boolean;
  source: string;
  confidence: string;
}

export interface BrowserSnapshot {
  browser: string;
  profile: string;
  windows: { windowId: string; focused: boolean; incognito: boolean; tabs: TabRecord[] }[];
}

export interface SiteStatRow {
  id: number;
  url: string;
  urlKey: string;
  domain: string;
  title: string;
  favicon: string | null;
  visitCount: number;
  activeMs: number;
  lastSeenMs: number;
  firstSeenMs: number;
  pinned: boolean;
}

export interface PinnedSiteRow {
  id: number;
  url: string;
  domain: string;
  title: string;
  favicon: string | null;
  browser: string;
  profile: string;
  firstPinnedMs: number;
  lastPinnedMs: number;
  pinCount: number;
  currentlyPinned: boolean;
  groupName: string | null;
  groupColor: string | null;
}

export interface SearchHit {
  url: string;
  domain: string;
  title: string;
  kind: string;
  pinned: boolean;
  visitCount: number;
  activeMs: number;
  lastSeenMs: number;
}

export interface Settings {
  captureIntervalSecs: number;
  captureIncognito: boolean;
  exclusions: string[];
  retentionKeepAllHours: number;
  retentionHourlyDays: number;
  retentionDailyDays: number;
  keepRecoveryPointsForever: boolean;
  startWithWindows: boolean;
  minimiseToTray: boolean;
  theme: 'dark' | 'light' | 'system';
  recordingPaused: boolean;
  encryptionEnabled: boolean;
  dailyBackup: boolean;
  backupKeep: number;
  notifyOnMassClose: boolean;
  massCloseTabThreshold: number;
  massCloseWindowSecs: number;
  portableFolder: string;
  portableScheduleWeekly: boolean;
  portableKeep: number;
  maintenanceIntegrityDaily: boolean;
  maintenanceVacuumWeekly: boolean;
}

export interface RestoreMode {
  newWindow: boolean;
  skipOpen: boolean;
}

export interface SessionFileInfo {
  path: string;
  name: string;
  sizeBytes: number;
  modifiedMs: number | null;
  kind: string;
  encrypted: boolean;
}

export interface DetectedProfileInfo {
  browser: string;
  profileDir: string;
  displayName: string | null;
  path: string;
  files: SessionFileInfo[];
}

export interface ImportBatchRow {
  id: number;
  startedMs: number;
  finishedMs: number | null;
  source: string;
  sourcePath: string | null;
  browser: string | null;
  profile: string | null;
  itemsFound: number;
  itemsImported: number;
  status: string;
  error: string | null;
  importedTabs: number;
  importedWindows: number;
}

export interface ImportOutcome {
  itemsFound: number;
  itemsImported: number;
  /** How many of the imported tabs were pinned (the lost-pinned-tabs case). */
  pinnedImported: number;
  batchId: number;
  file: string;
  kind: string;
  warnings: string[];
}

export interface ImportBatchCounts {
  tabs: number;
  windows: number;
}

export interface DayActivity {
  dayMs: number;
  visitCount: number;
  activeMs: number;
}

export interface ComparisonSide {
  id: number;
  takenMs: number;
  browser: string;
  profile: string;
  tabCount: number;
  windowCount: number;
  reason: string;
}

export interface ComparisonTab {
  snapshotId: number;
  windowId: string;
  tabIndex: number;
  url: string;
  title: string;
  favicon: string | null;
  pinned: boolean;
  groupName: string | null;
  groupColor: string | null;
}

export interface ComparisonField {
  field: string;
  before: string;
  after: string;
}

export interface ComparisonChange {
  windowId: string;
  fields: string[];
  values: ComparisonField[];
  before: ComparisonTab;
  after: ComparisonTab;
}

export interface ComparisonWindow {
  windowId: string;
  windowAdded: boolean;
  windowRemoved: boolean;
  added: ComparisonTab[];
  removed: ComparisonTab[];
  changed: ComparisonChange[];
}

export interface SnapshotComparison {
  before: ComparisonSide;
  after: ComparisonSide;
  windows: ComparisonWindow[];
}

export interface BackupInfo {
  path: string;
  name: string;
  sizeBytes: number;
  modifiedMs: number | null;
  readable: boolean;
  encrypted: boolean;
}

export interface RestoreBackupOutcome {
  restored: string;
  safetyBackup: string;
  encrypted: boolean;
}

export interface PortableBundleInfo {
  path: string;
  name: string;
  createdMs: number;
  encrypted: boolean;
  hasDpapiKey: boolean;
  hasPassphraseKey: boolean;
  databaseSize: number;
  valid: boolean;
}

export interface PortableBundleOutcome {
  path: string;
  encrypted: boolean;
  passphraseProtected: boolean;
}

export interface LastRestoreInfo {
  available: boolean;
  restoredFrom: string;
  safetyBackup: string;
  takenMs: number;
  safetyExists: boolean;
}

export interface BackupVerification {
  path: string;
  readable: boolean;
  encrypted: boolean;
  integrityOk: boolean;
  messages: string[];
}

export interface BackupPreview {
  path: string;
  name: string;
  readable: boolean;
  encrypted: boolean;
  snapshots: number;
  snapshotTabs: number;
  closedTabs: number;
  closedWindows: number;
  schemaVersion: number;
  sampleTabs: { title: string; url: string; windowId: string; pinned: boolean }[];
  error: string;
}

export interface PortableScheduleStatus {
  enabled: boolean;
  keep: number;
  hasPassphrase: boolean;
  lastRunMs: number;
  nextRunMs: number;
  lastError: string;
  lastBundle: string;
  folder: string;
}

export interface PortableBundleVerification {
  path: string;
  manifestOk: boolean;
  checksumOk: boolean;
  readable: boolean;
  encrypted: boolean;
  messages: string[];
}

export interface VaultDiagnostics {
  vaultPath: string;
  diskUsageBytes: number;
  fileSizeBytes: number;
  pageCount: number;
  pageSize: number;
  journalMode: string;
  schemaVersion: number;
  encrypted: boolean;
  snapshots: number;
  closedTabs: number;
  closedWindows: number;
  pinnedSites: number;
  importBatches: number;
  integrityOk: boolean;
  integrityMessages: string[];
  lastRetentionMs: number;
  lastBackupMs: number;
  lastVacuumMs: number;
  maintenanceIntegrityDaily: boolean;
  maintenanceVacuumWeekly: boolean;
  lastMaintenanceIntegrityMs: number;
  lastMaintenanceIntegrityOk: boolean;
  lastMaintenanceIntegrityMessage: string;
  lastMaintenanceVacuumMs: number;
  lastMaintenanceVacuumOk: boolean;
  lastMaintenanceVacuumError: string;
}

export interface AuditEntry {
  atMs: number;
  action: string;
  source: string;
  safetyBackup: string;
  encrypted: boolean;
  ok: boolean;
  message: string;
}

export interface OverviewStats {
  todaySnapshots: number;
  todayClosedTabs: number;
  todayClosedWindows: number;
  pendingRestores: number;
  totalSnapshots: number;
  totalClosedTabs: number;
  auditEntries: AuditEntry[];
  lastExtensionSeenMs: number;
  encrypted: boolean;
}

export interface SettingsExportInfo {
  path: string;
  name: string;
  modifiedMs: number | null;
  sizeBytes: number;
}

export interface SettingsChange {
  key: string;
  before: string;
  after: string;
}

export interface SettingsImportPreview {
  path: string;
  name: string;
  changed: SettingsChange[];
}

export interface VacuumOutcome {
  beforeBytes: number;
  afterBytes: number;
  freedBytes: number;
}

export const api = {
  dashboard: () => invoke<DashboardStats>('dashboard'),
  overview: () => invoke<OverviewStats>('overview'),
  snapshotNow: () => invoke<number>('snapshot_now'),
  browserProfiles: () => invoke<BrowserProfileRow[]>('browser_profiles'),
  recentlyClosed: (filter: ClosedTabFilter) => invoke<ClosedTabPage>('recently_closed', { filter }),
  exportClosedViewCsv: (filter: ClosedTabFilter, sort: string) =>
    invoke<string>('export_closed_view_csv', { filter, sort }),
  closedWindows: (browser?: string, limit = 100, offset = 0) =>
    invoke<ClosedWindowRow[]>('closed_windows', { browser, limit, offset }),
  closedWindowTabs: (windowEventId: number) =>
    invoke<ClosedTabRow[]>('closed_window_tabs', { windowEventId }),
  restoreTabs: (ids: number[], mode: RestoreMode) => invoke<number>('restore_tabs', { ids, mode }),
  restoreWindow: (windowEventId: number, mode: RestoreMode) =>
    invoke<number>('restore_window', { windowEventId, mode }),
  restoreSnapshot: (snapshotId: number, mode: RestoreMode) =>
    invoke<number>('restore_snapshot', { snapshotId, mode }),
  restoreLastClosedWindow: () => invoke<number | null>('restore_last_closed_window'),
  recentRestoreRequests: () => invoke<[number, string, string, string, number | null][]>('recent_restore_requests'),
  timeline: (from: number | undefined, to: number | undefined, browser: string | undefined, limit = 300, offset = 0) =>
    invoke<SnapshotRow[]>('timeline', { from, to, browser, limit, offset }),
  snapshotDetail: (snapshotId: number) => invoke<BrowserSnapshot | null>('snapshot_detail', { snapshotId }),
  compareSnapshots: (beforeId: number, afterId: number) =>
    invoke<SnapshotComparison>('compare_snapshots', { beforeId, afterId }),
  exportComparison: (beforeId: number, afterId: number, format: 'html' | 'json' | 'csv' | 'print') =>
    invoke<string>('export_comparison', { beforeId, afterId, format }),
  searchSnapshots: (query: string, limit = 200) =>
    invoke<SnapshotTabHit[]>('search_snapshots', { query, limit }),
  timelineChanges: (snapshotIds: number[]) =>
    invoke<TimelineChange[]>('timeline_changes', { snapshotIds }),
  restoreSnapshotWindow: (snapshotId: number, windowId: string, mode: RestoreMode) =>
    invoke<number>('restore_snapshot_window', { snapshotId, windowId, mode }),
  restoreSnapshotTab: (snapshotId: number, windowId: string, tabIndex: number, mode: RestoreMode) =>
    invoke<number>('restore_snapshot_tab', { snapshotId, windowId, tabIndex, mode }),
  topSites: (window: 'day' | 'week' | 'month' | 'all', metric: 'count' | 'active', limit = 30, browser?: string) =>
    invoke<SiteStatRow[]>('top_sites', { window, metric, limit, browser }),
  activityByDay: (days = 30, browser?: string) =>
    invoke<DayActivity[]>('activity_by_day', { days, browser }),
  statBrowsers: () => invoke<string[]>('stat_browsers'),
  snapshotBrowsers: () => invoke<string[]>('snapshot_browsers'),
  pinnedVault: (browser?: string) => invoke<PinnedSiteRow[]>('pinned_vault', { browser }),
  repinAll: (mode: RestoreMode, scope: 'current' | 'all' = 'current') => invoke<number>('repin_all', { mode, scope }),
  restorePinnedSite: (id: number, mode: RestoreMode) => invoke<number>('restore_pinned_site', { id, mode }),
  restorePinnedSites: (ids: number[], mode: RestoreMode) =>
    invoke<number>('restore_pinned_sites', { ids, mode }),
  globalSearch: (query: string, limit = 30) => invoke<SearchHit[]>('global_search', { query, limit }),
  settingsGet: () => invoke<Settings>('settings_get'),
  settingsSet: (settings: Settings) => invoke<void>('settings_set', { settings }),
  settingsReset: () => invoke<Settings>('settings_reset'),
  pauseToggle: () => invoke<boolean>('pause_toggle'),
  addSensitiveExclusions: () => invoke<string[]>('add_sensitive_exclusions'),
  retentionRun: () => invoke<Record<string, number>>('retention_run'),
  retentionPreview: () => invoke<[number, number, number, number]>('retention_preview'),
  backupNow: () => invoke<string>('backup_now'),
  listBackups: () => invoke<BackupInfo[]>('list_backups'),
  restoreBackup: (path: string) => invoke<RestoreBackupOutcome>('restore_backup', { path }),
  lastRestoreInfo: () => invoke<LastRestoreInfo>('last_restore_info'),
  undoLastRestore: () => invoke<RestoreBackupOutcome>('undo_last_restore'),
  verifyBackup: (path: string) => invoke<BackupVerification>('verify_backup', { path }),
  previewBackup: (path: string) => invoke<BackupPreview>('preview_backup', { path }),
  deleteBackup: (path: string) => invoke<void>('delete_backup', { path }),
  openBackupsFolder: () => invoke<void>('open_backups_folder'),
  auditLog: () => invoke<AuditEntry[]>('audit_log'),
  clearAuditLog: () => invoke<void>('clear_audit_log'),
  exportAuditLog: () => invoke<string>('export_audit_log'),
  exportAuditCsv: () => invoke<string>('export_audit_csv'),
  exportSettings: () => invoke<string>('export_settings'),
  listSettingsExports: () => invoke<SettingsExportInfo[]>('list_settings_exports'),
  previewSettingsImport: (path: string) =>
    invoke<SettingsImportPreview>('preview_settings_import', { path }),
  applySettingsImport: (path: string) => invoke<number>('apply_settings_import', { path }),
  listPortableBundles: () => invoke<PortableBundleInfo[]>('list_portable_bundles'),
  exportPortableBundle: (passphrase: string) =>
    invoke<PortableBundleOutcome>('export_portable_bundle', { passphrase }),
  importPortableBundle: (path: string, passphrase: string | null, asPlaintext: boolean) =>
    invoke<RestoreBackupOutcome>('import_portable_bundle', { path, passphrase, asPlaintext }),
  importPortableBundleFrom: (path: string, passphrase: string | null, asPlaintext: boolean) =>
    invoke<RestoreBackupOutcome>('import_portable_bundle_from', { path, passphrase, asPlaintext }),
  portableScheduleStatus: () => invoke<PortableScheduleStatus>('portable_schedule_status'),
  setPortableSchedule: (enabled: boolean, keep: number, passphrase: string | null) =>
    invoke<PortableScheduleStatus>('set_portable_schedule', { enabled, keep, passphrase }),
  runPortableBundleNow: () => invoke<PortableBundleOutcome>('run_portable_bundle_now'),
  clearPortablePassphrase: () => invoke<PortableScheduleStatus>('clear_portable_passphrase'),
  openPortableFolder: () => invoke<string>('open_portable_folder'),
  verifyPortableBundle: (path: string) => invoke<PortableBundleVerification>('verify_portable_bundle', { path }),
  deletePortableBundle: (path: string) => invoke<void>('delete_portable_bundle', { path }),
  diagnostics: () => invoke<VaultDiagnostics>('diagnostics'),
  vacuumDatabase: () => invoke<VacuumOutcome>('vacuum_database'),
  exportCsv: () => invoke<string>('export_csv'),
  exportSnapshotsCsv: () => invoke<string>('export_snapshots_csv'),
  exportPinnedCsv: () => invoke<string>('export_pinned_csv'),
  exportSnapshotCsv: (snapshotId: number) =>
    invoke<string>('export_snapshot_csv', { snapshotId }),
  importBatches: () => invoke<ImportBatchRow[]>('import_batches'),
  importBatchCounts: (batchId: number) => invoke<ImportBatchCounts>('import_batch_counts', { batchId }),
  undoImportBatch: (batchId: number) => invoke<ImportBatchCounts>('undo_import_batch', { batchId }),
  openDataFolder: () => invoke<void>('open_data_folder'),
  openFolder: (path: string) => invoke<void>('open_folder', { path }),
  pickFolder: (title?: string) => invoke<string | null>('pick_folder', { title }),
  openUrl: (url: string) => invoke<void>('open_url', { url }),
  setEncryption: (enable: boolean) => invoke<boolean>('set_encryption', { enable }),
  exportJson: () => invoke<string>('export_json'),
  exportHtml: () => invoke<string>('export_html'),
  importSeed: () => invoke<{ itemsFound: number; itemsImported: number; batchId: number }>('import_seed'),
  exportOpenFolder: () => invoke<void>('export_open_folder'),
  detectProfiles: () => invoke<DetectedProfileInfo[]>('detect_profiles'),
  importSessionFile: (path: string, browser: string, profile: string) =>
    invoke<ImportOutcome>('import_session_file', { path, browser, profile }),
  importHistoryFile: (path: string, browser: string, profile: string) =>
    invoke<ImportOutcome>('import_history_file', { path, browser, profile }),
};
