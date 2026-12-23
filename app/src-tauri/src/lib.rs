//! TabVault desktop app: the tray host, the WebView UI, and every window the
//! user sees. All heavy work (parsing, retention, restore enqueues) happens in
//! `tv-core`; this module only wires it to the UI.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tauri::{Emitter, Manager};
use tv_core::db::{open_vault, query, write, Db};
use tv_core::model::{BrowserSnapshot, Settings, TabRecord};

pub struct AppState {
    /// `None` only while an encryption migration is in flight; every command
    /// surfaces a clear "busy" error in that brief window instead of crashing.
    pub db: Mutex<Option<Db>>,
    /// The pre-restore copy made by the most recent restore, so the user can
    /// undo it. In-memory only: it is cleared on restart and after an undo.
    pub last_restore: Mutex<Option<LastRestore>>,
}

#[derive(Debug, Clone)]
pub struct LastRestore {
    pub safety_backup: PathBuf,
    pub safety_key: PathBuf,
    pub restored_from: String,
    pub taken_ms: i64,
}

fn vault_path() -> Result<PathBuf, String> {
    if let Some(override_path) = std::env::var_os("TABVAULT_DB") {
        return Ok(PathBuf::from(override_path));
    }
    let appdata = std::env::var_os("APPDATA").ok_or_else(|| "APPDATA is not set".to_string())?;
    Ok(PathBuf::from(appdata).join("TabVault").join("tabvault.db"))
}

fn db<'a>(state: &'a tauri::State<'_, AppState>) -> Result<std::sync::MutexGuard<'a, Option<Db>>, String> {
    state.db.lock().map_err(|_| "database lock poisoned".to_string())
}

/// Borrow the vault, or fail fast if an encryption migration is in flight.
fn vault<'a>(guard: &'a std::sync::MutexGuard<'_, Option<Db>>) -> Result<&'a Db, String> {
    guard
        .as_ref()
        .ok_or_else(|| "vault is briefly unavailable while an encryption migration runs".to_string())
}

// ---------------------------------------------------------------------------
// Restore payload helpers
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RestoreMode {
    pub new_window: bool,
    pub skip_open: bool,
}

impl Default for RestoreMode {
    fn default() -> Self {
        Self {
            new_window: true,
            skip_open: false,
        }
    }
}

fn restore_payload_for_tabs(
    tabs: &[TabRecord],
    mode: RestoreMode,
) -> serde_json::Value {
    let entries: Vec<serde_json::Value> = tabs
        .iter()
        .enumerate()
        .map(|(i, t)| {
            serde_json::json!({
                "url": t.url,
                "pinned": t.pinned,
                "active": i == 0,
                "groupName": t.group_name,
                "groupColor": t.group_color,
            })
        })
        .collect();
    serde_json::json!({
        "tabs": entries,
        "newWindow": mode.new_window,
        "skipOpen": mode.skip_open,
    })
}

fn tab_from_closed_row(row: &query::ClosedTabRow) -> TabRecord {
    TabRecord {
        url: row.url.clone(),
        title: row.title.clone(),
        favicon: row.favicon.clone(),
        pinned: row.pinned,
        tab_index: 0,
        window_id: row.window_event_id.map(|id| id.to_string()).unwrap_or_default(),
        group_name: row.group_name.clone(),
        group_color: row.group_color.clone(),
        browser: row.browser.clone(),
        profile: row.profile.clone(),
        opened_ms: row.opened_ms,
        closed_ms: Some(row.closed_ms),
        last_active_ms: row.last_active_ms,
        active_ms: row.active_ms,
        visit_count: row.visit_count,
        part_of_closed_window: row.part_of_closed_window,
        incognito: false,
        source: tv_core::model::Source::Extension,
        confidence: tv_core::model::Confidence::High,
        browser_tab_id: None,
    }
}

/// Enqueues a restore job; returns the job id (also shown in the UI).
pub(crate) fn enqueue_restore(
    db: &Db,
    action: &str,
    payload: serde_json::Value,
) -> Result<i64, String> {
    write::enqueue_restore_request(db, action, &payload).map_err(|e| e.to_string())
}

/// Shared implementation for the tray item, the global hotkey and the UI
/// command: restore the most recent closed window (or do nothing when there
/// is none).
pub(crate) fn restore_last_closed_window_impl(db: &Db) -> Result<Option<i64>, String> {
    let conn = db.conn();
    let recent = query::list_closed_windows(conn, None, 1, 0).map_err(|e| e.to_string())?;
    let Some(window) = recent.into_iter().next() else {
        return Ok(None);
    };
    let tabs = query::closed_window_tabs(conn, window.id).map_err(|e| e.to_string())?;
    if tabs.is_empty() {
        return Ok(None);
    }
    let tab_records: Vec<TabRecord> = tabs.iter().map(tab_from_closed_row).collect();
    let payload = restore_payload_for_tabs(&tab_records, RestoreMode::default());
    enqueue_restore(db, "open_window", payload).map(Some)
}

// ---------------------------------------------------------------------------
// Tauri commands: dashboard and recently closed
// ---------------------------------------------------------------------------

#[tauri::command]
fn dashboard(state: tauri::State<'_, AppState>) -> Result<query::DashboardStats, String> {
    let guard = db(&state)?;
    let db = vault(&guard)?;
    query::dashboard_stats(db.conn()).map_err(|e| e.to_string())
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OverviewStats {
    pub today_snapshots: i64,
    pub today_closed_tabs: i64,
    pub today_closed_windows: i64,
    pub pending_restores: i64,
    pub total_snapshots: i64,
    pub total_closed_tabs: i64,
    pub audit_entries: Vec<AuditEntry>,
    pub last_extension_seen_ms: i64,
    pub encrypted: bool,
}

/// Compact local overview for the dashboard screen.
#[tauri::command]
fn overview(state: tauri::State<'_, AppState>) -> Result<OverviewStats, String> {
    let guard = db(&state)?;
    let db = vault(&guard)?;
    let conn = db.conn();
    let start = tv_core::time::local_day_start_ms(tv_core::time::now_ms());
    let today_snapshots: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM snapshots WHERE taken_ms >= ?1",
            [start],
            |r| r.get(0),
        )
        .unwrap_or(0);
    let today_closed_tabs: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM closed_tab_events WHERE closed_ms >= ?1",
            [start],
            |r| r.get(0),
        )
        .unwrap_or(0);
    let today_closed_windows: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM closed_window_events WHERE closed_ms >= ?1",
            [start],
            |r| r.get(0),
        )
        .unwrap_or(0);
    let pending_restores: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM restore_requests WHERE status IN ('pending', 'sent')",
            [],
            |r| r.get(0),
        )
        .unwrap_or(0);
    let total_snapshots: i64 = conn
        .query_row("SELECT COUNT(*) FROM snapshots", [], |r| r.get(0))
        .unwrap_or(0);
    let total_closed_tabs: i64 = conn
        .query_row("SELECT COUNT(*) FROM closed_tab_events", [], |r| r.get(0))
        .unwrap_or(0);
    let mut audit_entries: Vec<AuditEntry> = db.get_setting(AUDIT_LOG_KEY);
    audit_entries.truncate(5);
    Ok(OverviewStats {
        today_snapshots,
        today_closed_tabs,
        today_closed_windows,
        pending_restores,
        total_snapshots,
        total_closed_tabs,
        audit_entries,
        last_extension_seen_ms: db.get_setting::<i64>("last_extension_seen_ms"),
        encrypted: db.is_encrypted(),
    })
}

/// Asks the browser extension to take a snapshot on its next poll.
#[tauri::command]
fn snapshot_now(state: tauri::State<'_, AppState>) -> Result<i64, String> {
    let guard = db(&state)?;
    let db = vault(&guard)?;
    enqueue_restore(&db, "capture_now", serde_json::json!({}))
}

#[tauri::command]
fn browser_profiles(state: tauri::State<'_, AppState>) -> Result<Vec<query::BrowserProfileRow>, String> {
    let guard = db(&state)?;
    let db = vault(&guard)?;
    query::browser_profiles(db.conn()).map_err(|e| e.to_string())
}

#[tauri::command]
fn recently_closed(
    state: tauri::State<'_, AppState>,
    filter: query::ClosedTabFilter,
) -> Result<query::ClosedTabPage, String> {
    let guard = db(&state)?;
    let db = vault(&guard)?;
    query::list_closed_tabs(db.conn(), &filter).map_err(|e| e.to_string())
}

#[tauri::command]
fn import_batches(state: tauri::State<'_, AppState>) -> Result<Vec<query::ImportBatchRow>, String> {
    let guard = db(&state)?;
    let db = vault(&guard)?;
    query::list_import_batches(db.conn()).map_err(|e| e.to_string())
}

#[tauri::command]
fn import_batch_counts(
    state: tauri::State<'_, AppState>,
    batch_id: i64,
) -> Result<write::ImportBatchCounts, String> {
    let guard = db(&state)?;
    let db = vault(&guard)?;
    write::import_batch_counts(&db, batch_id).map_err(|e| e.to_string())
}

#[tauri::command]
fn undo_import_batch(
    state: tauri::State<'_, AppState>,
    batch_id: i64,
) -> Result<write::ImportBatchCounts, String> {
    let guard = db(&state)?;
    let db = vault(&guard)?;
    write::undo_import_batch(&db, batch_id).map_err(|e| e.to_string())
}

#[tauri::command]
fn activity_by_day(
    state: tauri::State<'_, AppState>,
    days: Option<u32>,
    browser: Option<String>,
) -> Result<Vec<query::DayActivity>, String> {
    let guard = db(&state)?;
    let db = vault(&guard)?;
    query::daily_activity(
        db.conn(),
        days.unwrap_or(30),
        tv_core::time::now_ms(),
        browser.as_deref(),
    )
    .map_err(|e| e.to_string())
}

#[tauri::command]
fn stat_browsers(state: tauri::State<'_, AppState>) -> Result<Vec<String>, String> {
    let guard = db(&state)?;
    let db = vault(&guard)?;
    query::stat_browsers(db.conn()).map_err(|e| e.to_string())
}

#[tauri::command]
fn snapshot_browsers(state: tauri::State<'_, AppState>) -> Result<Vec<String>, String> {
    let guard = db(&state)?;
    let db = vault(&guard)?;
    query::snapshot_browsers(db.conn()).map_err(|e| e.to_string())
}

#[tauri::command]
fn closed_windows(
    state: tauri::State<'_, AppState>,
    browser: Option<String>,
    limit: Option<u32>,
    offset: Option<u32>,
) -> Result<Vec<query::ClosedWindowRow>, String> {
    let guard = db(&state)?;
    let db = vault(&guard)?;
    query::list_closed_windows(
        db.conn(),
        browser.as_deref(),
        limit.unwrap_or(100),
        offset.unwrap_or(0),
    )
    .map_err(|e| e.to_string())
}

#[tauri::command]
fn closed_window_tabs(
    state: tauri::State<'_, AppState>,
    window_event_id: i64,
) -> Result<Vec<query::ClosedTabRow>, String> {
    let guard = db(&state)?;
    let db = vault(&guard)?;
    query::closed_window_tabs(db.conn(), window_event_id).map_err(|e| e.to_string())
}

// ---------------------------------------------------------------------------
// Restore commands
// ---------------------------------------------------------------------------

#[tauri::command]
fn restore_tabs(
    state: tauri::State<'_, AppState>,
    ids: Vec<i64>,
    mode: RestoreMode,
) -> Result<i64, String> {
    if ids.is_empty() {
        return Err("no tabs selected".to_string());
    }
    let guard = db(&state)?;
    let db = vault(&guard)?;
    let conn = db.conn();
    // One batched query (no per-id round trips), ordered so the restored
    // window keeps the tabs in visual order: by close time (oldest first)
    // then by original tab index.
    let placeholders = ids.iter().map(|_| "?").collect::<Vec<_>>().join(",");
    let sql = format!(
        "SELECT id, url, title, favicon, pinned, browser, profile, opened_ms,
                closed_ms, last_active_ms, active_ms, visit_count, group_name,
                group_color, window_event_id, source_batch_id
         FROM closed_tab_events
         WHERE id IN ({placeholders})
         ORDER BY closed_ms ASC, tab_index ASC, id ASC"
    );
    let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
    let tabs = stmt
        .query_map(rusqlite::params_from_iter(ids.iter()), |r| {
            let url: String = r.get(1)?;
            Ok(query::ClosedTabRow {
                id: r.get(0)?,
                title: r.get(2)?,
                favicon: r.get(3)?,
                domain: tv_core::url_util::registrable_domain(&url),
                url,
                pinned: r.get::<_, i64>(4)? != 0,
                browser: r.get(5)?,
                profile: r.get(6)?,
                opened_ms: r.get(7)?,
                closed_ms: r.get(8)?,
                last_active_ms: r.get(9)?,
                active_ms: r.get(10)?,
                visit_count: r.get(11)?,
                group_name: r.get(12)?,
                group_color: r.get(13)?,
                part_of_closed_window: false,
                source: "extension".to_string(),
                confidence: "high".to_string(),
                window_event_id: r.get(14)?,
                source_batch_id: r.get(15)?,
            })
        })
        .map_err(|e| e.to_string())?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|e| e.to_string())?;
    if tabs.is_empty() {
        return Err("none of the selected tabs could be found in the vault".to_string());
    }
    let tab_records: Vec<TabRecord> = tabs.iter().map(tab_from_closed_row).collect();
    let payload = restore_payload_for_tabs(&tab_records, mode);
    enqueue_restore(&db, "open_window", payload)
}

#[tauri::command]
fn restore_window(
    state: tauri::State<'_, AppState>,
    window_event_id: i64,
    mode: RestoreMode,
) -> Result<i64, String> {
    let guard = db(&state)?;
    let db = vault(&guard)?;
    let tabs = query::closed_window_tabs(db.conn(), window_event_id).map_err(|e| e.to_string())?;
    if tabs.is_empty() {
        return Err("that window has no recorded tabs".to_string());
    }
    let tab_records: Vec<TabRecord> = tabs.iter().map(tab_from_closed_row).collect();
    let payload = restore_payload_for_tabs(&tab_records, mode);
    enqueue_restore(&db, "open_window", payload)
}

#[tauri::command]
fn restore_snapshot(
    state: tauri::State<'_, AppState>,
    snapshot_id: i64,
    mode: RestoreMode,
) -> Result<i64, String> {
    let guard = db(&state)?;
    let db = vault(&guard)?;
    let snap = query::snapshot_detail(db.conn(), snapshot_id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "snapshot not found".to_string())?;
    let tabs: Vec<TabRecord> = snap
        .windows
        .iter()
        .flat_map(|w| w.tabs.iter().cloned())
        .collect();
    if tabs.is_empty() {
        return Err("that snapshot captured no tabs".to_string());
    }
    let payload = restore_payload_for_tabs(&tabs, mode);
    enqueue_restore(&db, "open_window", payload)
}

/// Restores only one captured window from a snapshot (into a new window).
#[tauri::command]
fn restore_snapshot_window(
    state: tauri::State<'_, AppState>,
    snapshot_id: i64,
    window_id: String,
    mode: RestoreMode,
) -> Result<i64, String> {
    let guard = db(&state)?;
    let db = vault(&guard)?;
    let snap = query::snapshot_detail(db.conn(), snapshot_id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "snapshot not found".to_string())?;
    let window = snap
        .windows
        .iter()
        .find(|w| w.window_id == window_id)
        .ok_or_else(|| "that window is not in the snapshot".to_string())?;
    if window.tabs.is_empty() {
        return Err("that window captured no tabs".to_string());
    }
    let payload = restore_payload_for_tabs(
        &window.tabs,
        RestoreMode {
            new_window: true,
            skip_open: mode.skip_open,
        },
    );
    enqueue_restore(&db, "open_window", payload)
}

/// Restores one tab from a snapshot (used by the snapshot comparison view).
#[tauri::command]
fn restore_snapshot_tab(
    state: tauri::State<'_, AppState>,
    snapshot_id: i64,
    window_id: String,
    tab_index: i64,
    mode: RestoreMode,
) -> Result<i64, String> {
    let guard = db(&state)?;
    let db = vault(&guard)?;
    let snap = query::snapshot_detail(db.conn(), snapshot_id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "snapshot not found".to_string())?;
    let tab = snap
        .windows
        .iter()
        .find(|w| w.window_id == window_id)
        .and_then(|w| w.tabs.iter().find(|t| t.tab_index == tab_index))
        .ok_or_else(|| "that tab is not in the snapshot".to_string())?;
    let payload = restore_payload_for_tabs(std::slice::from_ref(tab), mode);
    enqueue_restore(&db, "open_window", payload)
}

