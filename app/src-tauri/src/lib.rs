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
) -> Result<Vec<query::DayActivity>, String> {
    let guard = db(&state)?;
    let db = vault(&guard)?;
    query::daily_activity(db.conn(), days.unwrap_or(30), tv_core::time::now_ms())
        .map_err(|e| e.to_string())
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
    let before = comparison_side(db.conn(), before_id)?;
    let after = comparison_side(db.conn(), after_id)?;
    let before_detail = query::snapshot_detail(db.conn(), before_id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "the before snapshot was not found".to_string())?;
    let after_detail = query::snapshot_detail(db.conn(), after_id)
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

// ---------------------------------------------------------------------------
// Most used, pinned vault, search
// ---------------------------------------------------------------------------

#[tauri::command]
fn top_sites(
    state: tauri::State<'_, AppState>,
    window: String,
    metric: String,
    limit: Option<u32>,
) -> Result<Vec<query::SiteStatRow>, String> {
    let guard = db(&state)?;
    let db = vault(&guard)?;
    query::top_sites(db.conn(), &window, &metric, limit.unwrap_or(50)).map_err(|e| e.to_string())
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

#[tauri::command]
fn restore_backup(
    state: tauri::State<'_, AppState>,
    path: String,
) -> Result<RestoreBackupOutcome, String> {
    let vault = vault_path()?;
    let dir = backups_dir_for(&vault);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let requested = PathBuf::from(&path);
    let requested = requested.canonicalize().map_err(|e| format!("backup not found: {e}"))?;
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

    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S-%3f");
    let staging = vault
        .parent()
        .map(|p| p.join(format!(".vault-restore-{}.db", tv_core::time::now_ms())))
        .ok_or_else(|| "vault path has no parent directory".to_string())?;
    let _ = std::fs::remove_file(&staging);
    std::fs::copy(&requested, &staging)
        .map_err(|e| format!("could not stage the backup: {e}"))?;

    let outcome = (|| -> Result<RestoreBackupOutcome, String> {
        let mut guard = state.db.lock().map_err(|_| "database lock poisoned".to_string())?;
        let safety_name = format!("tabvault-pre-restore-{stamp}.db");
        let safety_path = dir.join(&safety_name);
        let safety_key = safety_path.with_extension("key.dpapi");
        let key_path = key_file_for(&vault);

        // 1. Keep the current vault safe before touching anything.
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
            let reopened = open_vault(&vault).map_err(|e2| e2.to_string());
            if let Ok(db) = reopened {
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
            // Put the previous vault back from the safety copy.
            let rollback_ok = std::fs::copy(&safety_path, &vault).is_ok();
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

        // 3. Handle key.dpapi together with the database format.
        if probe.encrypted {
            if !key_path.is_file() {
                // The probe decrypted it, so the key must have disappeared in between.
                let _ = std::fs::remove_file(&vault);
                let _ = std::fs::copy(&safety_path, &vault);
                if safety_key.is_file() {
                    let _ = std::fs::copy(&safety_key, &key_path);
                }
                if let Ok(db) = open_vault(&vault) {
                    *guard = Some(db);
                }
                return Err("the vault key disappeared during restore; the previous vault was put back".into());
            }
        } else if key_path.is_file() {
            // Restoring a plaintext backup: key.dpapi must not make open_vault
            // treat the plaintext file as encrypted.
            if let Err(e) = std::fs::remove_file(&key_path) {
                let _ = std::fs::remove_file(&vault);
                let _ = std::fs::copy(&safety_path, &vault);
                if safety_key.is_file() {
                    let _ = std::fs::copy(&safety_key, &key_path);
                }
                if let Ok(db) = open_vault(&vault) {
                    *guard = Some(db);
                }
                return Err(format!(
                    "could not remove the old key.dpapi ({e}); the previous vault was put back"
                ));
            }
        }

        // 4. Reopen and verify. On failure, put the safety copy back.
        match open_vault(&vault) {
            Ok(new_db) => {
                let mut settings = new_db.settings();
                settings.encryption_enabled = probe.encrypted;
                let _ = new_db.set_settings(&settings);
                let _ = new_db.checkpoint();
                *guard = Some(new_db);
                Ok(RestoreBackupOutcome {
                    restored: requested.display().to_string(),
                    safety_backup: safety_path.display().to_string(),
                    encrypted: probe.encrypted,
                })
            }
            Err(e) => {
                let _ = std::fs::remove_file(&vault);
                remove_vault_sidecars(&vault);
                let rolled_back = std::fs::copy(&safety_path, &vault).is_ok();
                if safety_key.is_file() {
                    let _ = std::fs::copy(&safety_key, &key_path);
                } else if !probe.encrypted {
                    let _ = std::fs::remove_file(&key_path);
                }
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
            import_batches,
            import_batch_counts,
            undo_import_batch,
            activity_by_day,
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
            restore_last_closed_window,
            restore_pinned_site,
            recent_restore_requests,
            timeline,
            snapshot_detail,
            top_sites,
            pinned_vault,
            repin_all,
            global_search,
            settings_get,
            settings_set,
            pause_toggle,
            add_sensitive_exclusions,
            retention_run,
            retention_preview,
            backup_now,
            list_backups,
            restore_backup,
            open_data_folder,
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