// ---------------------------------------------------------------------------
// Snapshot comparison
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ComparisonSide {
    pub id: i64,
    pub taken_ms: i64,
    pub browser: String,
    pub profile: String,
    pub tab_count: i64,
    pub window_count: i64,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ComparisonTab {
    pub snapshot_id: i64,
    pub window_id: String,
    pub tab_index: i64,
    pub url: String,
    pub title: String,
    pub favicon: Option<String>,
    pub pinned: bool,
    pub group_name: Option<String>,
    pub group_color: Option<String>,
}

impl ComparisonTab {
    fn from_tab(snapshot_id: i64, tab: &TabRecord) -> Self {
        Self {
            snapshot_id,
            window_id: tab.window_id.clone(),
            tab_index: tab.tab_index,
            url: tab.url.clone(),
            title: tab.title.clone(),
            favicon: tab.favicon.clone(),
            pinned: tab.pinned,
            group_name: tab.group_name.clone(),
            group_color: tab.group_color.clone(),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ComparisonField {
    pub field: String,
    pub before: String,
    pub after: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ComparisonChange {
    pub window_id: String,
    pub fields: Vec<String>,
    pub values: Vec<ComparisonField>,
    pub before: ComparisonTab,
    pub after: ComparisonTab,
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ComparisonWindow {
    pub window_id: String,
    pub window_added: bool,
    pub window_removed: bool,
    pub added: Vec<ComparisonTab>,
    pub removed: Vec<ComparisonTab>,
    pub changed: Vec<ComparisonChange>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SnapshotComparison {
    pub before: ComparisonSide,
    pub after: ComparisonSide,
    pub windows: Vec<ComparisonWindow>,
}

fn comparison_side(
    conn: &rusqlite::Connection,
    snapshot_id: i64,
) -> Result<ComparisonSide, String> {
    conn.query_row(
        "SELECT taken_ms, browser, profile, tab_count, window_count, reason
         FROM snapshots WHERE id = ?1",
        [snapshot_id],
        |r| {
            Ok(ComparisonSide {
                id: snapshot_id,
                taken_ms: r.get(0)?,
                browser: r.get(1)?,
                profile: r.get(2)?,
                tab_count: r.get(3)?,
                window_count: r.get(4)?,
                reason: r.get(5)?,
            })
        },
    )
    .map_err(|_| format!("snapshot {snapshot_id} not found"))
}

fn group_value(name: &Option<String>, color: &Option<String>) -> String {
    match name {
        Some(name) => match color {
            Some(color) => format!("{name} ({color})"),
            None => name.clone(),
        },
        None => "Ungrouped".into(),
    }
}

fn window_entry<'a>(
    map: &'a mut std::collections::BTreeMap<String, ComparisonWindow>,
    id: &str,
) -> &'a mut ComparisonWindow {
    map.entry(id.to_string())
        .or_insert_with(|| ComparisonWindow {
            window_id: id.to_string(),
            ..Default::default()
        })
}

/// Builds a full comparison grouped by window, shared by the UI command and
/// the report exporter.
fn build_comparison(
    conn: &rusqlite::Connection,
    before_id: i64,
    after_id: i64,
) -> Result<SnapshotComparison, String> {
    let before = comparison_side(conn, before_id)?;
    let after = comparison_side(conn, after_id)?;
    let before_detail = query::snapshot_detail(conn, before_id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "the before snapshot was not found".to_string())?;
    let after_detail = query::snapshot_detail(conn, after_id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "the after snapshot was not found".to_string())?;

    let diff = tv_core::snapshot::diff(&before_detail, &after_detail);
    let mut by_window: std::collections::BTreeMap<String, ComparisonWindow> =
        std::collections::BTreeMap::new();

    for id in &diff.windows_added {
        window_entry(&mut by_window, id).window_added = true;
    }
    for id in &diff.windows_removed {
        window_entry(&mut by_window, id).window_removed = true;
    }
    for tab in &diff.added {
        window_entry(&mut by_window, &tab.window_id)
            .added
            .push(ComparisonTab::from_tab(after_id, tab));
    }
    for tab in &diff.removed {
        window_entry(&mut by_window, &tab.window_id)
            .removed
            .push(ComparisonTab::from_tab(before_id, tab));
    }
    for change in &diff.changed {
        let mut values = Vec::with_capacity(change.fields.len());
        for field in &change.fields {
            let (before_value, after_value) = match *field {
                "url" => (change.before.url.clone(), change.after.url.clone()),
                "title" => (change.before.title.clone(), change.after.title.clone()),
                "pinned" => (
                    (if change.before.pinned { "pinned" } else { "not pinned" }).to_string(),
                    (if change.after.pinned { "pinned" } else { "not pinned" }).to_string(),
                ),
                "group" => (
                    group_value(&change.before.group_name, &change.before.group_color),
                    group_value(&change.after.group_name, &change.after.group_color),
                ),
                "index" => (
                    format!("position {}", change.before.tab_index),
                    format!("position {}", change.after.tab_index),
                ),
                other => (other.to_string(), other.to_string()),
            };
            values.push(ComparisonField {
                field: (*field).to_string(),
                before: before_value,
                after: after_value,
            });
        }
        window_entry(&mut by_window, &change.after.window_id)
            .changed
            .push(ComparisonChange {
                window_id: change.after.window_id.clone(),
                fields: change.fields.iter().map(|f| (*f).to_string()).collect(),
                values,
                before: ComparisonTab::from_tab(before_id, &change.before),
                after: ComparisonTab::from_tab(after_id, &change.after),
            });
    }

    Ok(SnapshotComparison {
        before,
        after,
        windows: by_window.into_values().collect(),
    })
}

/// Compares two snapshots using the same diff engine as live ingest, grouped
/// by window for the comparison view.
#[tauri::command]
fn compare_snapshots(
    state: tauri::State<'_, AppState>,
    before_id: i64,
    after_id: i64,
) -> Result<SnapshotComparison, String> {
    let guard = db(&state)?;
    let db = vault(&guard)?;
    build_comparison(db.conn(), before_id, after_id)
}

fn field_title(field: &str) -> &str {
    match field {
        "url" => "URL",
        "title" => "Title",
        "pinned" => "Pinned",
        "group" => "Group",
        "index" => "Order",
        other => other,
    }
}

fn fmt_local_ms(ms: i64) -> String {
    chrono::DateTime::<chrono::Utc>::from_timestamp_millis(ms)
        .map(|dt| {
            dt.with_timezone(&chrono::Local)
                .format("%Y-%m-%d %H:%M:%S")
                .to_string()
        })
        .unwrap_or_else(|| ms.to_string())
}

fn comparison_report_html(c: &SnapshotComparison, print_layout: bool) -> String {
    use std::fmt::Write;
    let (mut added, mut removed, mut changed) = (0usize, 0usize, 0usize);
    for w in &c.windows {
        added += w.added.len();
        removed += w.removed.len();
        changed += w.changed.len();
    }
    let mut html = String::new();
    html.push_str("<!DOCTYPE html>\n<html lang=\"en\"><head><meta charset=\"utf-8\">\n");
    html.push_str("<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n");
    html.push_str("<title>TabVault snapshot comparison</title>\n<style>");
    html.push_str(
        "body{font-family:Segoe UI,system-ui,-apple-system,sans-serif;margin:24px;line-height:1.45;color:#1f2328;background:#f6f8fa}h1{font-size:22px}h2{font-size:16px;margin:0 0 8px}h3{font-size:13px;margin:12px 0 4px}.card{background:#fff;border:1px solid #d0d7de;border-radius:10px;padding:16px;margin:0 0 14px}.muted{color:#59636e;font-size:12px}.badge{display:inline-block;padding:1px 8px;border-radius:999px;font-size:11px;border:1px solid #d0d7de;margin-right:4px}.added{color:#1a7f37;border-color:#1a7f37}.removed{color:#cf222e;border-color:#cf222e}.changed{color:#9a6700;border-color:#9a6700}table{border-collapse:collapse;width:100%;margin:8px 0}th,td{border:1px solid #d0d7de;padding:5px 8px;text-align:left;vertical-align:top;font-size:12px}th{background:#f6f8fa}ul{margin:6px 0;padding-left:20px}.tab{margin:4px 0}.tab small{color:#59636e;display:block;word-break:break-all}.print-note{font-weight:600;color:#9a6700}@media print{body{margin:0;background:#fff;color:#000}.card{border-color:#999;break-inside:avoid;page-break-inside:avoid;box-shadow:none}.no-print{display:none}}",
    );
    html.push_str("</style></head><body>\n");
    html.push_str("<h1>TabVault snapshot comparison</h1>\n");
    if print_layout {
        html.push_str("<p class=\"print-note\">Print layout — the browser print dialog opens automatically when this file opens.</p>\n");
    }
    html.push_str("<p class=\"muted\">Generated locally by TabVault — no data left this machine.</p>\n");
    html.push_str("<div class=\"card\"><h2>Summary</h2><table><tr><th></th><th>Before</th><th>After</th></tr>");
    let _ = write!(
        html,
        "<tr><td>Captured</td><td>{}</td><td>{}</td></tr>",
        html_escape(&fmt_local_ms(c.before.taken_ms)),
        html_escape(&fmt_local_ms(c.after.taken_ms))
    );
    let _ = write!(
        html,
        "<tr><td>Browser / profile</td><td>{} / {}</td><td>{} / {}</td></tr>",
        html_escape(&c.before.browser),
        html_escape(&c.before.profile),
        html_escape(&c.after.browser),
        html_escape(&c.after.profile)
    );
    let _ = write!(
        html,
        "<tr><td>Contents</td><td>{} tabs / {} windows</td><td>{} tabs / {} windows</td></tr>",
        c.before.tab_count, c.before.window_count, c.after.tab_count, c.after.window_count
    );
    let _ = write!(
        html,
        "<tr><td>Reason</td><td>{}</td><td>{}</td></tr></table>",
        html_escape(&c.before.reason),
        html_escape(&c.after.reason)
    );
    let _ = writeln!(
        html,
        "<p><span class=\"badge added\">+{} added</span> <span class=\"badge removed\">-{} removed</span> <span class=\"badge changed\">~{} changed</span> across {} affected window(s)</p></div>",
        added, removed, changed, c.windows.len()
    );
    if c.windows.is_empty() {
        html.push_str("<div class=\"card\"><h2>No differences</h2><p>Both snapshots contain the same tabs, titles, pins, groups and order.</p></div>\n");
    }
    for w in &c.windows {
        html.push_str("<div class=\"card\">");
        let _ = write!(html, "<h2>Window #{}", html_escape(&w.window_id));
        if w.window_added {
            html.push_str(" <span class=\"badge added\">window added</span>");
        }
        if w.window_removed {
            html.push_str(" <span class=\"badge removed\">window removed</span>");
        }
        html.push_str("</h2>");
        let _ = write!(
            html,
            "<p class=\"muted\">{} added · {} removed · {} changed</p>",
            w.added.len(),
            w.removed.len(),
            w.changed.len()
        );
        if !w.added.is_empty() {
            html.push_str("<h3>Added in the later snapshot</h3><ul>");
            for tab in &w.added {
                let title = if tab.title.is_empty() { &tab.url } else { &tab.title };
                let _ = write!(
                    html,
                    "<li class=\"tab\">{}<small>{}</small></li>",
                    html_escape(title),
                    html_escape(&tab.url)
                );
            }
            html.push_str("</ul>");
        }
        if !w.removed.is_empty() {
            html.push_str("<h3>Removed in the later snapshot</h3><ul>");
            for tab in &w.removed {
                let title = if tab.title.is_empty() { &tab.url } else { &tab.title };
                let _ = write!(
                    html,
                    "<li class=\"tab\">{}<small>{}</small></li>",
                    html_escape(title),
                    html_escape(&tab.url)
                );
            }
            html.push_str("</ul>");
        }
        if !w.changed.is_empty() {
            html.push_str("<h3>Changed</h3>");
            for change in &w.changed {
                html.push_str("<table><tr><th>Field</th><th>Before</th><th>After</th></tr>");
                for value in &change.values {
                    let _ = write!(
                        html,
                        "<tr><td>{}</td><td>{}</td><td>{}</td></tr>",
                        html_escape(field_title(&value.field)),
                        html_escape(&value.before),
                        html_escape(&value.after)
                    );
                }
                html.push_str("</table>");
                let _ = write!(
                    html,
                    "<p class=\"muted\">Before snapshot #{} · After snapshot #{}<br>Before URL: {}<br>After URL: {}</p>",
                    change.before.snapshot_id,
                    change.after.snapshot_id,
                    html_escape(&change.before.url),
                    html_escape(&change.after.url)
                );
            }
        }
        html.push_str("</div>\n");
    }
    if print_layout {
        html.push_str("<script>window.addEventListener('load',function(){window.print();});</script>\n");
    }
    html.push_str("</body></html>\n");
    html
}

fn comparison_csv(c: &SnapshotComparison) -> String {
    let mut out = String::from(
        "result,windowId,beforeSnapshotId,beforeCapturedMs,beforeBrowser,beforeProfile,afterSnapshotId,afterCapturedMs,afterBrowser,afterProfile,tabIndex,url,title,pinned,groupName,field,beforeValue,afterValue\n",
    );
    let before_ms = c.before.taken_ms.to_string();
    let after_ms = c.after.taken_ms.to_string();
    let before_id = c.before.id.to_string();
    let after_id = c.after.id.to_string();
    let emit = |out: &mut String,
                result: &str,
                window_id: &str,
                tab_index: &str,
                url: &str,
                title: &str,
                pinned: &str,
                group: &str,
                field: &str,
                before_value: &str,
                after_value: &str| {
        let fields = [
            csv_field(result),
            csv_field(window_id),
            before_id.clone(),
            before_ms.clone(),
            csv_field(&c.before.browser),
            csv_field(&c.before.profile),
            after_id.clone(),
            after_ms.clone(),
            csv_field(&c.after.browser),
            csv_field(&c.after.profile),
            csv_field(tab_index),
            csv_field(url),
            csv_field(title),
            csv_field(pinned),
            csv_field(group),
            csv_field(field),
            csv_field(before_value),
            csv_field(after_value),
        ];
        out.push_str(&fields.join(","));
        out.push('\n');
    };
    for w in &c.windows {
        if w.window_added {
            emit(out, "window_added", &w.window_id, "", "", "", "", "", "", "", "");
        }
        if w.window_removed {
            emit(out, "window_removed", &w.window_id, "", "", "", "", "", "", "", "");
        }
        for tab in &w.added {
            emit(
                out,
                "added",
                &w.window_id,
                &tab.tab_index.to_string(),
                &tab.url,
                &tab.title,
                if tab.pinned { "true" } else { "false" },
                tab.group_name.as_deref().unwrap_or(""),
                "",
                "",
                "",
            );
        }
        for tab in &w.removed {
            emit(
                out,
                "removed",
                &w.window_id,
                &tab.tab_index.to_string(),
                &tab.url,
                &tab.title,
                if tab.pinned { "true" } else { "false" },
                tab.group_name.as_deref().unwrap_or(""),
                "",
                "",
                "",
            );
        }
        for change in &w.changed {
            for value in &change.values {
                emit(
                    out,
                    "changed",
                    &w.window_id,
                    &change.after.tab_index.to_string(),
                    &change.after.url,
                    &change.after.title,
                    if change.after.pinned { "true" } else { "false" },
                    change.after.group_name.as_deref().unwrap_or(""),
                    &value.field,
                    &value.before,
                    &value.after,
                );
            }
        }
    }
    out
}

/// Writes the comparison as a standalone HTML or JSON report into exports/.
#[tauri::command]
fn export_comparison(
    state: tauri::State<'_, AppState>,
    before_id: i64,
    after_id: i64,
    format: String,
) -> Result<String, String> {
    let guard = db(&state)?;
    let db = vault(&guard)?;
    let comparison = build_comparison(db.conn(), before_id, after_id)?;
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
    let fmt = format.trim().to_ascii_lowercase();
    match fmt.as_str() {
        "json" => {
            let path = exports_dir()?.join(format!("tabvault-compare-{stamp}.json"));
            let body = serde_json::to_vec_pretty(&comparison).map_err(|e| e.to_string())?;
            std::fs::write(&path, body).map_err(|e| e.to_string())?;
            Ok(path.display().to_string())
        }
        "html" | "htm" => {
            let path = exports_dir()?.join(format!("tabvault-compare-{stamp}.html"));
            std::fs::write(&path, comparison_report_html(&comparison, false))
                .map_err(|e| e.to_string())?;
            Ok(path.display().to_string())
        }
        "print" => {
            let path = exports_dir()?.join(format!("tabvault-compare-{stamp}-print.html"));
            std::fs::write(&path, comparison_report_html(&comparison, true))
                .map_err(|e| e.to_string())?;
            Ok(path.display().to_string())
        }
        "csv" => {
            let path = exports_dir()?.join(format!("tabvault-compare-{stamp}.csv"));
            std::fs::write(&path, comparison_csv(&comparison)).map_err(|e| e.to_string())?;
            Ok(path.display().to_string())
        }
        other => Err(format!("unsupported report format '{other}' — use html, print, csv or json")),
    }
}

#[tauri::command]
fn restore_last_closed_window(state: tauri::State<'_, AppState>) -> Result<Option<i64>, String> {
    let guard = db(&state)?;
    let db = vault(&guard)?;
    restore_last_closed_window_impl(&db)
}

#[tauri::command]
fn recent_restore_requests(
    state: tauri::State<'_, AppState>,
) -> Result<Vec<(i64, String, String, String, Option<i64>)>, String> {
    let guard = db(&state)?;
    let db = vault(&guard)?;
    write::recent_restore_requests(&db, 50).map_err(|e| e.to_string())
}

// ---------------------------------------------------------------------------
// Timeline
// ---------------------------------------------------------------------------

#[tauri::command]
fn timeline(
    state: tauri::State<'_, AppState>,
    from: Option<i64>,
    to: Option<i64>,
    browser: Option<String>,
    limit: Option<u32>,
    offset: Option<u32>,
) -> Result<Vec<query::SnapshotRow>, String> {
    let guard = db(&state)?;
    let db = vault(&guard)?;
    query::list_snapshots(
        db.conn(),
        from,
        to,
        browser.as_deref(),
        limit.unwrap_or(200),
        offset.unwrap_or(0),
    )
    .map_err(|e| e.to_string())
}

#[tauri::command]
fn snapshot_detail(
    state: tauri::State<'_, AppState>,
    snapshot_id: i64,
) -> Result<Option<BrowserSnapshot>, String> {
    let guard = db(&state)?;
    let db = vault(&guard)?;
    query::snapshot_detail(db.conn(), snapshot_id).map_err(|e| e.to_string())
}

#[tauri::command]
fn search_snapshots(
    state: tauri::State<'_, AppState>,
    query: String,
    limit: Option<u32>,
) -> Result<Vec<query::SnapshotTabHit>, String> {
    let guard = db(&state)?;
    let db = vault(&guard)?;
    query::search_snapshots(db.conn(), &query, limit.unwrap_or(200)).map_err(|e| e.to_string())
}

/// Compact change counts for one Timeline row versus its predecessor.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TimelineChange {
    pub snapshot_id: i64,
    pub previous_snapshot_id: i64,
    pub added: i64,
    pub removed: i64,
    pub changed: i64,
}

/// Computes +N/-M change counts for the snapshots the Timeline is showing.
///
/// Each snapshot is compared with its immediate predecessor for the same
/// browser/profile using the existing snapshot diff engine. A snapshot with no
/// predecessor has no entry (so the UI shows no badge or compare action).
#[tauri::command]
fn timeline_changes(
    state: tauri::State<'_, AppState>,
    snapshot_ids: Vec<i64>,
) -> Result<Vec<TimelineChange>, String> {
    let guard = db(&state)?;
    let db = vault(&guard)?;
    if snapshot_ids.is_empty() {
        return Ok(Vec::new());
    }
    let ids: Vec<i64> = snapshot_ids.into_iter().take(10_000).collect();
    let placeholders = ids.iter().map(|_| "?").collect::<Vec<_>>().join(",");
    let sql = format!(
        "SELECT id, taken_ms, browser, profile
         FROM snapshots WHERE id IN ({placeholders})"
    );
    let rows = {
        let mut stmt = db.conn().prepare(&sql).map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(rusqlite::params_from_iter(ids.iter()), |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                ))
            })
            .map_err(|e| e.to_string())?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(|e| e.to_string())?;
        rows
    };

    let mut groups: std::collections::BTreeMap<(String, String), Vec<(i64, i64)>> =
        std::collections::BTreeMap::new();
    for (id, taken_ms, browser, profile) in rows {
        groups
            .entry((browser, profile))
            .or_default()
            .push((id, taken_ms));
    }

    let load_detail = |id: i64| -> Result<BrowserSnapshot, String> {
        query::snapshot_detail(db.conn(), id)
            .map_err(|e| e.to_string())?
            .ok_or_else(|| format!("snapshot {id} could not be loaded"))
    };

    let mut out = Vec::new();
    for ((browser, profile), mut snaps) in groups {
        snaps.sort_by_key(|&(id, taken_ms)| (taken_ms, id));
        let mut last_id: Option<i64> = None;
        let mut last_detail: Option<BrowserSnapshot> = None;
        for (id, taken_ms) in snaps {
            let current = load_detail(id)?;
            let predecessor: Option<i64> = db
                .conn()
                .query_row(
                    "SELECT id FROM snapshots
                     WHERE browser = ?1 AND profile = ?2
                       AND (taken_ms < ?3 OR (taken_ms = ?3 AND id < ?4))
                     ORDER BY taken_ms DESC, id DESC LIMIT 1",
                    rusqlite::params![browser, profile, taken_ms, id],
                    |r| r.get(0),
                )
                .ok();
            if let Some(prev_id) = predecessor {
                if last_id == Some(prev_id) {
                    if let Some(prev) = last_detail.as_ref() {
                        let diff = tv_core::snapshot::diff(prev, &current);
                        out.push(TimelineChange {
                            snapshot_id: id,
                            previous_snapshot_id: prev_id,
                            added: diff.added.len() as i64,
                            removed: diff.removed.len() as i64,
                            changed: diff.changed.len() as i64,
                        });
                    }
                } else {
                    let prev = load_detail(prev_id)?;
                    let diff = tv_core::snapshot::diff(&prev, &current);
                    out.push(TimelineChange {
                        snapshot_id: id,
                        previous_snapshot_id: prev_id,
                        added: diff.added.len() as i64,
                        removed: diff.removed.len() as i64,
                        changed: diff.changed.len() as i64,
                    });
                }
            }
            last_id = Some(id);
            last_detail = Some(current);
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// Most used, pinned vault, search
// ---------------------------------------------------------------------------

#[tauri::command]
fn top_sites(
    state: tauri::State<'_, AppState>,
    window: String,
    metric: String,
    limit: Option<u32>,
    browser: Option<String>,
) -> Result<Vec<query::SiteStatRow>, String> {
    let guard = db(&state)?;
    let db = vault(&guard)?;
    query::top_sites(
        db.conn(),
        &window,
        &metric,
        limit.unwrap_or(50),
        browser.as_deref(),
    )
    .map_err(|e| e.to_string())
}

#[tauri::command]
fn pinned_vault(
    state: tauri::State<'_, AppState>,
    browser: Option<String>,
) -> Result<Vec<query::PinnedSiteRow>, String> {
    let guard = db(&state)?;
    let db = vault(&guard)?;
    query::list_pinned_sites(db.conn(), browser.as_deref()).map_err(|e| e.to_string())
}

/// Shared implementation for re-pinning pinned sites (tray + command).
///
/// `scope`: `"current"` restores only sites pinned in your last capture —
/// the "bring back my pins" moment. `"all"` restores everything the vault
/// has ever seen pinned, ignoring whether it is currently open. Sites whose
/// group is known recreate that group with the original name and color.
pub(crate) fn repin_impl(db: &Db, mode: RestoreMode, scope: &str) -> Result<i64, String> {
    let sites = query::list_pinned_sites(db.conn(), None).map_err(|e| e.to_string())?;
    let chosen: Vec<&query::PinnedSiteRow> = match scope {
        "all" => sites.iter().collect(),
        // Default: what is actually pinned right now.
        _ => {
            let current: Vec<&query::PinnedSiteRow> =
                sites.iter().filter(|s| s.currently_pinned).collect();
            if current.is_empty() {
                return Err(
                    "no sites are currently pinned in your browsers — \
                     use 'Re-pin everything ever pinned' to restore from history"
                        .to_string(),
                );
            }
            current
        }
    };
    if chosen.is_empty() {
        return Err("nothing pinned yet — pin something in your browser first".to_string());
    }
    let payload = serde_json::json!({
        "tabs": chosen.iter().enumerate().map(|(i, s)| serde_json::json!({
            "url": s.url,
            "pinned": true,
            "active": i == 0,
            "groupName": s.group_name,
            "groupColor": s.group_color,
        })).collect::<Vec<_>>(),
        "newWindow": mode.new_window,
        "skipOpen": mode.skip_open,
    });
    enqueue_restore(db, "repin_all", payload)
}

#[tauri::command]
fn repin_all(
    state: tauri::State<'_, AppState>,
    mode: RestoreMode,
    scope: Option<String>,
) -> Result<i64, String> {
    let guard = db(&state)?;
    let db = vault(&guard)?;
    repin_impl(&db, mode, scope.as_deref().unwrap_or("current"))
}

#[tauri::command]
fn restore_pinned_site(
    state: tauri::State<'_, AppState>,
    id: i64,
    mode: RestoreMode,
) -> Result<i64, String> {
    let guard = db(&state)?;
    let db = vault(&guard)?;
    let sites = query::list_pinned_sites(db.conn(), None).map_err(|e| e.to_string())?;
    let site = sites
        .iter()
        .find(|s| s.id == id)
        .ok_or_else(|| "that pinned site is not in the vault".to_string())?;
    let payload = serde_json::json!({
        "tabs": [serde_json::json!({
            "url": site.url,
            "pinned": true,
            "active": true,
            "groupName": site.group_name,
            "groupColor": site.group_color,
        })],
        "newWindow": mode.new_window,
        "skipOpen": mode.skip_open,
    });
    enqueue_restore(&db, "open_window", payload)
}

/// Restores several pinned sites in one request, keeping their pin state and
/// original groups, using the same restore mode as a single-site restore.
#[tauri::command]
fn restore_pinned_sites(
    state: tauri::State<'_, AppState>,
    ids: Vec<i64>,
    mode: RestoreMode,
) -> Result<i64, String> {
    if ids.is_empty() {
        return Err("no pinned sites selected".to_string());
    }
    let guard = db(&state)?;
    let db = vault(&guard)?;
    let sites = query::list_pinned_sites(db.conn(), None).map_err(|e| e.to_string())?;
    let chosen: Vec<&query::PinnedSiteRow> = sites.iter().filter(|s| ids.contains(&s.id)).collect();
    if chosen.is_empty() {
        return Err("none of the selected pinned sites could be found".to_string());
    }
    let payload = serde_json::json!({
        "tabs": chosen.iter().enumerate().map(|(i, s)| serde_json::json!({
            "url": s.url,
            "pinned": true,
            "active": i == 0,
            "groupName": s.group_name,
            "groupColor": s.group_color,
        })).collect::<Vec<_>>(),
        "newWindow": mode.new_window,
        "skipOpen": mode.skip_open,
    });
    enqueue_restore(&db, "repin_all", payload)
}

#[tauri::command]
fn global_search(
    state: tauri::State<'_, AppState>,
    query: String,
    limit: Option<u32>,
) -> Result<Vec<query::SearchHit>, String> {
    let guard = db(&state)?;
    let db = vault(&guard)?;
    query::global_search(db.conn(), &query, limit.unwrap_or(30)).map_err(|e| e.to_string())
}

// ---------------------------------------------------------------------------
// Settings and recording controls
// ---------------------------------------------------------------------------

#[tauri::command]
fn settings_get(state: tauri::State<'_, AppState>) -> Result<Settings, String> {
    let guard = db(&state)?;
    let db = vault(&guard)?;
    Ok(db.settings())
}

/// Registers (or unregisters) TabVault to start with Windows via the HKCU
/// Run key, using the Win32 registry API directly — no child process.
#[cfg(windows)]
fn set_autostart_impl(enable: bool) {
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::*;

    let subkey: Vec<u16> = r"Software\Microsoft\Windows\CurrentVersion\Run"
        .encode_utf16()
        .chain(Some(0))
        .collect();
    let value_name: Vec<u16> = "TabVault".encode_utf16().chain(Some(0)).collect();
    let exe = match std::env::current_exe() {
        Ok(p) => p,
        Err(_) => return,
    };
    let value: Vec<u16> = format!("\"{}\" --minimized", exe.display())
        .encode_utf16()
        .chain(Some(0))
        .collect();

    unsafe {
        let mut key: HKEY = std::ptr::null_mut();
        let status = RegCreateKeyExW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            0,
            std::ptr::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            std::ptr::null(),
            &mut key,
            std::ptr::null_mut(),
        );
        if status != ERROR_SUCCESS {
            eprintln!("[tabvault] autostart: RegCreateKeyExW failed ({status})");
            return;
        }
        if enable {
            // WCHAR count, not byte count, is what REG_SZ expects to be doubled.
            let bytes = (value.len() * 2) as u32;
            let status = RegSetValueExW(
                key,
                value_name.as_ptr(),
                0,
                REG_SZ,
                value.as_ptr() as *const u8,
                bytes,
            );
            if status != ERROR_SUCCESS {
                eprintln!("[tabvault] autostart: RegSetValueExW failed ({status})");
            }
        } else {
            let status = RegDeleteValueW(key, value_name.as_ptr());
            if status != ERROR_SUCCESS && status != 2 {
                eprintln!("[tabvault] autostart: RegDeleteValueW failed ({status})");
            }
        }
        RegCloseKey(key);
    }
}

#[cfg(not(windows))]
fn set_autostart_impl(_enable: bool) {}

/// Keeps the tray menu's pause item in sync when the setting is changed from
/// the UI (the tray handler updates it itself for tray clicks).
pub(crate) fn sync_tray_pause_menu(app: &tauri::AppHandle, paused: bool) {
    if let Some(menu) = app.menu() {
        if let Some(item) = menu.get("pause") {
            if let Some(item) = item.as_menuitem() {
                let _ = item.set_text(if paused {
                    "Resume Recording"
                } else {
                    "Pause Recording"
                });
            }
        }
    }
}

#[tauri::command]
fn settings_set(
    state: tauri::State<'_, AppState>,
    app: tauri::AppHandle,
    settings: Settings,
) -> Result<(), String> {
    let guard = db(&state)?;
    let db = vault(&guard)?;
    db.set_settings(&settings).map_err(|e| e.to_string())?;
    // Best-effort: keep the Windows Run key and tray label in sync with the toggles.
    set_autostart_impl(settings.start_with_windows);
    sync_tray_pause_menu(&app, settings.recording_paused);
    Ok(())
}

/// Returns every setting to its default value without touching the vault
/// database, backups or any stored history.
#[tauri::command]
fn settings_reset(
    state: tauri::State<'_, AppState>,
    app: tauri::AppHandle,
) -> Result<Settings, String> {
    let guard = db(&state)?;
    let db = vault(&guard)?;
    let mut defaults = Settings::default();
    defaults.sanitize();
    db.set_settings(&defaults).map_err(|e| e.to_string())?;
    set_autostart_impl(defaults.start_with_windows);
    sync_tray_pause_menu(&app, defaults.recording_paused);
    Ok(defaults)
}

#[tauri::command]
fn pause_toggle(
    state: tauri::State<'_, AppState>,
    app: tauri::AppHandle,
) -> Result<bool, String> {
    let guard = db(&state)?;
    let db = vault(&guard)?;
    let mut settings = db.settings();
    settings.recording_paused = !settings.recording_paused;
    db.set_settings(&settings).map_err(|e| e.to_string())?;
    sync_tray_pause_menu(&app, settings.recording_paused);
    Ok(settings.recording_paused)
}

#[tauri::command]
fn add_sensitive_exclusions(state: tauri::State<'_, AppState>) -> Result<Vec<String>, String> {
    let guard = db(&state)?;
    let db = vault(&guard)?;
    let mut settings = db.settings();
    let mut seen = std::collections::BTreeSet::new();
    let mut merged: Vec<String> = Vec::new();
    for entry in settings
        .exclusions
        .iter()
        .map(|e| e.trim().to_ascii_lowercase())
        .filter(|e| !e.is_empty())
    {
        if seen.insert(entry.clone()) {
            merged.push(entry);
        }
    }
    for pattern in tv_core::url_util::SENSITIVE_HOST_PATTERNS {
        let entry = pattern.to_ascii_lowercase();
        if seen.insert(entry.clone()) {
            merged.push(entry);
        }
    }
    settings.exclusions = merged;
    db.set_settings(&settings).map_err(|e| e.to_string())?;
    Ok(settings.exclusions)
}

#[tauri::command]
fn retention_run(state: tauri::State<'_, AppState>) -> Result<std::collections::BTreeMap<String, usize>, String> {
    let guard = db(&state)?;
    let db = vault(&guard)?;
    write::apply_retention(&db, tv_core::time::now_ms()).map_err(|e| e.to_string())
}

#[tauri::command]
fn retention_preview(state: tauri::State<'_, AppState>) -> Result<(usize, usize, usize, usize), String> {
    let guard = db(&state)?;
    let db = vault(&guard)?;
    write::preview_retention(&db, tv_core::time::now_ms()).map_err(|e| e.to_string())
}

/// Keeps only the newest `keep` `tabvault-*` backups in `dir`.
fn prune_backups(dir: &Path, keep: usize) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<_> = entries
        .filter_map(|e| e.ok())
        .filter(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            // Ignore SQLite sidecars and the pre-migration insurance copies
            // when rotating daily backups.
            name.starts_with("tabvault-")
                && !name.contains("pre-migration")
                && !name.ends_with("-wal")
                && !name.ends_with("-shm")
        })
        .collect();
    files.sort_by_key(|e| {
        e.metadata()
            .and_then(|m| m.modified())
            .unwrap_or(std::time::SystemTime::UNIX_EPOCH)
    });
    while files.len() > keep.max(1) {
        if let Some(oldest) = files.first() {
            let _ = std::fs::remove_file(oldest.path());
            files.remove(0);
        } else {
            break;
        }
    }
}

#[tauri::command]
fn backup_now(state: tauri::State<'_, AppState>) -> Result<String, String> {
    let guard = db(&state)?;
    let db = vault(&guard)?;
    let dir = vault_path()?
        .parent()
        .map(|p| p.join("backups"))
        .ok_or_else(|| "vault path has no parent".to_string())?;
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
    let dest = dir.join(format!("tabvault-{stamp}.db"));
    let path = write::backup_database(&db, &dest).map_err(|e| e.to_string())?;
    let _ = db.set_setting("last_backup_ms", &tv_core::time::now_ms());
    prune_backups(&dir, db.settings().backup_keep as usize);
    Ok(path.display().to_string())
}

/// Opens a URL in the user's default browser via ShellExecuteW (no child
/// process spawned, unlike `cmd /c start`).
#[cfg(windows)]
fn shell_open(target: &str) -> Result<(), String> {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    let wide: Vec<u16> = target.encode_utf16().chain(Some(0)).collect();
    let verb: Vec<u16> = "open".encode_utf16().chain(Some(0)).collect();
    let action = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            wide.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    if (action as usize) <= 32 {
        return Err(format!("ShellExecuteW failed (code {})", action as usize));
    }
    Ok(())
}

#[cfg(not(windows))]
fn shell_open(_target: &str) -> Result<(), String> {
    Err("opening URLs is only supported on Windows".to_string())
}

#[tauri::command]
fn open_url(url: String) -> Result<(), String> {
    // Opens the URL in the user's default browser.
    shell_open(&url)
}

#[tauri::command]
fn open_data_folder() -> Result<(), String> {
    let dir = vault_path()?.parent().map(|p| p.to_path_buf()).ok_or_else(|| "vault path has no parent".to_string())?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    shell_open(&dir.display().to_string())
}

/// Opens any existing folder in File Explorer (used by Recover for a
/// detected browser profile folder).
#[tauri::command]
fn open_folder(path: String) -> Result<(), String> {
    let target = PathBuf::from(&path);
    if !target.is_dir() {
        return Err("that folder no longer exists".to_string());
    }
    let canonical = target.canonicalize().unwrap_or(target);
    shell_open(&canonical.display().to_string())
}

#[cfg(windows)]
fn pick_folder_impl(title: &str) -> Result<Option<String>, String> {
    use windows_sys::Win32::System::Com::{
        CoInitializeEx, CoTaskMemFree, CoUninitialize, COINIT_APARTMENTTHREADED,
        COINIT_DISABLE_OLE1DDE,
    };
    use windows_sys::Win32::UI::Shell::{
        SHBrowseForFolderW, SHGetPathFromIDListW, BIF_EDITBOX, BIF_NEWDIALOGSTYLE,
        BIF_RETURNONLYFSDIRS, BROWSEINFOW,
    };
    unsafe {
        let hr = CoInitializeEx(
            std::ptr::null(),
            (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32,
        );
        let com_initialized = hr >= 0;
        let result = (|| -> Result<Option<String>, String> {
            let title_wide: Vec<u16> = title.encode_utf16().chain(Some(0)).collect();
            let mut display = [0u16; 260];
            let mut bi: BROWSEINFOW = std::mem::zeroed();
            bi.hwndOwner = std::ptr::null_mut();
            bi.pidlRoot = std::ptr::null_mut();
            bi.pszDisplayName = display.as_mut_ptr();
            bi.lpszTitle = title_wide.as_ptr();
            bi.ulFlags = BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE | BIF_EDITBOX;
            let pidl = SHBrowseForFolderW(&bi);
            if pidl.is_null() {
                return Ok(None);
            }
            let mut path = [0u16; 260];
            let ok = SHGetPathFromIDListW(pidl, path.as_mut_ptr());
            CoTaskMemFree(pidl as *const std::ffi::c_void);
            if ok == 0 {
                return Err("the selected folder could not be resolved".to_string());
            }
            let len = path.iter().position(|&c| c == 0).unwrap_or(path.len());
            Ok(Some(String::from_utf16_lossy(&path[..len])))
        })();
        if com_initialized {
            CoUninitialize();
        }
        result
    }
}

#[cfg(not(windows))]
fn pick_folder_impl(_title: &str) -> Result<Option<String>, String> {
    Err("the folder picker is only supported on Windows".to_string())
}

/// Opens the native Windows folder picker; returns `None` when cancelled.
#[tauri::command]
fn pick_folder(title: Option<String>) -> Result<Option<String>, String> {
    let title = title.unwrap_or_else(|| "Choose a folder".to_string());
    pick_folder_impl(&title)
}

fn exports_dir() -> Result<PathBuf, String> {
    let dir = vault_path()?
        .parent()
        .map(|p| p.join("exports"))
        .ok_or_else(|| "vault path has no parent".to_string())?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

#[tauri::command]
fn export_json(state: tauri::State<'_, AppState>) -> Result<String, String> {
    let guard = db(&state)?;
    let db = vault(&guard)?;
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
    let path = exports_dir()?.join(format!("tabvault-export-{stamp}.json"));
    let mut stmt = db
        .conn()
        .prepare(
            "SELECT url, title, favicon, pinned, tab_index, browser, profile, opened_ms,
                    closed_ms, group_name, group_color, active_ms, visit_count, source,
                    confidence, window_event_id
             FROM closed_tab_events ORDER BY closed_ms DESC",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |r| {
            let url: String = r.get(0)?;
            Ok(serde_json::json!({
                "url": url,
                "title": r.get::<_, String>(1)?,
                "favicon": r.get::<_, Option<String>>(2)?,
                "pinned": r.get::<_, i64>(3)? != 0,
                "tabIndex": r.get::<_, i64>(4)?,
                "browser": r.get::<_, String>(5)?,
                "profile": r.get::<_, String>(6)?,
                "openedMs": r.get::<_, Option<i64>>(7)?,
                "closedMs": r.get::<_, i64>(8)?,
                "groupName": r.get::<_, Option<String>>(9)?,
                "groupColor": r.get::<_, Option<String>>(10)?,
                "activeMs": r.get::<_, i64>(11)?,
                "visitCount": r.get::<_, i64>(12)?,
                "source": r.get::<_, String>(13)?,
                "confidence": r.get::<_, String>(14)?,
                "windowEventId": r.get::<_, Option<i64>>(15)?,
            }))
        })
        .map_err(|e| e.to_string())?;
    let items: Vec<serde_json::Value> = rows.collect::<rusqlite::Result<Vec<_>>>().map_err(|e| e.to_string())?;
    drop(stmt);

    let windows: Vec<serde_json::Value> = {
        let mut stmt = db
            .conn()
            .prepare(
                "SELECT id, browser, profile, closed_ms, tab_count, pinned_count, source, window_id
                 FROM closed_window_events ORDER BY closed_ms DESC",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| {
                Ok(serde_json::json!({
                    "id": r.get::<_, i64>(0)?,
                    "browser": r.get::<_, String>(1)?,
                    "profile": r.get::<_, String>(2)?,
                    "closedMs": r.get::<_, i64>(3)?,
                    "tabCount": r.get::<_, i64>(4)?,
                    "pinnedCount": r.get::<_, i64>(5)?,
                    "source": r.get::<_, String>(6)?,
                    "windowId": r.get::<_, String>(7)?,
                }))
            })
            .map_err(|e| e.to_string())?;
        rows.collect::<rusqlite::Result<Vec<_>>>().map_err(|e| e.to_string())?
    };

    let payload = serde_json::json!({
        "format": "tabvault-export",
        "version": 1,
        "exportedAt": chrono::Utc::now().to_rfc3339(),
        "stats": {
            "closedTabs": items.len(),
            "closedWindows": windows.len(),
        },
        "closedTabs": items,
        "closedWindows": windows,
    });
    std::fs::write(&path, serde_json::to_vec_pretty(&payload).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    Ok(path.display().to_string())
}

#[tauri::command]
fn export_html(state: tauri::State<'_, AppState>) -> Result<String, String> {
    let guard = db(&state)?;
    let db = vault(&guard)?;
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
    let path = exports_dir()?.join(format!("tabvault-bookmarks-{stamp}.html"));
    let mut stmt = db
        .conn()
        .prepare(
            "SELECT url, title, closed_ms FROM closed_tab_events ORDER BY closed_ms DESC",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?))
        })
        .map_err(|e| e.to_string())?;

    let mut html = String::from(
        "<!DOCTYPE NETSCAPE-Bookmark-file-1>\n<META HTTP-EQUIV=\"Content-Type\" CONTENT=\"text/html; charset=UTF-8\">\n<TITLE>TabVault Export</TITLE>\n<H1>TabVault Export</H1>\n<DL><p>\n    <DT><H3>Recently Closed</H3>\n    <DL><p>\n",
    );
    for row in rows {
        let (url, title, closed_ms) = row.map_err(|e| e.to_string())?;
        let title = if title.is_empty() { &url } else { &title };
        let safe_title = html_escape(title);
        let safe_url = html_escape(&url);
        html.push_str(&format!(
            "        <DT><A HREF=\"{safe_url}\" ADD_DATE=\"{}\">{safe_title}</A>\n",
            closed_ms / 1000
        ));
    }
    html.push_str("    </DL><p>\n</DL><p>\n");
    std::fs::write(&path, html).map_err(|e| e.to_string())?;
    Ok(path.display().to_string())
}

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[tauri::command]
fn export_open_folder() -> Result<(), String> {
    let dir = exports_dir()?;
    shell_open(&dir.display().to_string())
}

#[tauri::command]
fn import_seed(state: tauri::State<'_, AppState>) -> Result<ImportSeedOutcome, String> {
    let guard = db(&state)?;
    let db = vault(&guard)?;
    let dir = exports_dir()?;
    let path = dir.join("tabvault-import.json");
    if !path.is_file() {
        return Err(format!(
            "Put your seed file at {} and try again.\nFormat: {{\"format\":\"tabvault-export\",\"version\":1,\"closedTabs\":[{{\"url\":\"...\",\"title\":\"...\",\"pinned\":false,...}}]}}\n(Any exported tabvault-export JSON works too.)",
            path.display()
        ));
    }
    let bytes = std::fs::read(&path).map_err(|e| e.to_string())?;
    let value: serde_json::Value = serde_json::from_slice(&bytes).map_err(|e| format!("not valid JSON: {e}"))?;
    let tabs = value
        .get("closedTabs")
        .and_then(|t| t.as_array())
        .cloned()
        .ok_or_else(|| "seed has no \"closedTabs\" array".to_string())?;

    let batch_id = write::begin_import_batch(db, "seed_json", Some(&path), Some("seed"), Some("seed"))
        .map_err(|e| e.to_string())?;
    let mut found = 0usize;
    let fallback_ms = std::fs::metadata(&path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as i64)
        .unwrap_or_else(tv_core::time::now_ms);
    let mut pairs: Vec<(TabRecord, Option<i64>)> = Vec::new();
    for entry in tabs {
        found += 1;
        let url = entry.get("url").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
        if url.is_empty() {
            continue;
        }
        let mut tab: TabRecord = serde_json::from_value(entry).unwrap_or_else(|_| TabRecord {
            url: url.clone(),
            title: String::new(),
            ..Default::default()
        });
        tab.source = tv_core::model::Source::Import;
        tab.confidence = tv_core::model::Confidence::Medium;
        let closed_ms = Some(tab.closed_ms.unwrap_or(fallback_ms));
        pairs.push((tab, closed_ms));
    }
    // Import the whole seed in one transaction: duplicate tabs in the file
    // are preserved, while re-importing the same seed dedupes.
    let stats = write::import_recovered_tabs(db, batch_id, "seed_json", "seed", "seed", &pairs, false)
        .map_err(|e| e.to_string())?;
    let imported = stats.items_imported;
    write::finish_import_batch(db, batch_id, None).map_err(|e| e.to_string())?;
    Ok(ImportSeedOutcome {
        items_found: found,
        items_imported: imported,
        batch_id,
    })
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportSeedOutcome {
    pub items_found: usize,
    pub items_imported: usize,
    pub batch_id: i64,
}

#[tauri::command]
fn set_encryption(state: tauri::State<'_, AppState>, enable: bool) -> Result<bool, String> {
    let db_path = vault_path()?;
    // Idempotent: already in the desired state → no-op success.
    if tv_core::db::encryption::is_encrypted(&db_path) == enable {
        return Ok(enable);
    }

    let mut guard = state.db.lock().map_err(|_| "database lock poisoned".to_string())?;

    // Take the live connection out of the state and drop it, so the migration
    // can rename the file. The migration is built to leave the vault intact on
    // any failure before the final swap; after the swap the new file has been
    // verified, so reopening it here is safe.
    let old_db = guard.take().ok_or("the vault is unavailable")?;
    drop(old_db);

    let outcome = if enable {
        tv_core::db::encryption::enable_encryption(&db_path)
    } else {
        tv_core::db::encryption::disable_encryption(&db_path)
    };

    match &outcome {
        Ok(()) => {
            let new_db = open_vault(&db_path).map_err(|e| {
                tracing::error!("failed to reopen the vault after encryption migration: {e}");
                e.to_string()
            })?;
            *guard = Some(new_db);
            Ok(enable)
        }
        Err(e) => {
            // Migration failed; it leaves either the plaintext vault or the
            // intact DPAPI-keyed encrypted vault in place by its own contract.
            // Reopen whatever is at db_path now so the app keeps working.
            tracing::warn!("encryption migration failed: {e}");
            match open_vault(&db_path) {
                Ok(new_db) => {
                    *guard = Some(new_db);
                    Err(e.to_string())
                }
                Err(e2) => {
                    tracing::error!("could not reopen the vault after a failed migration: {e2}");
                    Err(format!("{e}; additionally, the vault could not be reopened: {e2}"))
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Local backups: list, inspect and restore
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupInfo {
    pub path: String,
    pub name: String,
    pub size_bytes: u64,
    pub modified_ms: Option<i64>,
    pub readable: bool,
    pub encrypted: bool,
}

#[derive(Debug, Clone, Copy, Default)]
struct BackupProbe {
    plaintext: bool,
    encrypted: bool,
}

impl BackupProbe {
    fn readable(self) -> bool {
        self.plaintext || self.encrypted
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RestoreBackupOutcome {
    pub restored: String,
    pub safety_backup: String,
    pub encrypted: bool,
}

fn backups_dir_for(vault: &Path) -> PathBuf {
    vault
        .parent()
        .map(|p| p.join("backups"))
        .unwrap_or_else(|| PathBuf::from("backups"))
}

fn file_modified_ms(path: &Path) -> Option<i64> {
    std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as i64)
}

fn key_file_for(vault: &Path) -> PathBuf {
    vault
        .parent()
        .map(|p| p.join("key.dpapi"))
        .unwrap_or_else(|| PathBuf::from("key.dpapi"))
}

fn vault_sidecar(vault: &Path, suffix: &str) -> PathBuf {
    let mut name = vault.as_os_str().to_os_string();
    name.push(suffix);
    PathBuf::from(name)
}

fn remove_vault_sidecars(vault: &Path) {
    for suffix in ["-wal", "-shm"] {
        let _ = std::fs::remove_file(vault_sidecar(vault, suffix));
    }
}

/// Reads the current vault key (DPAPI-wrapped) as SQLCipher's `x<hex>` key.
fn current_vault_key_hex(vault: &Path) -> Option<String> {
    let blob = std::fs::read(key_file_for(vault)).ok()?;
    let raw = tv_core::crypto::dpapi_unprotect(&blob).ok()?;
    if raw.len() != 32 {
        return None;
    }
    Some(format!(
        "x{}",
        raw.iter().map(|b| format!("{b:02x}")).collect::<String>()
    ))
}

fn can_open_vault_copy(path: &Path, key: Option<&str>) -> bool {
    let Ok(conn) = rusqlite::Connection::open_with_flags(
        path,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    ) else {
        return false;
    };
    if let Some(key) = key {
        if conn.pragma_update(None, "key", key).is_err() {
            return false;
        }
    }
    conn.query_row("PRAGMA quick_check", [], |r| r.get::<_, String>(0))
        .map(|s| s.eq_ignore_ascii_case("ok"))
        .unwrap_or(false)
}

fn probe_backup(path: &Path, key_hex: Option<&str>) -> BackupProbe {
    let mut probe = BackupProbe::default();
    if can_open_vault_copy(path, None) {
        probe.plaintext = true;
    } else if let Some(key) = key_hex {
        if can_open_vault_copy(path, Some(key)) {
            probe.encrypted = true;
        }
    }
    probe
}

#[tauri::command]
fn list_backups() -> Result<Vec<BackupInfo>, String> {
    let vault = vault_path()?;
    let dir = backups_dir_for(&vault);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let key = current_vault_key_hex(&vault);
    let entries = std::fs::read_dir(&dir).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() || path.extension().and_then(|e| e.to_str()) != Some("db") {
            continue;
        }
        let probe = probe_backup(&path, key.as_deref());
        out.push(BackupInfo {
            path: path.display().to_string(),
            name: path
                .file_name()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_default(),
            size_bytes: std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0),
            modified_ms: file_modified_ms(&path),
            readable: probe.readable(),
            encrypted: probe.encrypted,
        });
    }
    // Newest first.
    out.sort_by(|a, b| b.modified_ms.unwrap_or(0).cmp(&a.modified_ms.unwrap_or(0)));
    Ok(out)
}

/// Puts the pre-restore safety copy back after a failed swap.
fn put_safety_vault_back(
    vault: &Path,
    safety_path: &Path,
    safety_key: &Path,
    key_path: &Path,
) -> bool {
    let _ = std::fs::remove_file(vault);
    remove_vault_sidecars(vault);
    let db_ok = std::fs::copy(safety_path, vault).is_ok();
    if safety_key.is_file() {
        let _ = std::fs::copy(safety_key, key_path);
    } else {
        let _ = std::fs::remove_file(key_path);
    }
    db_ok
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditEntry {
    pub at_ms: i64,
    pub action: String,
    pub source: String,
    pub safety_backup: String,
    pub encrypted: bool,
    pub ok: bool,
    pub message: String,
}

const AUDIT_LOG_KEY: &str = "restore_audit";
const AUDIT_LOG_LIMIT: usize = 100;

fn append_audit_entry(db: &Db, entry: AuditEntry) {
    let mut entries: Vec<AuditEntry> = db.get_setting(AUDIT_LOG_KEY);
    entries.insert(0, entry);
    entries.truncate(AUDIT_LOG_LIMIT);
    let _ = db.set_setting(AUDIT_LOG_KEY, &entries);
}

fn record_audit_failure(
    state: &tauri::State<'_, AppState>,
    action: &str,
    source: &str,
    message: &str,
) {
    if let Ok(guard) = state.db.lock() {
        if let Some(db) = guard.as_ref() {
            append_audit_entry(
                db,
                AuditEntry {
                    at_ms: tv_core::time::now_ms(),
                    action: action.to_string(),
                    source: source.to_string(),
                    safety_backup: String::new(),
                    encrypted: db.is_encrypted(),
                    ok: false,
                    message: message.to_string(),
                },
            );
        }
    }
}

/// Installs `source_db` as the live vault, keeping the current vault and
/// key.dpapi safe first. `key_blob` is the DPAPI-wrapped key to write when the
/// restored vault is encrypted; `None` restores a plaintext vault and removes
/// any old key.dpapi. Reopens and verifies before returning, rolling back on
/// any failure.
fn install_vault_file(
    state: &tauri::State<'_, AppState>,
    source_db: &Path,
    key_blob: Option<&[u8]>,
    track_undo: bool,
    action: &str,
) -> Result<RestoreBackupOutcome, String> {
    let vault = vault_path()?;
    let dir = backups_dir_for(&vault);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S-%3f");
    let staging = vault
        .parent()
        .map(|p| p.join(format!(".vault-restore-{}.db", tv_core::time::now_ms())))
        .ok_or_else(|| "vault path has no parent directory".to_string())?;
    let _ = std::fs::remove_file(&staging);
    std::fs::copy(source_db, &staging)
        .map_err(|e| format!("could not stage the backup: {e}"))?;

    let outcome = (|| -> Result<RestoreBackupOutcome, String> {
        let mut guard = state.db.lock().map_err(|_| "database lock poisoned".to_string())?;
        let safety_path = dir.join(format!("tabvault-pre-restore-{stamp}.db"));
        let safety_key = safety_path.with_extension("key.dpapi");
        let key_path = key_file_for(&vault);

        // 1. Keep the current vault and key safe before touching anything.
        {
            let old_db = guard.as_ref().ok_or("the vault is unavailable")?;
            write::backup_database(old_db, &safety_path)
                .map_err(|e| format!("could not create a safety copy; nothing was changed: {e}"))?;
        }
        if key_path.is_file() {
            std::fs::copy(&key_path, &safety_key)
                .map_err(|e| format!("could not copy key.dpapi into the safety copy: {e}"))?;
        } else {
            let _ = std::fs::remove_file(&safety_key);
        }

        // 2. Close our connection, remove the old vault and put the backup in place.
        let old_db = guard.take().ok_or("the vault is unavailable")?;
        drop(old_db);
        remove_vault_sidecars(&vault);
        if let Err(e) = std::fs::remove_file(&vault) {
            // The browser host still holds the vault: reopen the untouched vault.
            if let Ok(db) = open_vault(&vault) {
                *guard = Some(db);
            }
            return Err(format!(
                "could not replace the vault because it is open elsewhere (close all browsers and retry). Nothing was changed. {e}"
            ));
        }
        let mut placed = std::fs::rename(&staging, &vault).is_ok();
        if !placed {
            placed = std::fs::copy(&staging, &vault).is_ok();
            if placed {
                let _ = std::fs::remove_file(&staging);
            }
        }
        if !placed {
            let rollback_ok = put_safety_vault_back(&vault, &safety_path, &safety_key, &key_path);
            if rollback_ok {
                if let Ok(db) = open_vault(&vault) {
                    *guard = Some(db);
                }
            }
            return Err(format!(
                "could not put the backup in place{}. Previous vault {}.",
                if rollback_ok { "; it was put back" } else { ", and putting the previous vault back also failed" },
                if rollback_ok { "is intact".to_string() } else { format!("is safe at {}", safety_path.display()) }
            ));
        }
        remove_vault_sidecars(&vault);

        // 3. Write (or remove) key.dpapi so the database and key always match.
        if let Some(blob) = key_blob {
            if let Err(e) = std::fs::write(&key_path, blob) {
                let rollback_ok = put_safety_vault_back(&vault, &safety_path, &safety_key, &key_path);
                if rollback_ok {
                    if let Ok(db) = open_vault(&vault) {
                        *guard = Some(db);
                    }
                }
                return Err(format!(
                    "could not write the restored key.dpapi ({e}); {}",
                    if rollback_ok { "the previous vault was put back" } else { "previous vault safety copy is intact" }
                ));
            }
        } else if key_path.is_file() {
            if let Err(e) = std::fs::remove_file(&key_path) {
                let rollback_ok = put_safety_vault_back(&vault, &safety_path, &safety_key, &key_path);
                if rollback_ok {
                    if let Ok(db) = open_vault(&vault) {
                        *guard = Some(db);
                    }
                }
                return Err(format!(
                    "could not remove the old key.dpapi ({e}); {}",
                    if rollback_ok { "the previous vault was put back" } else { "previous vault safety copy is intact" }
                ));
            }
        }

        // 4. Reopen and verify. On failure, put the safety copy back.
        match open_vault(&vault) {
            Ok(new_db) => {
                let mut settings = new_db.settings();
                settings.encryption_enabled = key_blob.is_some();
                let _ = new_db.set_settings(&settings);
                let _ = new_db.checkpoint();
                *guard = Some(new_db);
                if track_undo {
                    if let Ok(mut undo) = state.last_restore.lock() {
                        *undo = Some(LastRestore {
                            safety_backup: safety_path.clone(),
                            safety_key: safety_key.clone(),
                            restored_from: source_db.display().to_string(),
                            taken_ms: tv_core::time::now_ms(),
                        });
                    }
                }
                if let Some(db) = guard.as_ref() {
                    append_audit_entry(
                        db,
                        AuditEntry {
                            at_ms: tv_core::time::now_ms(),
                            action: action.to_string(),
                            source: source_db.display().to_string(),
                            safety_backup: safety_path.display().to_string(),
                            encrypted: key_blob.is_some(),
                            ok: true,
                            message: "completed".to_string(),
                        },
                    );
                }
                Ok(RestoreBackupOutcome {
                    restored: source_db.display().to_string(),
                    safety_backup: safety_path.display().to_string(),
                    encrypted: key_blob.is_some(),
                })
            }
            Err(e) => {
                let rolled_back = put_safety_vault_back(&vault, &safety_path, &safety_key, &key_path);
                if rolled_back {
                    match open_vault(&vault) {
                        Ok(db) => {
                            *guard = Some(db);
                            Err(format!(
                                "the restored vault failed to open ({e}); the previous vault was put back"
                            ))
                        }
                        Err(e2) => Err(format!(
                            "the restored vault failed to open ({e}) and the previous vault could not be reopened ({e2}); safety copy: {}",
                            safety_path.display()
                        )),
                    }
                } else {
                    Err(format!(
                        "the restored vault failed to open ({e}) and the previous vault could not be copied back; safety copy: {}",
                        safety_path.display()
                    ))
                }
            }
        }
    })();

    if outcome.is_err() {
        let _ = std::fs::remove_file(&staging);
    }
    outcome
}

#[tauri::command]
fn restore_backup(
    state: tauri::State<'_, AppState>,
    path: String,
) -> Result<RestoreBackupOutcome, String> {
    let vault = vault_path()?;
    let dir = backups_dir_for(&vault);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let requested = PathBuf::from(&path);
    let requested = match requested.canonicalize() {
        Ok(p) => p,
        Err(e) => {
            let message = format!("backup not found: {e}");
            record_audit_failure(&state, "restore_backup", &path, &message);
            return Err(message);
        }
    };

    let outcome = (|| -> Result<RestoreBackupOutcome, String> {
        let dir_canonical = dir
            .canonicalize()
            .map_err(|e| format!("could not resolve backups folder: {e}"))?;
        if !requested.is_file() || !requested.starts_with(&dir_canonical) {
            return Err("that file is not inside TabVault's backups folder".to_string());
        }

        let key_hex = current_vault_key_hex(&vault);
        let probe = probe_backup(&requested, key_hex.as_deref());
        if !probe.readable() {
            return Err(format!(
                "'{}' could not be opened (corrupt, or encrypted with a key that is no longer available)",
                requested.display()
            ));
        }
        if probe.encrypted {
            let key_blob = std::fs::read(key_file_for(&vault)).map_err(|e| {
                format!("the backup is encrypted, but the current key.dpapi could not be read: {e}")
            })?;
            install_vault_file(&state, &requested, Some(&key_blob), true, "restore_backup")
        } else {
            install_vault_file(&state, &requested, None, true, "restore_backup")
        }
    })();
    if let Err(e) = &outcome {
        record_audit_failure(&state, "restore_backup", &requested.display().to_string(), e);
    }
    outcome
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LastRestoreInfo {
    pub available: bool,
    pub restored_from: String,
    pub safety_backup: String,
    pub taken_ms: i64,
    pub safety_exists: bool,
}

/// Describes the pre-restore copy kept for the last restore in this session.
#[tauri::command]
fn last_restore_info(state: tauri::State<'_, AppState>) -> Result<LastRestoreInfo, String> {
    let undo = state
        .last_restore
        .lock()
        .map_err(|_| "restore history lock poisoned".to_string())?;
    match undo.as_ref() {
        Some(rec) => {
            let exists = rec.safety_backup.is_file();
            Ok(LastRestoreInfo {
                available: exists,
                restored_from: rec.restored_from.clone(),
                safety_backup: rec.safety_backup.display().to_string(),
                taken_ms: rec.taken_ms,
                safety_exists: exists,
            })
        }
        None => Ok(LastRestoreInfo {
            available: false,
            restored_from: String::new(),
            safety_backup: String::new(),
            taken_ms: 0,
            safety_exists: false,
        }),
    }
}

/// Puts the pre-restore copy back in place, undoing the last restore.
#[tauri::command]
fn undo_last_restore(state: tauri::State<'_, AppState>) -> Result<RestoreBackupOutcome, String> {
    let record = {
        let mut undo = state
            .last_restore
            .lock()
            .map_err(|_| "restore history lock poisoned".to_string())?;
        undo.take()
    };
    let Some(record) = record else {
        let message = "there is no restore to undo in this session".to_string();
        record_audit_failure(&state, "undo_restore", "", &message);
        return Err(message);
    };
    if !record.safety_backup.is_file() {
        let message = format!(
            "the pre-restore copy '{}' is no longer available",
            record.safety_backup.display()
        );
        record_audit_failure(
            &state,
            "undo_restore",
            &record.safety_backup.display().to_string(),
            &message,
        );
        return Err(message);
    }
    let key_blob = if record.safety_key.is_file() {
        match std::fs::read(&record.safety_key) {
            Ok(bytes) => Some(bytes),
            Err(e) => {
                let message = format!("could not read the pre-restore key copy: {e}");
                record_audit_failure(
                    &state,
                    "undo_restore",
                    &record.safety_backup.display().to_string(),
                    &message,
                );
                if let Ok(mut undo) = state.last_restore.lock() {
                    *undo = Some(record);
                }
                return Err(message);
            }
        }
    } else {
        None
    };
    match install_vault_file(
        &state,
        &record.safety_backup,
        key_blob.as_deref(),
        false,
        "undo_restore",
    ) {
        Ok(outcome) => Ok(outcome),
        Err(e) => {
            record_audit_failure(
                &state,
                "undo_restore",
                &record.safety_backup.display().to_string(),
                &e,
            );
            if let Ok(mut undo) = state.last_restore.lock() {
                *undo = Some(record);
            }
            Err(e)
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupVerification {
    pub path: String,
    pub readable: bool,
    pub encrypted: bool,
    pub integrity_ok: bool,
    pub messages: Vec<String>,
}

/// Opens a backup read-only and runs `PRAGMA integrity_check` on it.
#[tauri::command]
fn verify_backup(path: String) -> Result<BackupVerification, String> {
    let vault = vault_path()?;
    let dir = backups_dir_for(&vault);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let requested = PathBuf::from(&path)
        .canonicalize()
        .map_err(|e| format!("backup not found: {e}"))?;
    let dir_canonical = dir
        .canonicalize()
        .map_err(|e| format!("could not resolve backups folder: {e}"))?;
    if !requested.is_file() || !requested.starts_with(&dir_canonical) {
        return Err("that file is not inside TabVault's backups folder".to_string());
    }
    let key_hex = current_vault_key_hex(&vault);
    let probe = probe_backup(&requested, key_hex.as_deref());
    if !probe.readable() {
        return Ok(BackupVerification {
            path: requested.display().to_string(),
            readable: false,
            encrypted: probe.encrypted,
            integrity_ok: false,
            messages: vec![
                "This backup could not be opened (corrupt, or encrypted with a key that is no longer available)."
                    .to_string(),
            ],
        });
    }
    let conn = rusqlite::Connection::open_with_flags(
        &requested,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .map_err(|e| format!("the backup could not be opened for verification: {e}"))?;
    if probe.encrypted {
        if let Some(key) = key_hex.as_deref() {
            conn.pragma_update(None, "key", key)
                .map_err(|e| format!("could not unlock the backup: {e}"))?;
        }
    }
    let mut stmt = conn
        .prepare("PRAGMA integrity_check")
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |r| r.get::<_, String>(0))
        .map_err(|e| e.to_string())?;
    let messages: Vec<String> = rows.filter_map(|r| r.ok()).collect();
    let integrity_ok = messages.len() == 1 && messages[0].eq_ignore_ascii_case("ok");
    Ok(BackupVerification {
        path: requested.display().to_string(),
        readable: true,
        encrypted: probe.encrypted,
        integrity_ok,
        messages: if integrity_ok {
            Vec::new()
        } else {
            messages.into_iter().take(50).collect()
        },
    })
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupSampleTab {
    pub title: String,
    pub url: String,
    pub window_id: String,
    pub pinned: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupPreview {
    pub path: String,
    pub name: String,
    pub readable: bool,
    pub encrypted: bool,
    pub snapshots: i64,
    pub snapshot_tabs: i64,
    pub closed_tabs: i64,
    pub closed_windows: i64,
    pub schema_version: i64,
    pub sample_tabs: Vec<BackupSampleTab>,
    pub error: String,
}

/// Read-only summary of a backup before restoring it. Never changes the vault.
#[tauri::command]
fn preview_backup(path: String) -> Result<BackupPreview, String> {
    let vault = vault_path()?;
    let dir = backups_dir_for(&vault);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let requested = PathBuf::from(&path)
        .canonicalize()
        .map_err(|e| format!("backup not found: {e}"))?;
    let dir_canonical = dir
        .canonicalize()
        .map_err(|e| format!("could not resolve backups folder: {e}"))?;
    if !requested.is_file() || !requested.starts_with(&dir_canonical) {
        return Err("that file is not inside TabVault's backups folder".to_string());
    }
    let name = requested
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "backup".to_string());
    let key_hex = current_vault_key_hex(&vault);
    let probe = probe_backup(&requested, key_hex.as_deref());
    if !probe.readable() {
        return Ok(BackupPreview {
            path: requested.display().to_string(),
            name,
            readable: false,
            encrypted: probe.encrypted,
            snapshots: 0,
            snapshot_tabs: 0,
            closed_tabs: 0,
            closed_windows: 0,
            schema_version: 0,
            sample_tabs: Vec::new(),
            error: "the backup could not be opened (corrupt, or encrypted with a key that is no longer available)".to_string(),
        });
    }
    let conn = rusqlite::Connection::open_with_flags(
        &requested,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .map_err(|e| format!("the backup could not be opened for preview: {e}"))?;
    if probe.encrypted {
        if let Some(key) = key_hex.as_deref() {
            conn.pragma_update(None, "key", key)
                .map_err(|e| format!("could not unlock the backup: {e}"))?;
        }
    }
    let count = |table: &str| -> i64 {
        conn.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
            .unwrap_or(0)
    };
    let snapshot_tabs: i64 = conn
        .query_row("SELECT COALESCE(SUM(tab_count), 0) FROM snapshots", [], |r| r.get(0))
        .unwrap_or(0);
    let schema_version: i64 = conn
        .query_row("SELECT COALESCE(MAX(version), 0) FROM schema_migrations", [], |r| r.get(0))
        .unwrap_or(0);
    let mut sample_tabs: Vec<BackupSampleTab> = Vec::new();
    if let Ok(snapshot_id) = conn.query_row(
        "SELECT id FROM snapshots ORDER BY taken_ms DESC, id DESC LIMIT 1",
        [],
        |r| r.get::<_, i64>(0),
    ) {
        if let Ok(mut stmt) = conn.prepare(
            "SELECT title, url, window_id, pinned FROM tabs
             WHERE snapshot_id = ?1 ORDER BY window_id ASC, tab_index ASC LIMIT 5",
        ) {
            if let Ok(rows) = stmt.query_map([snapshot_id], |r| {
                Ok(BackupSampleTab {
                    title: r.get(0)?,
                    url: r.get(1)?,
                    window_id: r.get(2)?,
                    pinned: r.get::<_, i64>(3)? != 0,
                })
            }) {
                sample_tabs = rows.filter_map(|r| r.ok()).collect();
            }
        }
    }
    Ok(BackupPreview {
        path: requested.display().to_string(),
        name,
        readable: true,
        encrypted: probe.encrypted,
        snapshots: count("snapshots"),
        snapshot_tabs,
        closed_tabs: count("closed_tab_events"),
        closed_windows: count("closed_window_events"),
        schema_version,
        sample_tabs,
        error: String::new(),
    })
}

/// Deletes one backup file from the backups folder (never the vault itself).
#[tauri::command]
fn delete_backup(path: String) -> Result<(), String> {
    let vault = vault_path()?;
    let dir = backups_dir_for(&vault);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let requested = PathBuf::from(&path)
        .canonicalize()
        .map_err(|e| format!("backup not found: {e}"))?;
    let dir_canonical = dir
        .canonicalize()
        .map_err(|e| format!("could not resolve backups folder: {e}"))?;
    if !requested.is_file() || !requested.starts_with(&dir_canonical) {
        return Err("that file is not inside TabVault's backups folder".to_string());
    }
    std::fs::remove_file(&requested).map_err(|e| format!("could not delete the backup: {e}"))
}

#[tauri::command]
fn open_backups_folder() -> Result<(), String> {
    let vault = vault_path()?;
    let dir = backups_dir_for(&vault);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    shell_open(&dir.display().to_string())
}

#[tauri::command]
fn audit_log(state: tauri::State<'_, AppState>) -> Result<Vec<AuditEntry>, String> {
    let guard = db(&state)?;
    let db = vault(&guard)?;
    Ok(db.get_setting(AUDIT_LOG_KEY))
}

#[tauri::command]
fn clear_audit_log(state: tauri::State<'_, AppState>) -> Result<(), String> {
    let guard = db(&state)?;
    let db = vault(&guard)?;
    let empty: Vec<AuditEntry> = Vec::new();
    db.set_setting(AUDIT_LOG_KEY, &empty)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn export_audit_log(state: tauri::State<'_, AppState>) -> Result<String, String> {
    let guard = db(&state)?;
    let db = vault(&guard)?;
    let entries: Vec<AuditEntry> = db.get_setting(AUDIT_LOG_KEY);
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
    let path = exports_dir()?.join(format!("tabvault-audit-{stamp}.json"));
    let payload = serde_json::json!({
        "format": "tabvault-audit-log",
        "version": 1,
        "exportedAt": chrono::Utc::now().to_rfc3339(),
        "entries": entries,
    });
    let bytes = serde_json::to_vec_pretty(&payload).map_err(|e| e.to_string())?;
    std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
    Ok(path.display().to_string())
}

#[tauri::command]
fn export_audit_csv(state: tauri::State<'_, AppState>) -> Result<String, String> {
    let guard = db(&state)?;
    let db = vault(&guard)?;
    let entries: Vec<AuditEntry> = db.get_setting(AUDIT_LOG_KEY);
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
    let path = exports_dir()?.join(format!("tabvault-audit-{stamp}.csv"));
    let mut out = String::from("atMs,action,source,safetyBackup,encrypted,ok,message\n");
    for entry in entries {
        let fields = [
            entry.at_ms.to_string(),
            csv_field(&entry.action),
            csv_field(&entry.source),
            csv_field(&entry.safety_backup),
            entry.encrypted.to_string(),
            entry.ok.to_string(),
            csv_field(&entry.message),
        ];
        out.push_str(&fields.join(","));
        out.push('\n');
    }
    std::fs::write(&path, out).map_err(|e| e.to_string())?;
    Ok(path.display().to_string())
}

// ---------------------------------------------------------------------------
// Settings export / import (JSON documents in exports/)
// ---------------------------------------------------------------------------

const SETTINGS_FORMAT: &str = "tabvault-settings";
const SETTINGS_VERSION: u32 = 1;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsExportInfo {
    pub path: String,
    pub name: String,
    pub modified_ms: Option<i64>,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsChange {
    pub key: String,
    pub before: String,
    pub after: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsImportPreview {
    pub path: String,
    pub name: String,
    pub changed: Vec<SettingsChange>,
}

fn settings_value_label(value: &serde_json::Value) -> String {
    match value {
        serde_json::Value::Null => "(none)".to_string(),
        serde_json::Value::Bool(b) => b.to_string(),
        serde_json::Value::Number(n) => n.to_string(),
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Array(items) => {
            let joined = items
                .iter()
                .map(settings_value_label)
                .collect::<Vec<_>>()
                .join(", ");
            if joined.chars().count() > 120 {
                format!("{}…", joined.chars().take(120).collect::<String>())
            } else {
                joined
            }
        }
        serde_json::Value::Object(_) => value.to_string(),
    }
}

fn resolve_settings_export(path: &str) -> Result<(PathBuf, String), String> {
    let dir = exports_dir()?;
    let requested = PathBuf::from(path)
        .canonicalize()
        .map_err(|e| format!("settings file not found: {e}"))?;
    let dir_canonical = dir
        .canonicalize()
        .map_err(|e| format!("could not resolve exports folder: {e}"))?;
    if !requested.is_file() || !requested.starts_with(&dir_canonical) {
        return Err("that file is not inside TabVault's exports folder".to_string());
    }
    let name = requested
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    if !name.starts_with("tabvault-settings-") || !name.ends_with(".json") {
        return Err("that file is not a TabVault settings export".to_string());
    }
    Ok((requested, name))
}

fn read_settings_export(path: &Path) -> Result<Settings, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("could not read the settings file: {e}"))?;
    let value: serde_json::Value =
        serde_json::from_slice(&bytes).map_err(|e| format!("not valid JSON: {e}"))?;
    let settings_value = if let Some(inner) = value.get("settings") {
        if let Some(fmt) = value.get("format").and_then(|v| v.as_str()) {
            if fmt != SETTINGS_FORMAT {
                return Err(format!("unsupported settings format '{fmt}'"));
            }
        }
        if let Some(ver) = value.get("version").and_then(|v| v.as_u64()) {
            if ver != SETTINGS_VERSION as u64 {
                return Err(format!("unsupported settings version {ver}"));
            }
        }
        inner.clone()
    } else {
        value
    };
    let mut settings: Settings = serde_json::from_value(settings_value)
        .map_err(|e| format!("invalid settings document: {e}"))?;
    settings.sanitize();
    Ok(settings)
}

fn settings_changes(current: &Settings, imported: &Settings) -> Result<Vec<SettingsChange>, String> {
    let current_val = serde_json::to_value(current).map_err(|e| e.to_string())?;
    let imported_val = serde_json::to_value(imported).map_err(|e| e.to_string())?;
    let current_map = current_val.as_object().cloned().unwrap_or_default();
    let mut changes = Vec::new();
    if let Some(map) = imported_val.as_object() {
        for (key, after) in map {
            let before = current_map.get(key);
            if before != Some(after) {
                changes.push(SettingsChange {
                    key: key.clone(),
                    before: before
                        .map(settings_value_label)
                        .unwrap_or_else(|| "(missing)".to_string()),
                    after: settings_value_label(after),
                });
            }
        }
    }
    changes.sort_by(|a, b| a.key.cmp(&b.key));
    Ok(changes)
}

#[tauri::command]
fn export_settings(state: tauri::State<'_, AppState>) -> Result<String, String> {
    let guard = db(&state)?;
    let db = vault(&guard)?;
    let settings = db.settings();
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
    let path = exports_dir()?.join(format!("tabvault-settings-{stamp}.json"));
    let payload = serde_json::json!({
        "format": SETTINGS_FORMAT,
        "version": SETTINGS_VERSION,
        "exportedAt": chrono::Utc::now().to_rfc3339(),
        "settings": settings,
    });
    let bytes = serde_json::to_vec_pretty(&payload).map_err(|e| e.to_string())?;
    std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
    Ok(path.display().to_string())
}

#[tauri::command]
fn list_settings_exports() -> Result<Vec<SettingsExportInfo>, String> {
    let dir = exports_dir()?;
    let entries = std::fs::read_dir(&dir).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let name = path
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
        if !name.starts_with("tabvault-settings-") || !name.ends_with(".json") {
            continue;
        }
        out.push(SettingsExportInfo {
            path: path.display().to_string(),
            name,
            modified_ms: file_modified_ms(&path),
            size_bytes: std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0),
        });
    }
    out.sort_by(|a, b| b.modified_ms.unwrap_or(0).cmp(&a.modified_ms.unwrap_or(0)));
    Ok(out)
}

#[tauri::command]
fn preview_settings_import(
    state: tauri::State<'_, AppState>,
    path: String,
) -> Result<SettingsImportPreview, String> {
    let guard = db(&state)?;
    let db = vault(&guard)?;
    let current = db.settings();
    let (requested, name) = resolve_settings_export(&path)?;
    let imported = read_settings_export(&requested)?;
    let changed = settings_changes(&current, &imported)?;
    Ok(SettingsImportPreview {
        path: requested.display().to_string(),
        name,
        changed,
    })
}

#[tauri::command]
fn apply_settings_import(
    state: tauri::State<'_, AppState>,
    app: tauri::AppHandle,
    path: String,
) -> Result<usize, String> {
    let guard = db(&state)?;
    let db = vault(&guard)?;
    let current = db.settings();
    let (requested, _name) = resolve_settings_export(&path)?;
    let imported = read_settings_export(&requested)?;
    let changed = settings_changes(&current, &imported)?;
    db.set_settings(&imported).map_err(|e| e.to_string())?;
    set_autostart_impl(imported.start_with_windows);
    sync_tray_pause_menu(&app, imported.recording_paused);
    Ok(changed.len())
}

// ---------------------------------------------------------------------------
// Portable backup bundles (database + key together, passphrase-wrapped key)
// ---------------------------------------------------------------------------

const PORTABLE_FORMAT: &str = "tabvault-portable-bundle";
const PORTABLE_VERSION: u32 = 1;

#[derive(Debug, Clone, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PortableManifest {
    pub format: String,
    pub version: u32,
    pub created_ms: i64,
    pub encrypted: bool,
    pub has_dpapi_key: bool,
    pub has_passphrase_key: bool,
    pub database_size: u64,
    pub database_blake3: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PortableBundleInfo {
    pub path: String,
    pub name: String,
    pub created_ms: i64,
    pub encrypted: bool,
    pub has_dpapi_key: bool,
    pub has_passphrase_key: bool,
    pub database_size: u64,
    pub valid: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PortableBundleOutcome {
    pub path: String,
    pub encrypted: bool,
    pub passphrase_protected: bool,
}

/// Expands `%VAR%` references the way Windows paths in Settings expect.
fn expand_environment(input: &str) -> String {
    let chars: Vec<char> = input.chars().collect();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '%' {
            if let Some(end) = chars[i + 1..].iter().position(|&c| c == '%') {
                let name: String = chars[i + 1..i + 1 + end].iter().collect();
                if !name.is_empty() {
                    if let Ok(value) = std::env::var(&name) {
                        out.push_str(&value);
                        i += end + 2;
                        continue;
                    }
                }
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

/// Resolves the folder portable bundles live in. An empty setting keeps the
/// default `backups/portable`; a relative custom path is resolved against the
/// vault's data folder and `%VAR%` references are expanded.
fn portable_root_for(vault: &Path, custom: &str) -> Result<PathBuf, String> {
    let trimmed = custom.trim();
    if trimmed.is_empty() {
        return Ok(backups_dir_for(vault).join("portable"));
    }
    let expanded = expand_environment(trimmed);
    let expanded = expanded.trim();
    if expanded.is_empty() {
        return Ok(backups_dir_for(vault).join("portable"));
    }
    let candidate = PathBuf::from(expanded);
    if candidate.is_absolute() {
        Ok(candidate)
    } else {
        let base = vault
            .parent()
            .ok_or_else(|| "vault path has no parent directory".to_string())?;
        Ok(base.join(candidate))
    }
}

fn read_portable_manifest(dir: &Path) -> Option<PortableManifest> {
    let bytes = std::fs::read(dir.join("manifest.json")).ok()?;
    serde_json::from_slice(&bytes).ok()
}

#[tauri::command]
fn list_portable_bundles(state: tauri::State<'_, AppState>) -> Result<Vec<PortableBundleInfo>, String> {
    let vault_file = vault_path()?;
    let guard = db(&state)?;
    let db = vault(&guard)?;
    let root = portable_root_for(&vault_file, &db.settings().portable_folder)?;
    std::fs::create_dir_all(&root)
        .map_err(|e| format!("could not create the portable bundle folder {}: {e}", root.display()))?;
    let entries = std::fs::read_dir(&root).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let manifest = read_portable_manifest(&path);
        let db_path = path.join("tabvault.db");
        let valid = manifest
            .as_ref()
            .map(|m| {
                m.format == PORTABLE_FORMAT
                    && m.version == PORTABLE_VERSION
                    && db_path.is_file()
                    && std::fs::metadata(&db_path).map(|d| d.len()).unwrap_or(0) == m.database_size
            })
            .unwrap_or(false);
        out.push(PortableBundleInfo {
            path: path.display().to_string(),
            name: path
                .file_name()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_default(),
            created_ms: manifest
                .as_ref()
                .map(|m| m.created_ms)
                .unwrap_or_else(|| file_modified_ms(&path).unwrap_or(0)),
            encrypted: manifest.as_ref().map(|m| m.encrypted).unwrap_or(false),
            has_dpapi_key: manifest.as_ref().map(|m| m.has_dpapi_key).unwrap_or(false),
            has_passphrase_key: manifest.as_ref().map(|m| m.has_passphrase_key).unwrap_or(false),
            database_size: manifest
                .as_ref()
                .map(|m| m.database_size)
                .unwrap_or_else(|| std::fs::metadata(&db_path).map(|d| d.len()).unwrap_or(0)),
            valid,
        });
    }
    out.sort_by(|a, b| b.created_ms.cmp(&a.created_ms));
    Ok(out)
}

/// Writes a portable bundle (database + manifest + wrapped keys) into `root`.
fn create_portable_bundle(
    db: &Db,
    vault_file: &Path,
    root: &Path,
    passphrase: &str,
) -> Result<PortableBundleOutcome, String> {
    std::fs::create_dir_all(root).map_err(|e| {
        format!(
            "could not create the portable bundle folder {}: {e}",
            root.display()
        )
    })?;
    let encrypted = db.is_encrypted();
    let trimmed_passphrase = passphrase.trim();
    if encrypted && trimmed_passphrase.chars().count() < 8 {
        return Err(
            "Enter a passphrase of at least 8 characters so this encrypted bundle can be restored by another Windows user or machine."
                .to_string(),
        );
    }
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S-%3f");
    let bundle = root.join(format!("tabvault-portable-{stamp}"));
    std::fs::create_dir_all(&bundle).map_err(|e| {
        format!("could not create the bundle folder {}: {e}", bundle.display())
    })?;

    let outcome = (|| -> Result<PortableBundleOutcome, String> {
        let db_out = bundle.join("tabvault.db");
        write::backup_database(db, &db_out)
            .map_err(|e| format!("could not write the bundle database: {e}"))?;
        let mut has_dpapi = false;
        let mut has_passphrase = false;
        if encrypted {
            let key_blob = std::fs::read(key_file_for(vault_file))
                .map_err(|e| format!("could not read the vault key: {e}"))?;
            std::fs::write(bundle.join("key.dpapi"), &key_blob)
                .map_err(|e| format!("could not copy key.dpapi into the bundle: {e}"))?;
            has_dpapi = true;
            let raw = tv_core::crypto::dpapi_unprotect(&key_blob)
                .map_err(|e| format!("could not unwrap the vault key with DPAPI: {e}"))?;
            let mut raw_arr = [0u8; 32];
            if raw.len() != raw_arr.len() {
                return Err("the unwrapped vault key is not 32 bytes".to_string());
            }
            raw_arr.copy_from_slice(&raw);
            let wrapped = tv_core::crypto::portable_key_wrap(trimmed_passphrase, &raw_arr)
                .map_err(|e| format!("could not wrap the key with the passphrase: {e}"))?;
            std::fs::write(bundle.join("key.passphrase"), wrapped)
                .map_err(|e| format!("could not write the passphrase key file: {e}"))?;
            has_passphrase = true;
        }
        let database_size = std::fs::metadata(&db_out)
            .map(|m| m.len())
            .map_err(|e| format!("could not measure the bundle database: {e}"))?;
        let database_blake3 = tv_core::crypto::blake3_file_hex(&db_out)
            .map_err(|e| format!("could not hash the bundle database: {e}"))?;
        let manifest = PortableManifest {
            format: PORTABLE_FORMAT.to_string(),
            version: PORTABLE_VERSION,
            created_ms: tv_core::time::now_ms(),
            encrypted,
            has_dpapi_key: has_dpapi,
            has_passphrase_key: has_passphrase,
            database_size,
            database_blake3,
        };
        let bytes = serde_json::to_vec_pretty(&manifest).map_err(|e| e.to_string())?;
        std::fs::write(bundle.join("manifest.json"), bytes)
            .map_err(|e| format!("could not write the bundle manifest: {e}"))?;
        Ok(PortableBundleOutcome {
            path: bundle.display().to_string(),
            encrypted,
            passphrase_protected: has_passphrase,
        })
    })();
    if outcome.is_err() {
        let _ = std::fs::remove_dir_all(&bundle);
    }
    outcome
}

/// Opens the resolved portable bundle folder (including a custom folder).
#[tauri::command]
fn open_portable_folder(state: tauri::State<'_, AppState>) -> Result<String, String> {
    let vault_file = vault_path()?;
    let root = {
        let guard = db(&state)?;
        let db = vault(&guard)?;
        portable_root_for(&vault_file, &db.settings().portable_folder)?
    };
    std::fs::create_dir_all(&root).map_err(|e| e.to_string())?;
    shell_open(&root.display().to_string())?;
    Ok(root.display().to_string())
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PortableBundleVerification {
    pub path: String,
    pub manifest_ok: bool,
    pub checksum_ok: bool,
    pub readable: bool,
    pub encrypted: bool,
    pub messages: Vec<String>,
}

/// Re-checks a bundle's manifest, database size, BLAKE3 checksum and
/// readability (with DPAPI when possible) without installing anything.
#[tauri::command]
fn verify_portable_bundle(
    state: tauri::State<'_, AppState>,
    path: String,
) -> Result<PortableBundleVerification, String> {
    let vault_file = vault_path()?;
    let root = {
        let guard = db(&state)?;
        let db = vault(&guard)?;
        portable_root_for(&vault_file, &db.settings().portable_folder)?
    };
    std::fs::create_dir_all(&root).map_err(|e| e.to_string())?;
    let bundle = PathBuf::from(&path)
        .canonicalize()
        .map_err(|e| format!("bundle not found: {e}"))?;
    let root_canonical = root
        .canonicalize()
        .map_err(|e| format!("could not resolve portable bundles folder: {e}"))?;
    if !bundle.is_dir() || !bundle.starts_with(&root_canonical) {
        return Err("that folder is not inside TabVault's portable bundles folder".to_string());
    }
    let name = bundle
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "portable bundle".to_string());
    let Some(manifest) = read_portable_manifest(&bundle) else {
        return Ok(PortableBundleVerification {
            path: bundle.display().to_string(),
            manifest_ok: false,
            checksum_ok: false,
            readable: false,
            encrypted: false,
            messages: vec![format!("'{name}' has no readable manifest.json")],
        });
    };
    let mut messages: Vec<String> = Vec::new();
    let mut manifest_ok = true;
    if manifest.format != PORTABLE_FORMAT || manifest.version != PORTABLE_VERSION {
        manifest_ok = false;
        messages.push(format!(
            "Unsupported bundle format (expected {PORTABLE_FORMAT} v{PORTABLE_VERSION})"
        ));
    }
    let db_path = bundle.join("tabvault.db");
    let mut checksum_ok = false;
    let mut readable = false;
    if !db_path.is_file() {
        manifest_ok = false;
        messages.push("tabvault.db is missing".to_string());
    } else {
        match std::fs::metadata(&db_path) {
            Ok(meta) if meta.len() == manifest.database_size => {}
            Ok(meta) => {
                manifest_ok = false;
                messages.push(format!(
                    "Database is {} bytes, manifest says {}",
                    meta.len(),
                    manifest.database_size
                ));
            }
            Err(e) => {
                manifest_ok = false;
                messages.push(format!("Could not measure the database: {e}"));
            }
        }
        match tv_core::crypto::blake3_file_hex(&db_path) {
            Ok(hash) if hash == manifest.database_blake3 => checksum_ok = true,
            Ok(_) => messages.push("Database BLAKE3 checksum does not match the manifest".to_string()),
            Err(e) => messages.push(format!("Could not hash the database: {e}")),
        }
        if !manifest.encrypted {
            readable = can_open_vault_copy(&db_path, None);
            if !readable {
                messages.push("Plaintext database could not be opened".to_string());
            }
        } else {
            let dpapi_path = bundle.join("key.dpapi");
            if let Ok(blob) = std::fs::read(&dpapi_path) {
                if let Ok(raw) = tv_core::crypto::dpapi_unprotect(&blob) {
                    if raw.len() == 32 {
                        let key_hex = format!(
                            "x{}",
                            raw.iter().map(|b| format!("{b:02x}")).collect::<String>()
                        );
                        readable = can_open_vault_copy(&db_path, Some(&key_hex));
                        if !readable {
                            messages.push(
                                "Encrypted database could not be opened with its DPAPI key".to_string(),
                            );
                        }
                    } else {
                        messages.push("DPAPI key file does not contain a 32-byte key".to_string());
                    }
                } else if manifest.has_passphrase_key {
                    messages.push(
                        "DPAPI key is unavailable for this Windows user; import with the passphrase"
                            .to_string(),
                    );
                } else {
                    messages.push("DPAPI key could not be unwrapped".to_string());
                }
            } else if manifest.has_passphrase_key {
                messages.push("key.dpapi is missing; import with the passphrase".to_string());
            } else {
                messages.push("key.dpapi is missing".to_string());
            }
        }
    }
    Ok(PortableBundleVerification {
        path: bundle.display().to_string(),
        manifest_ok,
        checksum_ok,
        readable,
        encrypted: manifest.encrypted,
        messages,
    })
}

/// Removes one portable bundle folder after validating it is inside the
/// active portable root and named like a TabVault bundle.
#[tauri::command]
fn delete_portable_bundle(
    state: tauri::State<'_, AppState>,
    path: String,
) -> Result<(), String> {
    let vault_file = vault_path()?;
    let root = {
        let guard = db(&state)?;
        let db = vault(&guard)?;
        portable_root_for(&vault_file, &db.settings().portable_folder)?
    };
    std::fs::create_dir_all(&root).map_err(|e| e.to_string())?;
    let bundle = PathBuf::from(&path)
        .canonicalize()
        .map_err(|e| format!("bundle not found: {e}"))?;
    let root_canonical = root
        .canonicalize()
        .map_err(|e| format!("could not resolve portable bundles folder: {e}"))?;
    if !bundle.is_dir() || !bundle.starts_with(&root_canonical) {
        return Err("that folder is not inside TabVault's portable bundles folder".to_string());
    }
    let name = bundle
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    if !name.starts_with("tabvault-portable-") {
        return Err("that folder is not a TabVault portable bundle".to_string());
    }
    std::fs::remove_dir_all(&bundle).map_err(|e| format!("could not delete the bundle: {e}"))
}

#[tauri::command]
fn export_portable_bundle(
    state: tauri::State<'_, AppState>,
    passphrase: String,
) -> Result<PortableBundleOutcome, String> {
    let vault_file = vault_path()?;
    let guard = db(&state)?;
    let db = vault(&guard)?;
    let root = portable_root_for(&vault_file, &db.settings().portable_folder)?;
    create_portable_bundle(db, &vault_file, &root, &passphrase)
}

/// Shared import pipeline once a bundle folder has been located (either inside
/// the configured portable root or picked explicitly by the user).
fn import_portable_bundle_checked(
    state: &tauri::State<'_, AppState>,
    bundle: &Path,
    name: &str,
    passphrase: Option<String>,
    as_plaintext: bool,
) -> Result<RestoreBackupOutcome, String> {
    let vault_file = vault_path()?;
    let audit_action = if as_plaintext {
        "portable_import_plaintext"
    } else {
        "portable_import"
    };
    let manifest = read_portable_manifest(bundle)
        .ok_or_else(|| format!("'{name}' has no readable manifest.json"))?;
    if manifest.format != PORTABLE_FORMAT || manifest.version != PORTABLE_VERSION {
        return Err(format!(
            "'{name}' has an unsupported bundle format (expected {PORTABLE_FORMAT} v{PORTABLE_VERSION})"
        ));
    }
    let db_path = bundle.join("tabvault.db");
    if !db_path.is_file() {
        return Err(format!("'{name}' has no tabvault.db"));
    }
    let actual_size = std::fs::metadata(&db_path)
        .map(|m| m.len())
        .map_err(|e| format!("could not measure '{name}': {e}"))?;
    if actual_size != manifest.database_size {
        return Err(format!(
            "'{name}' failed validation: database is {actual_size} bytes, manifest says {}",
            manifest.database_size
        ));
    }
    let actual_hash = tv_core::crypto::blake3_file_hex(&db_path)
        .map_err(|e| format!("could not hash '{name}': {e}"))?;
    if actual_hash != manifest.database_blake3 {
        return Err(format!(
            "'{name}' failed validation: its database checksum does not match the manifest"
        ));
    }

    if !manifest.encrypted {
        if !can_open_vault_copy(&db_path, None) {
            return Err(format!(
                "'{name}' is marked plaintext but its database could not be opened"
            ));
        }
        return install_vault_file(&state, &db_path, None, true, audit_action);
    }

    // Recover the raw vault key: same-user DPAPI first, then the passphrase.
    let mut raw_key: Option<[u8; 32]> = None;
    if manifest.has_dpapi_key {
        let dpapi_path = bundle.join("key.dpapi");
        if let Ok(blob) = std::fs::read(&dpapi_path) {
            if let Ok(bytes) = tv_core::crypto::dpapi_unprotect(&blob) {
                if bytes.len() == 32 {
                    let mut arr = [0u8; 32];
                    arr.copy_from_slice(&bytes);
                    raw_key = Some(arr);
                }
            }
        }
    }
    if raw_key.is_none() {
        let pass = passphrase.as_deref().unwrap_or("").trim();
        if pass.is_empty() {
            return Err(format!(
                "'{name}' is encrypted with a key from another Windows user or machine (DPAPI could not unwrap it). Enter the bundle's passphrase to import it."
            ));
        }
        let pass_path = bundle.join("key.passphrase");
        if !manifest.has_passphrase_key || !pass_path.is_file() {
            return Err(format!(
                "'{name}' has no passphrase-protected key file; it can only be imported by the Windows user who exported it."
            ));
        }
        let bytes = std::fs::read(&pass_path)
            .map_err(|e| format!("could not read the passphrase key file: {e}"))?;
        raw_key = Some(
            tv_core::crypto::portable_key_unwrap(pass, &bytes)
                .map_err(|e| format!("the passphrase could not unwrap '{name}': {e}"))?,
        );
    }
    let raw = raw_key.unwrap_or([0u8; 32]);
    let key_hex = format!(
        "x{}",
        raw.iter().map(|b| format!("{b:02x}")).collect::<String>()
    );
    if !can_open_vault_copy(&db_path, Some(&key_hex)) {
        return Err(format!(
            "'{name}' was decrypted with the recovered key, but its database failed validation"
        ));
    }

    if as_plaintext {
        let temp_dir = vault_file
            .parent()
            .map(|p| p.join(format!(".tabvault-portable-plain-{}", tv_core::time::now_ms())))
            .ok_or_else(|| "vault path has no parent directory".to_string())?;
        let _ = std::fs::remove_dir_all(&temp_dir);
        std::fs::create_dir_all(&temp_dir).map_err(|e| e.to_string())?;
        let conversion = (|| -> Result<PathBuf, String> {
            let temp_db = temp_dir.join("tabvault.db");
            std::fs::copy(&db_path, &temp_db)
                .map_err(|e| format!("could not stage the bundle for decryption: {e}"))?;
            let dpapi_blob = tv_core::crypto::dpapi_protect(&raw)
                .map_err(|e| format!("could not wrap the key for decryption: {e}"))?;
            std::fs::write(temp_dir.join("key.dpapi"), dpapi_blob)
                .map_err(|e| format!("could not write the temporary key: {e}"))?;
            tv_core::db::encryption::disable_encryption(&temp_db)
                .map_err(|e| format!("could not convert the bundle to plaintext: {e}"))?;
            if !can_open_vault_copy(&temp_db, None) {
                return Err("the converted plaintext vault could not be opened".to_string());
            }
            Ok(temp_db)
        })();
        return match conversion {
            Ok(temp_db) => {
                let outcome = install_vault_file(
                    &state,
                    &temp_db,
                    None,
                    true,
                    "portable_import_plaintext",
                );
                let _ = std::fs::remove_dir_all(&temp_dir);
                outcome
            }
            Err(e) => {
                let _ = std::fs::remove_dir_all(&temp_dir);
                Err(e)
            }
        };
    }

    let dpapi_blob = tv_core::crypto::dpapi_protect(&raw)
        .map_err(|e| format!("could not re-wrap the bundle key for this Windows user: {e}"))?;
    install_vault_file(&state, &db_path, Some(&dpapi_blob), true, audit_action)
}

#[tauri::command]
fn import_portable_bundle(
    state: tauri::State<'_, AppState>,
    path: String,
    passphrase: Option<String>,
    as_plaintext: bool,
) -> Result<RestoreBackupOutcome, String> {
    let audit_action = if as_plaintext {
        "portable_import_plaintext"
    } else {
        "portable_import"
    };
    let outcome = (|| -> Result<RestoreBackupOutcome, String> {
        let vault_file = vault_path()?;
        let root = {
            let guard = db(&state)?;
            let db = vault(&guard)?;
            portable_root_for(&vault_file, &db.settings().portable_folder)?
        };
        std::fs::create_dir_all(&root).map_err(|e| e.to_string())?;
        let bundle = PathBuf::from(&path)
            .canonicalize()
            .map_err(|e| format!("bundle not found: {e}"))?;
        let root_canonical = root
            .canonicalize()
            .map_err(|e| format!("could not resolve portable bundles folder: {e}"))?;
        if !bundle.is_dir() || !bundle.starts_with(&root_canonical) {
            return Err("that folder is not inside TabVault's portable bundles folder".to_string());
        }
        let name = bundle
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "portable bundle".to_string());
        import_portable_bundle_checked(&state, &bundle, &name, passphrase, as_plaintext)
    })();
    if let Err(e) = &outcome {
        record_audit_failure(&state, audit_action, &path, e);
    }
    outcome
}

/// Imports a bundle the user picked directly, without requiring it to live
/// inside the configured portable root. The manifest, checksum, key and
/// database are validated exactly as for a listed bundle.
#[tauri::command]
fn import_portable_bundle_from(
    state: tauri::State<'_, AppState>,
    path: String,
    passphrase: Option<String>,
    as_plaintext: bool,
) -> Result<RestoreBackupOutcome, String> {
    let audit_action = if as_plaintext {
        "portable_import_plaintext"
    } else {
        "portable_import"
    };
    let outcome = (|| -> Result<RestoreBackupOutcome, String> {
        let bundle = PathBuf::from(&path)
            .canonicalize()
            .map_err(|e| format!("bundle folder not found: {e}"))?;
        if !bundle.is_dir() {
            return Err("that path is not a folder".to_string());
        }
        let name = bundle
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "portable bundle".to_string());
        import_portable_bundle_checked(&state, &bundle, &name, passphrase, as_plaintext)
    })();
    if let Err(e) = &outcome {
        record_audit_failure(&state, audit_action, &path, e);
    }
    outcome
}

// ---------------------------------------------------------------------------
// Scheduled portable bundles
// ---------------------------------------------------------------------------

const PORTABLE_WEEK_MS: i64 = 7 * 24 * 3600 * 1000;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PortableScheduleStatus {
    pub enabled: bool,
    pub keep: u32,
    pub has_passphrase: bool,
    pub last_run_ms: i64,
    pub next_run_ms: i64,
    pub last_error: String,
    pub last_bundle: String,
    pub folder: String,
}

fn portable_passphrase_file(vault_file: &Path) -> PathBuf {
    vault_file
        .parent()
        .map(|p| p.join("portable-passphrase.dpapi"))
        .unwrap_or_else(|| PathBuf::from("portable-passphrase.dpapi"))
}

fn read_portable_passphrase(vault_file: &Path) -> Option<String> {
    let blob = std::fs::read(portable_passphrase_file(vault_file)).ok()?;
    let raw = tv_core::crypto::dpapi_unprotect(&blob).ok()?;
    String::from_utf8(raw).ok()
}

fn store_portable_passphrase(vault_file: &Path, passphrase: &str) -> Result<(), String> {
    let blob = tv_core::crypto::dpapi_protect(passphrase.as_bytes())
        .map_err(|e| format!("could not protect the schedule passphrase with DPAPI: {e}"))?;
    std::fs::write(portable_passphrase_file(vault_file), blob)
        .map_err(|e| format!("could not save the schedule passphrase: {e}"))
}

fn portable_schedule_status_for(
    db: &Db,
    vault_file: &Path,
) -> Result<PortableScheduleStatus, String> {
    let settings = db.settings();
    let folder = portable_root_for(vault_file, &settings.portable_folder)?;
    let last_run_ms: i64 = db.get_setting("last_portable_ms");
    let next_run_ms = if settings.portable_schedule_weekly {
        if last_run_ms > 0 {
            last_run_ms + PORTABLE_WEEK_MS
        } else {
            tv_core::time::now_ms()
        }
    } else {
        0
    };
    Ok(PortableScheduleStatus {
        enabled: settings.portable_schedule_weekly,
        keep: settings.portable_keep,
        has_passphrase: portable_passphrase_file(vault_file).is_file(),
        last_run_ms,
        next_run_ms,
        last_error: db.get_setting::<String>("last_portable_error"),
        last_bundle: db.get_setting::<String>("last_portable_bundle"),
        folder: folder.display().to_string(),
    })
}

#[tauri::command]
fn portable_schedule_status(
    state: tauri::State<'_, AppState>,
) -> Result<PortableScheduleStatus, String> {
    let vault_file = vault_path()?;
    let guard = db(&state)?;
    let db = vault(&guard)?;
    portable_schedule_status_for(db, &vault_file)
}

/// Saves the weekly portable schedule. A non-empty passphrase replaces the
/// DPAPI-protected passphrase file outside the vault database.
#[tauri::command]
fn set_portable_schedule(
    state: tauri::State<'_, AppState>,
    enabled: bool,
    keep: u32,
    passphrase: Option<String>,
) -> Result<PortableScheduleStatus, String> {
    let vault_file = vault_path()?;
    let guard = db(&state)?;
    let db = vault(&guard)?;
    if let Some(p) = passphrase.as_deref() {
        let trimmed = p.trim();
        if !trimmed.is_empty() {
            if trimmed.chars().count() < 8 {
                return Err("Use at least 8 characters for the schedule passphrase.".to_string());
            }
            store_portable_passphrase(&vault_file, trimmed)?;
        }
    }
    if enabled && db.is_encrypted() && !portable_passphrase_file(&vault_file).is_file() {
        return Err(
            "Set a passphrase of at least 8 characters before enabling weekly portable bundles for an encrypted vault."
                .to_string(),
        );
    }
    let mut settings = db.settings();
    settings.portable_schedule_weekly = enabled;
    settings.portable_keep = keep.clamp(1, 365);
    db.set_settings(&settings).map_err(|e| e.to_string())?;
    portable_schedule_status_for(db, &vault_file)
}

/// Creates a scheduled-style portable bundle right now. Shared by the weekly
/// maintenance pass and the Settings "Run now" action; records the outcome in
/// the vault settings so the UI can report it.
fn run_scheduled_portable_bundle(
    db: &Db,
    vault_file: &Path,
) -> Result<PortableBundleOutcome, String> {
    let outcome = (|| -> Result<PortableBundleOutcome, String> {
        let settings = db.settings();
        let root = portable_root_for(vault_file, &settings.portable_folder)?;
        let passphrase = read_portable_passphrase(vault_file).unwrap_or_default();
        if db.is_encrypted() && passphrase.trim().chars().count() < 8 {
            return Err(
                "No schedule passphrase is stored. Enter one in Settings → Portable backup bundle and press Save passphrase."
                    .to_string(),
            );
        }
        let outcome = create_portable_bundle(db, vault_file, &root, &passphrase)?;
        let now = tv_core::time::now_ms();
        let _ = db.set_setting("last_portable_ms", &now);
        let _ = db.set_setting("last_portable_bundle", &outcome.path);
        let _ = db.set_setting("last_portable_error", &String::new());
        prune_portable_bundles(&root, settings.portable_keep as usize);
        Ok(outcome)
    })();
    if let Err(e) = &outcome {
        let _ = db.set_setting("last_portable_error", e);
    }
    outcome
}

#[tauri::command]
fn run_portable_bundle_now(
    state: tauri::State<'_, AppState>,
) -> Result<PortableBundleOutcome, String> {
    let vault_file = vault_path()?;
    let guard = db(&state)?;
    let db = vault(&guard)?;
    run_scheduled_portable_bundle(db, &vault_file)
}

/// Removes the stored schedule passphrase file outside the vault database.
#[tauri::command]
fn clear_portable_passphrase(
    state: tauri::State<'_, AppState>,
) -> Result<PortableScheduleStatus, String> {
    let vault_file = vault_path()?;
    let guard = db(&state)?;
    let db = vault(&guard)?;
    let path = portable_passphrase_file(&vault_file);
    if path.is_file() {
        std::fs::remove_file(&path)
            .map_err(|e| format!("could not remove the stored schedule passphrase: {e}"))?;
    }
    let settings = db.settings();
    if settings.portable_schedule_weekly && db.is_encrypted() {
        let _ = db.set_setting(
            "last_portable_error",
            &"No schedule passphrase is stored. Weekly bundles will fail until you save one.".to_string(),
        );
    } else {
        let _ = db.set_setting("last_portable_error", &String::new());
    }
    portable_schedule_status_for(db, &vault_file)
}

/// Keeps only the newest `keep` portable bundle folders in `root`.
fn prune_portable_bundles(root: &Path, keep: usize) {
    let Ok(entries) = std::fs::read_dir(root) else {
        return;
    };
    let mut dirs: Vec<(String, PathBuf)> = entries
        .filter_map(|e| e.ok())
        .filter(|e| e.path().is_dir())
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            if name.starts_with("tabvault-portable-") {
                Some((name, e.path()))
            } else {
                None
            }
        })
        .collect();
    dirs.sort_by(|a, b| a.0.cmp(&b.0));
    while dirs.len() > keep.max(1) {
        let (_, oldest) = dirs.remove(0);
        let _ = std::fs::remove_dir_all(oldest);
    }
}

/// Creates a weekly portable bundle when one is due. Errors are recorded in
/// the vault settings so the Settings screen can explain what happened.
fn run_portable_schedule_if_due(db: &Db, vault_file: &Path) {
    let settings = db.settings();
    if !settings.portable_schedule_weekly {
        return;
    }
    let now = tv_core::time::now_ms();
    let last: i64 = db.get_setting("last_portable_ms");
    if last > 0 && now - last < PORTABLE_WEEK_MS {
        return;
    }
    let _ = run_scheduled_portable_bundle(db, vault_file);
}

// ---------------------------------------------------------------------------
// Scheduled maintenance (integrity check / optional VACUUM)
// ---------------------------------------------------------------------------

const DAY_MS: i64 = 24 * 3600 * 1000;

/// Runs the opt-in daily integrity check and weekly VACUUM when due. Results
/// are recorded in the vault settings and surfaced in diagnostics.
fn run_scheduled_maintenance(db: &Db, now: i64) {
    let settings = db.settings();
    let mut integrity_failed = false;
    if settings.maintenance_integrity_daily {
        let last: i64 = db.get_setting("last_maintenance_integrity_ms");
        if last == 0 || now - last >= DAY_MS {
            let (ok, summary) = match db.integrity_check() {
                Ok(messages) => {
                    let ok = messages.len() == 1 && messages[0].eq_ignore_ascii_case("ok");
                    let summary = if ok {
                        "OK".to_string()
                    } else {
                        messages.into_iter().take(3).collect::<Vec<_>>().join("; ")
                    };
                    (ok, summary)
                }
                Err(e) => (false, e.to_string()),
            };
            if !ok {
                integrity_failed = true;
            }
            let _ = db.set_setting("last_maintenance_integrity_ms", &now);
            let _ = db.set_setting("last_maintenance_integrity_ok", &ok);
            let _ = db.set_setting("last_maintenance_integrity_message", &summary);
        }
    }
    if settings.maintenance_vacuum_weekly && !integrity_failed {
        let last: i64 = db.get_setting("last_maintenance_vacuum_ms");
        if last == 0 || now - last >= 7 * DAY_MS {
            let _ = db.checkpoint();
            match db.conn().execute_batch("VACUUM") {
                Ok(()) => {
                    let _ = db.checkpoint();
                    let _ = db.set_setting("last_maintenance_vacuum_ms", &now);
                    let _ = db.set_setting("last_vacuum_ms", &now);
                    let _ = db.set_setting("last_maintenance_vacuum_ok", &true);
                    let _ = db.set_setting("last_maintenance_vacuum_error", &String::new());
                }
                Err(e) => {
                    let _ = db.set_setting("last_maintenance_vacuum_ms", &now);
                    let _ = db.set_setting("last_maintenance_vacuum_ok", &false);
                    let _ = db.set_setting("last_maintenance_vacuum_error", &e.to_string());
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Diagnostics, maintenance and CSV exports
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VaultDiagnostics {
    pub vault_path: String,
    pub disk_usage_bytes: u64,
    pub file_size_bytes: u64,
    pub page_count: i64,
    pub page_size: i64,
    pub journal_mode: String,
    pub schema_version: i64,
    pub encrypted: bool,
    pub snapshots: i64,
    pub closed_tabs: i64,
    pub closed_windows: i64,
    pub pinned_sites: i64,
    pub import_batches: i64,
    pub integrity_ok: bool,
    pub integrity_messages: Vec<String>,
    pub last_retention_ms: i64,
    pub last_backup_ms: i64,
    pub last_vacuum_ms: i64,
    pub maintenance_integrity_daily: bool,
    pub maintenance_vacuum_weekly: bool,
    pub last_maintenance_integrity_ms: i64,
    pub last_maintenance_integrity_ok: bool,
    pub last_maintenance_integrity_message: String,
    pub last_maintenance_vacuum_ms: i64,
    pub last_maintenance_vacuum_ok: bool,
    pub last_maintenance_vacuum_error: String,
}

#[tauri::command]
fn diagnostics(state: tauri::State<'_, AppState>) -> Result<VaultDiagnostics, String> {
    let guard = db(&state)?;
    let db = vault(&guard)?;
    let conn = db.conn();
    let vault_file = vault_path()?;
    let count = |table: &str| -> i64 {
        conn.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
            .unwrap_or(0)
    };
    let page_count: i64 = conn
        .query_row("PRAGMA page_count", [], |r| r.get(0))
        .unwrap_or(0);
    let page_size: i64 = conn
        .query_row("PRAGMA page_size", [], |r| r.get(0))
        .unwrap_or(0);
    let journal_mode: String = conn
        .query_row("PRAGMA journal_mode", [], |r| r.get(0))
        .unwrap_or_default();
    let schema_version: i64 = conn
        .query_row("SELECT COALESCE(MAX(version), 0) FROM schema_migrations", [], |r| r.get(0))
        .unwrap_or(0);
    let integrity = db
        .integrity_check()
        .unwrap_or_else(|e| vec![e.to_string()]);
    let integrity_ok = integrity.len() == 1 && integrity[0].eq_ignore_ascii_case("ok");
    Ok(VaultDiagnostics {
        vault_path: vault_file.display().to_string(),
        disk_usage_bytes: db.disk_usage().unwrap_or(0),
        file_size_bytes: std::fs::metadata(&vault_file).map(|m| m.len()).unwrap_or(0),
        page_count,
        page_size,
        journal_mode,
        schema_version,
        encrypted: db.is_encrypted(),
        snapshots: count("snapshots"),
        closed_tabs: count("closed_tab_events"),
        closed_windows: count("closed_window_events"),
        pinned_sites: count("pinned_sites"),
        import_batches: count("import_batches"),
        integrity_ok,
        integrity_messages: if integrity_ok {
            Vec::new()
        } else {
            integrity.into_iter().take(50).collect()
        },
        last_retention_ms: db.get_setting::<i64>("last_retention_ms"),
        last_backup_ms: db.get_setting::<i64>("last_backup_ms"),
        last_vacuum_ms: db.get_setting::<i64>("last_vacuum_ms"),
        maintenance_integrity_daily: db.settings().maintenance_integrity_daily,
        maintenance_vacuum_weekly: db.settings().maintenance_vacuum_weekly,
        last_maintenance_integrity_ms: db.get_setting::<i64>("last_maintenance_integrity_ms"),
        last_maintenance_integrity_ok: db.get_setting::<bool>("last_maintenance_integrity_ok"),
        last_maintenance_integrity_message: db.get_setting::<String>("last_maintenance_integrity_message"),
        last_maintenance_vacuum_ms: db.get_setting::<i64>("last_maintenance_vacuum_ms"),
        last_maintenance_vacuum_ok: db.get_setting::<bool>("last_maintenance_vacuum_ok"),
        last_maintenance_vacuum_error: db.get_setting::<String>("last_maintenance_vacuum_error"),
    })
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VacuumOutcome {
    pub before_bytes: u64,
    pub after_bytes: u64,
    pub freed_bytes: u64,
}

/// Rebuilds the database file to reclaim free pages.
#[tauri::command]
fn vacuum_database(state: tauri::State<'_, AppState>) -> Result<VacuumOutcome, String> {
    let guard = db(&state)?;
    let db = vault(&guard)?;
    let before_bytes = db.disk_usage().unwrap_or(0);
    db.checkpoint().map_err(|e| e.to_string())?;
    db.conn()
        .execute_batch("VACUUM")
        .map_err(|e| format!("VACUUM failed: {e}"))?;
    db.checkpoint().map_err(|e| e.to_string())?;
    let after_bytes = db.disk_usage().unwrap_or(0);
    let _ = db.set_setting("last_vacuum_ms", &tv_core::time::now_ms());
    Ok(VacuumOutcome {
        before_bytes,
        after_bytes,
        freed_bytes: before_bytes.saturating_sub(after_bytes),
    })
}

fn csv_field(value: &str) -> String {
    if value.contains(',')
        || value.contains('"')
        || value.contains('\n')
        || value.contains('\r')
    {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.to_string()
    }
}

#[tauri::command]
fn export_csv(state: tauri::State<'_, AppState>) -> Result<String, String> {
    let guard = db(&state)?;
    let db = vault(&guard)?;
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
    let path = exports_dir()?.join(format!("tabvault-closed-tabs-{stamp}.csv"));
    let mut stmt = db
        .conn()
        .prepare(
            "SELECT url, title, pinned, browser, profile, closed_ms, group_name,
                    active_ms, visit_count, source, confidence, window_event_id,
                    source_batch_id
             FROM closed_tab_events ORDER BY closed_ms DESC",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)? != 0,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, i64>(5)?,
                r.get::<_, Option<String>>(6)?,
                r.get::<_, i64>(7)?,
                r.get::<_, i64>(8)?,
                r.get::<_, String>(9)?,
                r.get::<_, String>(10)?,
                r.get::<_, Option<i64>>(11)?,
                r.get::<_, Option<i64>>(12)?,
            ))
        })
        .map_err(|e| e.to_string())?;
    let mut out = String::from(
        "url,title,pinned,browser,profile,closedMs,groupName,activeMs,visitCount,source,confidence,windowEventId,sourceBatchId\n",
    );
    for row in rows {
        let (
            url,
            title,
            pinned,
            browser,
            profile,
            closed_ms,
            group_name,
            active_ms,
            visit_count,
            source,
            confidence,
            window_id,
            batch_id,
        ) = row.map_err(|e| e.to_string())?;
        let fields = [
            csv_field(&url),
            csv_field(&title),
            pinned.to_string(),
            csv_field(&browser),
            csv_field(&profile),
            closed_ms.to_string(),
            csv_field(group_name.as_deref().unwrap_or("")),
            active_ms.to_string(),
            visit_count.to_string(),
            csv_field(&source),
            csv_field(&confidence),
            window_id.map(|v| v.to_string()).unwrap_or_default(),
            batch_id.map(|v| v.to_string()).unwrap_or_default(),
        ];
        out.push_str(&fields.join(","));
        out.push('\n');
    }
    std::fs::write(&path, out).map_err(|e| e.to_string())?;
    Ok(path.display().to_string())
}

#[tauri::command]
fn export_closed_view_csv(
    state: tauri::State<'_, AppState>,
    mut filter: query::ClosedTabFilter,
    sort: Option<String>,
) -> Result<String, String> {
    let guard = db(&state)?;
    let db = vault(&guard)?;
    filter.limit = Some(10_000);
    filter.offset = Some(0);
    let page = query::list_closed_tabs(db.conn(), &filter).map_err(|e| e.to_string())?;
    let mut rows = page.rows;
    match sort.as_deref() {
        Some("oldest") => rows.sort_by_key(|r| r.closed_ms),
        Some("title") => rows.sort_by(|a, b| {
            let at = if a.title.is_empty() { &a.domain } else { &a.title };
            let bt = if b.title.is_empty() { &b.domain } else { &b.title };
            at.to_lowercase().cmp(&bt.to_lowercase())
        }),
        Some("domain") => rows.sort_by(|a, b| {
            a.domain
                .to_lowercase()
                .cmp(&b.domain.to_lowercase())
                .then(b.closed_ms.cmp(&a.closed_ms))
        }),
        Some("active") => rows.sort_by(|a, b| {
            b.active_ms
                .cmp(&a.active_ms)
                .then(b.closed_ms.cmp(&a.closed_ms))
        }),
        _ => rows.sort_by(|a, b| b.closed_ms.cmp(&a.closed_ms).then(b.id.cmp(&a.id))),
    }
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
    let path = exports_dir()?.join(format!("tabvault-closed-view-{stamp}.csv"));
    let mut out = String::from(
        "url,title,pinned,browser,profile,closedMs,groupName,activeMs,visitCount,source,confidence,windowEventId,sourceBatchId\n",
    );
    for row in &rows {
        let fields = [
            csv_field(&row.url),
            csv_field(&row.title),
            row.pinned.to_string(),
            csv_field(&row.browser),
            csv_field(&row.profile),
            row.closed_ms.to_string(),
            csv_field(row.group_name.as_deref().unwrap_or("")),
            row.active_ms.to_string(),
            row.visit_count.to_string(),
            csv_field(&row.source),
            csv_field(&row.confidence),
            row.window_event_id.map(|v| v.to_string()).unwrap_or_default(),
            row.source_batch_id.map(|v| v.to_string()).unwrap_or_default(),
        ];
        out.push_str(&fields.join(","));
        out.push('\n');
    }
    std::fs::write(&path, out).map_err(|e| e.to_string())?;
    Ok(path.display().to_string())
}

#[tauri::command]
fn export_snapshots_csv(state: tauri::State<'_, AppState>) -> Result<String, String> {
    let guard = db(&state)?;
    let db = vault(&guard)?;
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
    let path = exports_dir()?.join(format!("tabvault-snapshots-{stamp}.csv"));
    let mut stmt = db
        .conn()
        .prepare(
            "SELECT id, taken_ms, browser, profile, tab_count, window_count,
                    reason, recovery_point, dropped_count
             FROM snapshots ORDER BY taken_ms DESC",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, i64>(4)?,
                r.get::<_, i64>(5)?,
                r.get::<_, String>(6)?,
                r.get::<_, i64>(7)? != 0,
                r.get::<_, i64>(8)?,
            ))
        })
        .map_err(|e| e.to_string())?;
    let mut out = String::from(
        "id,takenMs,browser,profile,tabCount,windowCount,reason,recoveryPoint,droppedCount\n",
    );
    for row in rows {
        let (
            id,
            taken_ms,
            browser,
            profile,
            tab_count,
            window_count,
            reason,
            recovery_point,
            dropped_count,
        ) = row.map_err(|e| e.to_string())?;
        let fields = [
            id.to_string(),
            taken_ms.to_string(),
            csv_field(&browser),
            csv_field(&profile),
            tab_count.to_string(),
            window_count.to_string(),
            csv_field(&reason),
            recovery_point.to_string(),
            dropped_count.to_string(),
        ];
        out.push_str(&fields.join(","));
        out.push('\n');
    }
    std::fs::write(&path, out).map_err(|e| e.to_string())?;
    Ok(path.display().to_string())
}

/// Writes the whole pinned-site history (pin dates, counts, groups, current
/// state) into exports/ as CSV, one row per site.
#[tauri::command]
fn export_pinned_csv(state: tauri::State<'_, AppState>) -> Result<String, String> {
    let guard = db(&state)?;
    let db = vault(&guard)?;
    let sites = query::list_pinned_sites(db.conn(), None).map_err(|e| e.to_string())?;
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
    let path = exports_dir()?.join(format!("tabvault-pinned-{stamp}.csv"));
    let mut out = String::from(
        "id,browser,profile,domain,title,url,firstPinnedMs,lastPinnedMs,pinCount,currentlyPinned,groupName,groupColor\n",
    );
    for site in &sites {
        let fields = [
            site.id.to_string(),
            csv_field(&site.browser),
            csv_field(&site.profile),
            csv_field(&site.domain),
            csv_field(&site.title),
            csv_field(&site.url),
            site.first_pinned_ms.to_string(),
            site.last_pinned_ms.to_string(),
            site.pin_count.to_string(),
            site.currently_pinned.to_string(),
            csv_field(site.group_name.as_deref().unwrap_or("")),
            csv_field(site.group_color.as_deref().unwrap_or("")),
        ];
        out.push_str(&fields.join(","));
        out.push('\n');
    }
    std::fs::write(&path, out).map_err(|e| e.to_string())?;
    Ok(path.display().to_string())
}

#[tauri::command]
fn export_snapshot_csv(
    state: tauri::State<'_, AppState>,
    snapshot_id: i64,
) -> Result<String, String> {
    let guard = db(&state)?;
    let db = vault(&guard)?;
    let snap = query::snapshot_detail(db.conn(), snapshot_id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "snapshot not found".to_string())?;
    let (taken_ms, reason, recovery_point) = db
        .conn()
        .query_row(
            "SELECT taken_ms, reason, recovery_point FROM snapshots WHERE id = ?1",
            [snapshot_id],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, i64>(2)? != 0,
                ))
            },
        )
        .map_err(|_| "snapshot not found".to_string())?;
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
    let path = exports_dir()?.join(format!("tabvault-snapshot-{snapshot_id}-{stamp}.csv"));
    let mut out = String::from(
        "snapshotId,takenMs,browser,profile,reason,recoveryPoint,windowId,windowFocused,windowIncognito,tabIndex,url,title,pinned,groupName,groupColor,activeMs,visitCount,incognito,source,confidence\n",
    );
    for window in &snap.windows {
        for tab in &window.tabs {
            let fields = [
                snapshot_id.to_string(),
                taken_ms.to_string(),
                csv_field(&snap.browser),
                csv_field(&snap.profile),
                csv_field(&reason),
                recovery_point.to_string(),
                csv_field(&window.window_id),
                window.focused.to_string(),
                window.incognito.to_string(),
                tab.tab_index.to_string(),
                csv_field(&tab.url),
                csv_field(&tab.title),
                tab.pinned.to_string(),
                csv_field(tab.group_name.as_deref().unwrap_or("")),
                csv_field(tab.group_color.as_deref().unwrap_or("")),
                tab.active_ms.to_string(),
                tab.visit_count.to_string(),
                tab.incognito.to_string(),
                csv_field(tab.source.as_str()),
                csv_field(tab.confidence.as_str()),
            ];
            out.push_str(&fields.join(","));
            out.push('\n');
        }
    }
    std::fs::write(&path, out).map_err(|e| e.to_string())?;
    Ok(path.display().to_string())
}

mod commands_import;

use commands_import::{detect_profiles, import_history_file, import_session_file};

// ---------------------------------------------------------------------------
// Tray and global hotkey
// ---------------------------------------------------------------------------

fn show_main_window(app: &tauri::AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

fn toggle_pause_from_ui(_app: &tauri::AppHandle) -> bool {
    let Ok(path) = vault_path() else {
        return false;
    };
    let Ok(db) = open_vault(&path) else {
        return false;
    };
    let mut settings = db.settings();
    settings.recording_paused = !settings.recording_paused;
    let _ = db.set_settings(&settings);
    settings.recording_paused
}

#[cfg(windows)]
fn spawn_hotkey_thread(tx: std::sync::mpsc::Sender<()>) {
    std::thread::spawn(move || {
        // Ctrl+Alt+R: restore the most recently closed window.
        unsafe {
            use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
            use windows_sys::Win32::UI::WindowsAndMessaging::*;
            use windows_sys::Win32::Foundation::GetLastError;

            const HOTKEY_ID: i32 = 0x5456; // "TV"
            const WM_HOTKEY: u32 = 0x0312;
            if RegisterHotKey(std::ptr::null_mut(), HOTKEY_ID, MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, 0x52 /* 'R' */) == 0 {
                eprintln!("[tabvault] could not register Ctrl+Alt+R (error {})", GetLastError());
                return;
            }
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                if msg.message == WM_HOTKEY && msg.wParam == HOTKEY_ID as usize {
                    let _ = tx.send(());
                }
            }
            UnregisterHotKey(std::ptr::null_mut(), HOTKEY_ID);
        }
    });
}

pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            // Open (and migrate) the vault at startup so problems surface at
            // boot rather than on first UI interaction.
            let path = vault_path().map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;
            let db = open_vault(&path)
                .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e.to_string()))?;
            let _ = db.integrity_check();
            let paused_at_start = db.settings().recording_paused;
            app.manage(AppState {
                db: Mutex::new(Some(db)),
                last_restore: Mutex::new(None),
            });

            // Autostart registers `tabvault.exe --minimized`; honour it by
            // starting in the tray without flashing the window.
            if std::env::args().any(|a| a == "--minimized" || a == "--tray") {
                if let Some(window) = app.get_webview_window("main") {
                    let _ = window.hide();
                }
            }

            // Auto-maintenance: check at boot and then hourly. Retention runs
            // once a day (or immediately on first boot), and daily backup is
            // taken when the last copy is older than 24h. Both run on their own
            // connection so the UI thread never blocks on I/O.
            std::thread::spawn(|| {
                loop {
                    if let Ok(path) = vault_path() {
                        if let Ok(db) = open_vault(&path) {
                            let settings = db.settings();
                            let now = tv_core::time::now_ms();
                            let last_retention: i64 = db
                                .conn()
                                .query_row(
                                    "SELECT COALESCE(MAX(CAST(value AS INTEGER)), 0) FROM settings WHERE key = 'last_retention_ms'",
                                    [],
                                    |r| r.get::<_, i64>(0),
                                )
                                .unwrap_or(0);
                            if now - last_retention >= 24 * 3600 * 1000 {
                                if write::apply_retention(&db, now).is_ok() {
                                    let _ = db.set_setting("last_retention_ms", &now);
                                }
                            }
                            if settings.daily_backup {
                                let last_backup: i64 = db
                                    .conn()
                                    .query_row(
                                        "SELECT COALESCE(MAX(CAST(value AS INTEGER)), 0) FROM settings WHERE key = 'last_backup_ms'",
                                        [],
                                        |r| r.get::<_, i64>(0),
                                    )
                                    .unwrap_or(0);
                                if now - last_backup >= 24 * 3600 * 1000 {
                                    let backup_dir = path
                                        .parent()
                                        .map(|p| p.join("backups"))
                                        .unwrap_or_else(|| PathBuf::from("."));
                                    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
                                    let dest = backup_dir.join(format!("tabvault-{stamp}.db"));
                                    if write::backup_database(&db, &dest).is_ok() {
                                        let _ = db.set_setting("last_backup_ms", &now);
                                        prune_backups(&backup_dir, settings.backup_keep as usize);
                                    }
                                }
                            }
                            run_portable_schedule_if_due(&db, &path);
                            run_scheduled_maintenance(&db, now);
                        }
                    }
                    std::thread::sleep(std::time::Duration::from_secs(3600));
                }
            });

            // Tray icon with the essentials.
            let open_item = tauri::menu::MenuItemBuilder::with_id("open", "Open TabVault").build(app)?;
            let recent_item = tauri::menu::MenuItemBuilder::with_id("recent", "Recently Closed").build(app)?;
            let restore_item = tauri::menu::MenuItemBuilder::with_id("restore_last", "Restore Last Closed Window (Ctrl+Alt+R)").build(app)?;
            let repin_item = tauri::menu::MenuItemBuilder::with_id("restore_pins", "Re-pin current pinned tabs").build(app)?;
            let sep = tauri::menu::PredefinedMenuItem::separator(app)?;
            let pause_item = tauri::menu::MenuItemBuilder::with_id(
                "pause",
                if paused_at_start { "Resume Recording" } else { "Pause Recording" },
            )
            .build(app)?;
            let quit_item = tauri::menu::MenuItemBuilder::with_id("quit", "Quit TabVault").build(app)?;
            let menu = tauri::menu::MenuBuilder::new(app)
                .items(&[&open_item, &recent_item, &restore_item, &repin_item, &sep, &pause_item, &quit_item])
                .build()?;

            let mut tray_builder = tauri::tray::TrayIconBuilder::with_id("main")
                .menu(&menu)
                .tooltip("TabVault — your tabs are protected")
                .on_menu_event(|app, event| {
                    match event.id.as_ref() {
                        "open" => show_main_window(app),
                        "recent" => {
                            show_main_window(app);
                            // The React shell listens for this and switches screens.
                            let _ = app.emit("navigate", "recently");
                        }
                        "restore_last" => {
                            let _ = (|| {
                                let path = vault_path().ok()?;
                                let db = open_vault(&path).ok()?;
                                restore_last_closed_window_impl(&db).ok()?;
                                Some(())
                            })();
                        }
                        "restore_pins" => {
                            let _ = (|| {
                                let path = vault_path().ok()?;
                                let db = open_vault(&path).ok()?;
                                repin_impl(
                                    &db,
                                    RestoreMode::default(),
                                    "current",
                                )
                                .ok()?;
                                Some(())
                            })();
                        }
                        "pause" => {
                            let paused = toggle_pause_from_ui(app);
                            sync_tray_pause_menu(app, paused);
                            // Let an open window update its paused indicator immediately.
                            let _ = app.emit("settings-changed", paused);
                        }
                        "quit" => app.exit(0),
                        _ => {}
                    }
                })
                .on_tray_icon_event(|tray, event| {
                    if let tauri::tray::TrayIconEvent::Click {
                        button: tauri::tray::MouseButton::Left,
                        button_state: tauri::tray::MouseButtonState::Up,
                        ..
                    } = event
                    {
                        let app = tray.app_handle().clone();
                        show_main_window(&app);
                    }
                });
            if let Some(icon) = app.default_window_icon() {
                tray_builder = tray_builder.icon(icon.clone());
            }
            let tray = tray_builder.build(app)?;
            let _ = tray;

            // System-wide Ctrl+Alt+R hotkey drives the restore too.
            #[cfg(windows)]
            {
                let (tx, rx) = std::sync::mpsc::channel::<()>();
                spawn_hotkey_thread(tx);
                std::thread::spawn(move || {
                    while rx.recv().is_ok() {
                        let path = match vault_path() {
                            Ok(p) => p,
                            Err(_) => continue,
                        };
                        if let Ok(db) = open_vault(&path) {
                            let _ = restore_last_closed_window_impl(&db);
                        }
                    }
                });
            }

            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                if window.label() != "main" {
                    return;
                }
                let minimise = vault_path()
                    .ok()
                    .and_then(|path| open_vault(&path).ok())
                    .map(|db| db.settings().minimise_to_tray)
                    .unwrap_or(false);
                if minimise {
                    // Closing the window keeps TabVault in the tray; Quit from
                    // the tray menu exits explicitly.
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            dashboard,
            overview,
            snapshot_now,
            import_batches,
            import_batch_counts,
            undo_import_batch,
            activity_by_day,
            stat_browsers,
            snapshot_browsers,
            browser_profiles,
            recently_closed,
            closed_windows,
            closed_window_tabs,
            restore_tabs,
            restore_window,
            restore_snapshot,
            restore_snapshot_window,
            restore_snapshot_tab,
            compare_snapshots,
            export_comparison,
            restore_last_closed_window,
            restore_pinned_site,
            restore_pinned_sites,
            recent_restore_requests,
            timeline,
            snapshot_detail,
            search_snapshots,
            timeline_changes,
            top_sites,
            pinned_vault,
            repin_all,
            global_search,
            settings_get,
            settings_set,
            settings_reset,
            pause_toggle,
            add_sensitive_exclusions,
            retention_run,
            retention_preview,
            backup_now,
            list_backups,
            restore_backup,
            last_restore_info,
            undo_last_restore,
            verify_backup,
            preview_backup,
            delete_backup,
            open_backups_folder,
            audit_log,
            clear_audit_log,
            export_audit_log,
            export_audit_csv,
            export_settings,
            list_settings_exports,
            preview_settings_import,
            apply_settings_import,
            list_portable_bundles,
            export_portable_bundle,
            import_portable_bundle,
            import_portable_bundle_from,
            portable_schedule_status,
            set_portable_schedule,
            run_portable_bundle_now,
            clear_portable_passphrase,
            open_portable_folder,
            verify_portable_bundle,
            delete_portable_bundle,
            diagnostics,
            vacuum_database,
            export_csv,
            export_closed_view_csv,
            export_snapshots_csv,
            export_pinned_csv,
            export_snapshot_csv,
            open_data_folder,
            open_folder,
            pick_folder,
            export_json,
            export_html,
            export_open_folder,
            import_seed,
            set_encryption,
            open_url,
            detect_profiles,
            import_session_file,
            import_history_file,
        ])
        .run(tauri::generate_context!())
        .expect("error while running TabVault");
}

