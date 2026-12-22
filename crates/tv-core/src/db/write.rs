//! Write-side database operations.
//!
//! The native host "ingests" a full browser state. To keep the extension dumb
//! (and this logic unit-testable), all decision-making lives here in Rust:
//! fingerprint dedupe, closed-tab detection, recovery points and pinned-vault
//! bookkeeping.
//!
//! A "state" is one browser profile's complete picture at one instant. The
//! stored `live_state` row lets the host survive its own restart: the previous
//! state is read from the database, not from any process's memory.
//!
//! History note: `closed_window_events` and `closed_tab_events` are PERMANENT —
//! retention never deletes them.

use crate::db::{url_key, url_words, Db};
use crate::error::Result;
use crate::model::{
    BrowserSnapshot, Confidence, Settings, SnapshotMeta, SnapshotReason, Source, TabRecord,
};
use crate::retention;
use crate::snapshot;
use crate::time::now_ms;
use crate::url_util;
use rusqlite::{Connection, OptionalExtension};
use std::collections::BTreeMap;
use std::path::Path;

// ---------------------------------------------------------------------------
// Result types
// ---------------------------------------------------------------------------

/// What happened as a result of an ingest call.
#[derive(Debug, Clone, PartialEq)]
pub enum IngestOutcome {
    /// Settings pause recording; nothing was written.
    Paused,
    /// State identical to the stored one; no new snapshot row.
    Unchanged { snapshot_id: i64 },
    /// A new snapshot was stored.
    Stored {
        snapshot_id: i64,
        fingerprint: String,
        tabs_removed: usize,
        recovery_point: bool,
    },
}

/// Payload for a closed-tab event derived from a removed tab.
#[derive(Debug, Clone)]
pub struct ClosedTabRecord {
    pub browser: String,
    pub profile: String,
    pub url: String,
    pub title: String,
    pub favicon: Option<String>,
    pub pinned: bool,
    pub tab_index: i64,
    pub window_id: String,
    pub group_name: Option<String>,
    pub group_color: Option<String>,
    pub opened_ms: Option<i64>,
    pub closed_ms: i64,
    pub last_active_ms: Option<i64>,
    pub active_ms: i64,
    pub visit_count: i64,
    pub part_of_closed_window: bool,
    pub source: Source,
    pub confidence: Confidence,
}

impl ClosedTabRecord {
    /// Normalised key for de-duplication and grouping by page.
    pub fn key(&self) -> String {
        url_key(&self.url)
    }
}

fn tab_to_closed_record(
    tab: &TabRecord,
    browser: &str,
    profile: &str,
    closed_ms: i64,
    part_of_closed_window: bool,
) -> ClosedTabRecord {
    ClosedTabRecord {
        browser: browser.to_string(),
        profile: profile.to_string(),
        url: tab.url.clone(),
        title: tab.title.clone(),
        favicon: tab.favicon.clone(),
        pinned: tab.pinned,
        tab_index: tab.tab_index,
        window_id: tab.window_id.clone(),
        group_name: tab.group_name.clone(),
        group_color: tab.group_color.clone(),
        opened_ms: tab.opened_ms,
        closed_ms,
        last_active_ms: tab.last_active_ms,
        active_ms: tab.active_ms,
        visit_count: tab.visit_count,
        part_of_closed_window,
        source: tab.source,
        confidence: tab.confidence,
    }
}

// ---------------------------------------------------------------------------
// Search index
// ---------------------------------------------------------------------------

/// Upserts one page into the deduplicated search index.
///
/// `doc_key = browser|profile|url_key`; the FTS mirror is maintained by the
/// triggers declared in migration 1.
#[allow(clippy::too_many_arguments)]
pub fn search_docs_upsert(
    conn: &Connection,
    browser: &str,
    profile: &str,
    url: &str,
    title: &str,
    kind: &str,
    pinned: bool,
    visit_count: i64,
    active_ms: i64,
    last_seen_ms: i64,
) -> Result<()> {
    let ukey = url_key(url);
    if ukey.is_empty() {
        return Ok(());
    }
    let domain = url_util::registrable_domain(url);
    let key = format!("{browser}|{profile}|{ukey}");
    conn.execute(
        "INSERT INTO search_docs (doc_key, browser, profile, url, url_key, title, domain, url_words, kind, pinned, visit_count, active_ms, last_seen_ms)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)
         ON CONFLICT(doc_key) DO UPDATE SET
            title = CASE WHEN excluded.title <> '' THEN excluded.title ELSE search_docs.title END,
            url = CASE WHEN search_docs.url = '' THEN excluded.url ELSE search_docs.url END,
            pinned = MAX(search_docs.pinned, excluded.pinned),
            visit_count = search_docs.visit_count + excluded.visit_count,
            active_ms = search_docs.active_ms + excluded.active_ms,
            last_seen_ms = MAX(search_docs.last_seen_ms, excluded.last_seen_ms)",
        rusqlite::params![
            key,
            browser,
            profile,
            url,
            ukey,
            title,
            domain,
            url_words(url),
            kind,
            pinned as i64,
            visit_count,
            active_ms,
            last_seen_ms,
        ],
    )?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Visit statistics
// ---------------------------------------------------------------------------

/// Adds (or, for history imports, replaces with the higher known value) one
/// day's visits in the daily rollup used by "Most Used" period filters.
#[allow(clippy::too_many_arguments)]
fn upsert_visit_daily(
    conn: &Connection,
    browser: &str,
    profile: &str,
    url_key: &str,
    day_ms: i64,
    visit_increment: i64,
    active_increment_ms: i64,
    replace: bool,
) -> Result<()> {
    if url_key.is_empty() || (visit_increment <= 0 && active_increment_ms <= 0) {
        return Ok(());
    }
    let conflict = if replace {
        "visit_count = MAX(visit_daily.visit_count, excluded.visit_count),
         active_ms = MAX(visit_daily.active_ms, excluded.active_ms)"
    } else {
        "visit_count = visit_daily.visit_count + excluded.visit_count,
         active_ms = visit_daily.active_ms + excluded.active_ms"
    };
    conn.execute(
        &format!(
            "INSERT INTO visit_daily (browser, profile, url_key, day_ms, visit_count, active_ms)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(browser, profile, url_key, day_ms) DO UPDATE SET {conflict}"
        ),
        rusqlite::params![
            browser,
            profile,
            url_key,
            day_ms,
            visit_increment,
            active_increment_ms,
        ],
    )?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub fn upsert_visit_stats(
    conn: &Connection,
    browser: &str,
    profile: &str,
    url: &str,
    title: &str,
    favicon: Option<&str>,
    visit_increment: i64,
    active_increment_ms: i64,
    first_seen_ms: i64,
    last_seen_ms: i64,
    pinned: bool,
) -> Result<()> {
    let ukey = url_key(url);
    if ukey.is_empty() {
        return Ok(());
    }
    let domain = url_util::registrable_domain(url);
    conn.execute(
        "INSERT INTO visit_stats (browser, profile, domain, url, url_key, title, favicon, visit_count, active_ms, first_seen_ms, last_seen_ms, pinned)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
         ON CONFLICT(browser, profile, url_key) DO UPDATE SET
            title = CASE WHEN excluded.title <> '' THEN excluded.title ELSE visit_stats.title END,
            favicon = COALESCE(excluded.favicon, visit_stats.favicon),
            domain = excluded.domain,
            visit_count = visit_stats.visit_count + excluded.visit_count,
            active_ms = visit_stats.active_ms + excluded.active_ms,
            last_seen_ms = MAX(visit_stats.last_seen_ms, excluded.last_seen_ms),
            pinned = MAX(visit_stats.pinned, excluded.pinned)",
        rusqlite::params![
            browser,
            profile,
            domain,
            url,
            ukey,
            title,
            favicon,
            visit_increment,
            active_increment_ms,
            first_seen_ms,
            last_seen_ms,
            pinned as i64,
        ],
    )?;
    upsert_visit_daily(
        conn,
        browser,
        profile,
        &ukey,
        crate::time::local_day_start_ms(last_seen_ms),
        visit_increment,
        active_increment_ms,
        false,
    )?;
    Ok(())
}

/// Sets (rather than adds) visit counts from a historic source, e.g. a
/// browser's history database. Used by the history importer.
///
/// History databases expose only a total count and the last visit time, not a
/// per-visit timeline, so the total is attributed to the last-seen day in the
/// daily rollup. Re-importing the same file takes the maximum instead of
/// inflating today's numbers.
#[allow(clippy::too_many_arguments)]
pub fn seed_visit_stats(
    conn: &Connection,
    browser: &str,
    profile: &str,
    url: &str,
    title: &str,
    visit_count: i64,
    last_seen_ms: Option<i64>,
    first_seen_ms: Option<i64>,
) -> Result<()> {
    let ukey = url_key(url);
    if ukey.is_empty() || visit_count <= 0 || snapshot::should_skip_url(url, &[]) {
        return Ok(());
    }
    let domain = url_util::registrable_domain(url);
    let last_seen = last_seen_ms.unwrap_or_else(now_ms);
    let first_seen = first_seen_ms.unwrap_or(last_seen);
    conn.execute(
        "INSERT INTO visit_stats (browser, profile, domain, url, url_key, title, favicon, visit_count, active_ms, first_seen_ms, last_seen_ms, pinned)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, NULL, ?7, 0, ?8, ?9, 0)
         ON CONFLICT(browser, profile, url_key) DO UPDATE SET
            title = CASE WHEN excluded.title <> '' THEN excluded.title ELSE visit_stats.title END,
            visit_count = MAX(visit_stats.visit_count, excluded.visit_count),
            last_seen_ms = MAX(visit_stats.last_seen_ms, excluded.last_seen_ms),
            first_seen_ms = MIN(visit_stats.first_seen_ms, excluded.first_seen_ms)",
        rusqlite::params![
            browser,
            profile,
            domain,
            url,
            ukey,
            title,
            visit_count,
            first_seen,
            last_seen,
        ],
    )?;
    upsert_visit_daily(
        conn,
        browser,
        profile,
        &ukey,
        crate::time::local_day_start_ms(last_seen),
        visit_count,
        0,
        true,
    )?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Pinned vault
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
pub fn touch_pinned_site(
    conn: &Connection,
    browser: &str,
    profile: &str,
    url: &str,
    title: &str,
    favicon: Option<&str>,
    pinned_now: bool,
    group_name: Option<&str>,
    at_ms: i64,
) -> Result<()> {
    touch_pinned_site_full(
        conn,
        browser,
        profile,
        url,
        title,
        favicon,
        pinned_now,
        group_name,
        None,
        at_ms,
    )
}

/// As [`touch_pinned_site`], but also records the tab group's color.
/// `TabRecord`s carry both, so live capture and session-file imports should
/// use this form.
#[allow(clippy::too_many_arguments)]
pub fn touch_pinned_site_full(
    conn: &Connection,
    browser: &str,
    profile: &str,
    url: &str,
    title: &str,
    favicon: Option<&str>,
    pinned_now: bool,
    group_name: Option<&str>,
    group_color: Option<&str>,
    at_ms: i64,
) -> Result<()> {
    let ukey = url_key(url);
    if ukey.is_empty() {
        return Ok(());
    }
    let domain = url_util::registrable_domain(url);
    // Update an existing row first; only live pinned tabs create a row.
    let updated = conn.execute(
        "UPDATE pinned_sites SET
            title = CASE WHEN ?4 <> '' THEN ?4 ELSE title END,
            favicon = COALESCE(?5, favicon),
            first_pinned_ms = MIN(first_pinned_ms, ?6),
            last_pinned_ms = MAX(last_pinned_ms, ?6),
            pin_count = pin_count
                + CASE WHEN ?7 = 1 AND currently_pinned = 0 THEN 1 ELSE 0 END,
            currently_pinned = ?7,
            group_name = COALESCE(?8, group_name),
            group_color = COALESCE(?9, group_color)
         WHERE browser = ?1 AND profile = ?2 AND url_key = ?3",
        rusqlite::params![
            browser,
            profile,
            ukey,
            title,
            favicon,
            at_ms,
            pinned_now as i64,
            group_name,
            group_color,
        ],
    )?;
    if updated == 0 && pinned_now {
        // First time we ever see this site pinned: start its vault entry.
        conn.execute(
            "INSERT INTO pinned_sites (browser, profile, url, url_key, title, favicon, domain, first_pinned_ms, last_pinned_ms, pin_count, currently_pinned, group_name, group_color)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 1, 1, ?10, ?11)",
            rusqlite::params![
                browser,
                profile,
                url,
                ukey,
                title,
                favicon,
                domain,
                at_ms,
                at_ms,
                group_name,
                group_color,
            ],
        )?;
    }
    Ok(())
}

/// Records a pin observed in imported/recovered history. Imported history is
/// *not* what is pinned right now, so `currently_pinned` is left untouched.
#[allow(clippy::too_many_arguments)]
pub fn record_imported_pin(
    conn: &Connection,
    browser: &str,
    profile: &str,
    url: &str,
    title: &str,
    favicon: Option<&str>,
    group_name: Option<&str>,
    group_color: Option<&str>,
    at_ms: i64,
) -> Result<()> {
    let ukey = url_key(url);
    if ukey.is_empty() {
        return Ok(());
    }
    let domain = url_util::registrable_domain(url);
    let updated = conn.execute(
        "UPDATE pinned_sites SET
            title = CASE WHEN ?4 <> '' THEN ?4 ELSE title END,
            favicon = COALESCE(?5, favicon),
            first_pinned_ms = MIN(first_pinned_ms, ?6),
            last_pinned_ms = MAX(last_pinned_ms, ?6),
            pin_count = pin_count + 1,
            group_name = COALESCE(?7, group_name),
            group_color = COALESCE(?8, group_color)
         WHERE browser = ?1 AND profile = ?2 AND url_key = ?3",
        rusqlite::params![
            browser,
            profile,
            ukey,
            title,
            favicon,
            at_ms,
            group_name,
            group_color,
        ],
    )?;
    if updated == 0 {
        conn.execute(
            "INSERT INTO pinned_sites (browser, profile, url, url_key, title, favicon, domain, first_pinned_ms, last_pinned_ms, pin_count, currently_pinned, group_name, group_color)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 1, 0, ?10, ?11)",
            rusqlite::params![
                browser,
                profile,
                url,
                ukey,
                title,
                favicon,
                domain,
                at_ms,
                at_ms,
                group_name,
                group_color,
            ],
        )?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Closed-tab / closed-window events
// ---------------------------------------------------------------------------

/// Inserts a closed-tab event and folds its statistics into
/// `visit_stats`/`search_docs`.
fn insert_closed_tab_event(
    conn: &Connection,
    ev: &ClosedTabRecord,
    window_event_id: Option<i64>,
    source_batch_id: Option<i64>,
) -> Result<i64> {
    conn.execute(
        "INSERT INTO closed_tab_events (
            browser, profile, url, url_key, title, favicon, pinned, tab_index, window_id,
            group_name, group_color, opened_ms, closed_ms, last_active_ms, active_ms,
            visit_count, part_of_closed_window, source, confidence, window_event_id, source_batch_id
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21)",
        rusqlite::params![
            ev.browser,
            ev.profile,
            ev.url,
            ev.key(),
            ev.title,
            ev.favicon,
            ev.pinned as i64,
            ev.tab_index,
            ev.window_id,
            ev.group_name,
            ev.group_color,
            ev.opened_ms,
            ev.closed_ms,
            ev.last_active_ms,
            ev.active_ms,
            ev.visit_count,
            ev.part_of_closed_window as i64,
            ev.source.as_str(),
            ev.confidence.as_str(),
            window_event_id,
            source_batch_id,
        ],
    )?;
    let id = conn.last_insert_rowid();
    upsert_visit_stats(
        conn,
        &ev.browser,
        &ev.profile,
        &ev.url,
        &ev.title,
        ev.favicon.as_deref(),
        1,
        ev.active_ms,
        ev.opened_ms.unwrap_or(ev.closed_ms),
        ev.closed_ms,
        ev.pinned,
    )?;
    search_docs_upsert(
        conn,
        &ev.browser,
        &ev.profile,
        &ev.url,
        &ev.title,
        if ev.pinned { "pinned" } else { "closed" },
        ev.pinned,
        1,
        ev.active_ms,
        ev.closed_ms,
    )?;
    Ok(id)
}

#[allow(clippy::too_many_arguments)]
fn insert_window_event(
    conn: &Connection,
    browser: &str,
    profile: &str,
    window_id: &str,
    closed_ms: i64,
    tab_count: i64,
    pinned_count: i64,
    snapshot_id: Option<i64>,
    source: &str,
    source_batch_id: Option<i64>,
) -> Result<i64> {
    conn.execute(
        "INSERT INTO closed_window_events
            (browser, profile, window_id, closed_ms, tab_count, pinned_count, snapshot_id, source, source_batch_id)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        rusqlite::params![
            browser,
            profile,
            window_id,
            closed_ms,
            tab_count,
            pinned_count,
            snapshot_id,
            source,
            source_batch_id,
        ],
    )?;
    Ok(conn.last_insert_rowid())
}

// ---------------------------------------------------------------------------
// Full-state ingest (the host's main path)
// ---------------------------------------------------------------------------

/// The result of ingesting one live browser state.
#[derive(Debug)]
pub struct IngestReport {
    pub outcome: IngestOutcome,
    /// Closed tabs derived from the diff (live ingest only), in diff order.
    pub closed_tabs: Vec<ClosedTabRecord>,
    /// Closed windows derived from the diff (live ingest only).
    pub closed_windows: usize,
    /// True when this ingest (including a deduped one) was flagged as a
    /// recovery point. The host needs this to show the mass-close toast even
    /// when no new snapshot row was written.
    pub recovery_point: bool,
}

/// Ingests one browser profile's full state.
///
/// The order of operations matters: pause/exclusions first, then dedupe, then
/// storage, then close detection, then stats — so a re-ingested identical state
/// performs no work at all.
/// Detects closes and writes their events. Shared by the full-write path and
/// the fingerprint-dedupe path — a deduped ingest still must not lose closes.
///
/// Returns the extracted closed-tab records and number of closed windows.
fn detect_and_insert_closes(
    tx: &rusqlite::Transaction<'_>,
    prev: Option<&BrowserSnapshot>,
    diff: &snapshot::SnapshotDiff,
    detect_closes: bool,
    snapshot_id: Option<i64>,
    now: i64,
    browser: &str,
    profile: &str,
) -> Result<(Vec<ClosedTabRecord>, usize)> {
    let mut closed_tabs: Vec<ClosedTabRecord> = Vec::new();
    let mut closed_windows = 0usize;
    if !detect_closes {
        return Ok((closed_tabs, closed_windows));
    }
    // Diff-detected closes. Tabs that belonged to a removed window are
    // recorded by the window-close branch below — pushing them here too
    // would double-count every tab of a closing window.
    let removed_window_ids: std::collections::HashSet<&str> =
        diff.windows_removed.iter().map(|s| s.as_str()).collect();
    for t in &diff.removed {
        if !removed_window_ids.contains(t.window_id.as_str()) {
            closed_tabs.push(tab_to_closed_record(t, browser, profile, now, false));
        }
    }
    // Closed windows first, then the tabs that went with them.
    let before = prev.cloned().unwrap_or_default();
    for before_window in &before.windows {
        if diff
            .windows_removed
            .iter()
            .any(|id| id == &before_window.window_id)
        {
            let tab_count = before_window.tabs.len() as i64;
            let pinned = before_window.tabs.iter().filter(|t| t.pinned).count() as i64;
            let event_id = insert_window_event(
                tx,
                browser,
                profile,
                &before_window.window_id,
                now,
                tab_count,
                pinned,
                snapshot_id,
                "extension",
                None,
            )?;
            closed_windows += 1;
            for t in &before_window.tabs {
                let rec = tab_to_closed_record(t, browser, profile, now, true);
                insert_closed_tab_event(tx, &rec, Some(event_id), None)?;
                closed_tabs.push(rec);
            }
        }
    }
    // Single-tab closes not attached to a window close.
    for rec in &closed_tabs {
        if !rec.part_of_closed_window {
            insert_closed_tab_event(tx, rec, None, None)?;
        }
    }
    Ok((closed_tabs, closed_windows))
}

/// The mass-close promotion rule: if enough closed events exist in the recent
/// sliding window, flag the snapshot as a recovery point and mark it so.
/// Returns whether a recovery point was promoted.
fn promote_mass_close_point(
    tx: &rusqlite::Transaction<'_>,
    browser: &str,
    profile: &str,
    now: i64,
    settings: &Settings,
    detect_closes: bool,
    snapshot_id: Option<i64>,
) -> Result<bool> {
    if !detect_closes {
        return Ok(false);
    }
    let window_ms = settings.mass_close_window_secs as i64 * 1000;
    let cutoff = now - window_ms;
    let recent: i64 = tx.query_row(
        "SELECT count(*) FROM closed_tab_events
         WHERE browser = ?1 AND profile = ?2 AND closed_ms >= ?3",
        rusqlite::params![browser, profile, cutoff],
        |r| r.get(0),
    )?;
    if !snapshot::is_mass_close(recent as usize, settings.mass_close_tab_threshold) {
        return Ok(false);
    }
    if let Some(id) = snapshot_id {
        tx.execute(
            "UPDATE snapshots SET recovery_point = 1, reason = ?1 WHERE id = ?2",
            rusqlite::params![SnapshotReason::MassClose.as_str(), id],
        )?;
    }
    Ok(true)
}

/// Flags a snapshot row as a recovery point (reason → mass_close).
fn flag_recovery_point(
    conn: &Connection,
    snapshot_id: i64,
) -> Result<()> {
    conn.execute(
        "UPDATE snapshots SET recovery_point = 1, reason = ?1 WHERE id = ?2",
        rusqlite::params![SnapshotReason::MassClose.as_str(), snapshot_id],
    )?;
    Ok(())
}

fn touch_pinned_vault(
    tx: &rusqlite::Transaction<'_>,
    filtered: &BrowserSnapshot,
    browser: &str,
    profile: &str,
    now: i64,
) -> Result<()> {
    // A URL can be open in several tabs (pinned and unpinned) at once. Fold
    // them per URL first so one unpinned copy cannot clear the "currently
    // pinned" state set by another window.
    let mut by_url: BTreeMap<String, (String, String, Option<String>, bool, Option<String>, Option<String>)> =
        BTreeMap::new();
    for (_w, t) in filtered.all_tabs() {
        let key = url_key(&t.url);
        if key.is_empty() {
            continue;
        }
        let entry = by_url.entry(key).or_insert_with(|| {
            (
                t.url.clone(),
                t.title.clone(),
                t.favicon.clone(),
                false,
                None,
                None,
            )
        });
        if entry.1.trim().is_empty() && !t.title.trim().is_empty() {
            entry.1 = t.title.clone();
        }
        if entry.2.is_none() {
            entry.2 = t.favicon.clone();
        }
        if t.pinned {
            let was_pinned = entry.3;
            entry.3 = true;
            if !was_pinned {
                // Prefer the group of the pinned copy over an unpinned one.
                entry.4 = t.group_name.clone();
                entry.5 = t.group_color.clone();
            }
        } else if entry.4.is_none() {
            entry.4 = t.group_name.clone();
            entry.5 = t.group_color.clone();
        }
    }

    let mut pinned_keys: Vec<String> = Vec::new();
    for (key, (url, title, favicon, pinned, group_name, group_color)) in &by_url {
        touch_pinned_site_full(
            tx,
            browser,
            profile,
            url,
            title,
            favicon.as_deref(),
            *pinned,
            group_name.as_deref(),
            group_color.as_deref(),
            now,
        )?;
        if *pinned {
            pinned_keys.push(key.clone());
        }
    }

    // Reconcile the whole profile: a site that disappeared, was unpinned, or
    // was in a window that closed must no longer claim to be pinned *now*.
    // Its history row stays forever.
    if pinned_keys.is_empty() {
        tx.execute(
            "UPDATE pinned_sites SET currently_pinned = 0
             WHERE browser = ?1 AND profile = ?2 AND currently_pinned = 1",
            rusqlite::params![browser, profile],
        )?;
    } else {
        let placeholders = pinned_keys.iter().map(|_| "?").collect::<Vec<_>>().join(",");
        let sql = format!(
            "UPDATE pinned_sites SET currently_pinned = 0
             WHERE browser = ? AND profile = ? AND currently_pinned = 1
               AND url_key NOT IN ({placeholders})"
        );
        let mut params: Vec<Box<dyn rusqlite::ToSql>> = Vec::with_capacity(pinned_keys.len() + 2);
        params.push(Box::new(browser.to_string()));
        params.push(Box::new(profile.to_string()));
        for key in &pinned_keys {
            params.push(Box::new(key.clone()));
        }
        tx.execute(
            &sql,
            rusqlite::params_from_iter(params.iter().map(|b| b.as_ref())),
        )?;
    }
    Ok(())
}

fn write_live_state(
    tx: &rusqlite::Transaction<'_>,
    browser: &str,
    profile: &str,
    fingerprint: &str,
    filtered: &BrowserSnapshot,
    now: i64,
) -> Result<()> {
    let payload = serde_json::to_string(filtered)?;
    tx.execute(
        "INSERT INTO live_state (browser, profile, fingerprint, payload, updated_ms)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(browser, profile) DO UPDATE SET
            fingerprint = excluded.fingerprint,
            payload = excluded.payload,
            updated_ms = excluded.updated_ms",
        rusqlite::params![browser, profile, fingerprint, payload, now],
    )?;
    Ok(())
}

pub fn ingest_full_state(
    db: &Db,
    snap: &BrowserSnapshot,
    reason: SnapshotReason,
) -> Result<IngestReport> {
    let settings = db.settings();
    if settings.recording_paused {
        return Ok(IngestReport {
            outcome: IngestOutcome::Paused,
            closed_tabs: Vec::new(),
            closed_windows: 0,
            recovery_point: false,
        });
    }

    let (filtered, dropped) =
        snapshot::filter_snapshot(snap.clone(), &settings.exclusions, settings.capture_incognito);
    let fp = snapshot::fingerprint(&filtered);
    let now = now_ms();
    let browser = filtered.browser.clone();
    let profile = filtered.profile.clone();

    let conn = db.conn();

    // Previous live state, if any.
    let prev: Option<BrowserSnapshot> = conn
        .query_row(
            "SELECT payload FROM live_state WHERE browser = ?1 AND profile = ?2",
            rusqlite::params![browser, profile],
            |r| r.get::<_, String>(0),
        )
        .ok()
        .and_then(|json| serde_json::from_str(&json).ok());

    let diff = match &prev {
        Some(before) => snapshot::diff(before, &filtered),
        None => snapshot::SnapshotDiff::default(),
    };

    // The browser rebuilds windows at startup/restore: the identical tab set
    // reappears under a new window id. That is not a user-visible close, so it
    // must not produce closed events or a recovery point.
    let window_migration = prev
        .as_ref()
        .map(|before| snapshot::detect_window_migration(before, &filtered, &diff))
        .unwrap_or(false);

    let mut recovery_point = reason.is_recovery_point();
    // Diff-detected closes only for live capture — imported recovery data has
    // its own timestamps and must not synthesize "mass close" events.
    let mut effective_reason = reason;
    if window_migration && effective_reason == SnapshotReason::MassClose {
        effective_reason = SnapshotReason::Interval;
        recovery_point = false;
    }
    let detect_closes = !matches!(reason, SnapshotReason::Imported) && !window_migration;

    if detect_closes && snapshot::is_mass_close(diff.removed.len(), settings.mass_close_tab_threshold) {
        recovery_point = true;
    }

    // Fast dedupe: identical state → no snapshot row. Closed-tab events are
    // STILL detected on this path: the browser may report a state that matches
    // an earlier snapshot while tabs were closed since the last live state.
    let existing_snapshot: Option<i64> = conn
        .query_row(
            "SELECT id FROM snapshots WHERE browser = ?1 AND profile = ?2 AND fingerprint = ?3",
            rusqlite::params![browser, profile, fp],
            |r| r.get(0),
        )
        .ok();
    if let Some(id) = existing_snapshot {
        let tx = db.conn().unchecked_transaction()?;
        let (closed_tabs, closed_windows) = detect_and_insert_closes(
            &tx,
            prev.as_ref(),
            &diff,
            detect_closes,
            None, // dedupe path has no fresh snapshot row to link
            now,
            &browser,
            &profile,
        )?;
        if closed_windows >= 1 {
            recovery_point = true;
        }
        promote_mass_close_point(&tx, &browser, &profile, now, &settings, detect_closes, Some(id))?;
        if recovery_point {
            flag_recovery_point(&tx, id)?;
        }
        touch_pinned_vault(&tx, &filtered, &browser, &profile, now)?;
        write_live_state(&tx, &browser, &profile, &fp, &filtered, now)?;
        tx.commit()?;
        return Ok(IngestReport {
            outcome: IngestOutcome::Unchanged { snapshot_id: id },
            closed_tabs,
            closed_windows,
            recovery_point,
        });
    }

    let tx = db.conn().unchecked_transaction()?;
    let snapshot_id = insert_snapshot_row(
        &tx,
        &browser,
        &profile,
        &fp,
        &filtered,
        effective_reason,
        recovery_point,
        dropped as i64,
        now,
        window_migration.then_some("window_migration"),
    )?;
    insert_window_and_tab_rows(&tx, snapshot_id, &browser, &profile, &filtered)?;

    let (closed_tabs, closed_windows) = detect_and_insert_closes(
        &tx,
        prev.as_ref(),
        &diff,
        detect_closes,
        Some(snapshot_id),
        now,
        &browser,
        &profile,
    )?;
    if closed_windows >= 1 {
        recovery_point = true;
    }
    // Pinned vault from the filtered (surviving) state.
    touch_pinned_vault(&tx, &filtered, &browser, &profile, now)?;
    // Live state overwrite for the next diff.
    write_live_state(&tx, &browser, &profile, &fp, &filtered, now)?;
    // Mass-close promotion from the recent-close window.
    let promoted = promote_mass_close_point(
        &tx,
        &browser,
        &profile,
        now,
        &settings,
        detect_closes,
        Some(snapshot_id),
    )?;
    if promoted {
        recovery_point = true;
    }
    if recovery_point {
        flag_recovery_point(&tx, snapshot_id)?;
    }

    tx.commit()?;

    Ok(IngestReport {
        outcome: IngestOutcome::Stored {
            snapshot_id,
            fingerprint: fp,
            tabs_removed: closed_tabs.len(),
            recovery_point,
        },
        closed_tabs,
        closed_windows,
        recovery_point,
    })
}

fn insert_snapshot_row(
    conn: &Connection,
    browser: &str,
    profile: &str,
    fingerprint: &str,
    snap: &BrowserSnapshot,
    reason: SnapshotReason,
    recovery_point: bool,
    dropped: i64,
    now_ms: i64,
    note: Option<&str>,
) -> Result<i64> {
    conn.execute(
        "INSERT INTO snapshots (taken_ms, browser, profile, fingerprint, tab_count, window_count, reason, recovery_point, dropped_count, note)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        rusqlite::params![
            now_ms,
            browser,
            profile,
            fingerprint,
            snap.tab_count() as i64,
            snap.windows.len() as i64,
            reason.as_str(),
            recovery_point as i64,
            dropped,
            note,
        ],
    )?;
    Ok(conn.last_insert_rowid())
}

fn insert_window_and_tab_rows(
    conn: &Connection,
    snapshot_id: i64,
    browser: &str,
    profile: &str,
    snap: &BrowserSnapshot,
) -> Result<()> {
    for window in &snap.windows {
        conn.execute(
            "INSERT INTO windows (snapshot_id, window_id, focused, incognito, tab_count)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            rusqlite::params![
                snapshot_id,
                window.window_id,
                window.focused as i64,
                window.incognito as i64,
                window.tabs.len() as i64,
            ],
        )?;
        let window_row_id = conn.last_insert_rowid();
        for tab in &window.tabs {
            conn.execute(
                "INSERT INTO tabs (
                    snapshot_id, window_row_id, url, url_key, title, favicon, pinned, tab_index,
                    group_name, group_color, browser, profile, source, confidence, opened_ms,
                    closed_ms, last_active_ms, active_ms, visit_count, part_of_closed_window, incognito
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21)",
                rusqlite::params![
                    snapshot_id,
                    window_row_id,
                    tab.url,
                    url_key(&tab.url),
                    tab.title,
                    tab.favicon,
                    tab.pinned as i64,
                    tab.tab_index,
                    tab.group_name,
                    tab.group_color,
                    browser,
                    profile,
                    tab.source.as_str(),
                    tab.confidence.as_str(),
                    tab.opened_ms,
                    tab.closed_ms,
                    tab.last_active_ms,
                    tab.active_ms,
                    tab.visit_count,
                    tab.part_of_closed_window as i64,
                    window.incognito || tab.incognito,
                ],
            )?;
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Import batches
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default)]
pub struct ImportStats {
    pub items_found: usize,
    pub items_imported: usize,
    pub pinned_imported: usize,
}

fn imported_tab_count(
    conn: &Connection,
    browser: &str,
    profile: &str,
    ukey: &str,
    closed_ms: i64,
) -> Result<i64> {
    Ok(conn.query_row(
        "SELECT count(*) FROM closed_tab_events
         WHERE browser = ?1 AND profile = ?2 AND url_key = ?3 AND closed_ms = ?4",
        rusqlite::params![browser, profile, ukey, closed_ms],
        |r| r.get(0),
    )?)
}

/// How many copies of each `(url_key, closed_ms)` already exist.
///
/// Imports may legitimately contain the same URL twice in one closed window
/// (two identical tabs). Dedupe therefore consumes existing copies one by
/// one as it walks the file, instead of dropping every duplicate:
/// 2 existing + 2 in file → both skipped; 0 existing + 2 in file → both
/// imported; re-importing the file → both skipped again.
fn existing_import_counts(
    conn: &Connection,
    browser: &str,
    profile: &str,
    keys: impl Iterator<Item = (String, i64)>,
) -> Result<BTreeMap<(String, i64), i64>> {
    let mut counts = BTreeMap::new();
    for (ukey, closed_ms) in keys {
        if ukey.is_empty() {
            continue;
        }
        let key = (ukey, closed_ms);
        if counts.contains_key(&key) {
            continue;
        }
        let n = imported_tab_count(conn, browser, profile, &key.0, key.1)?;
        if n > 0 {
            counts.insert(key, n);
        }
    }
    Ok(counts)
}

fn imported_window_exists(
    conn: &Connection,
    browser: &str,
    profile: &str,
    window_id: &str,
    closed_ms: i64,
) -> Result<Option<i64>> {
    Ok(conn
        .query_row(
            "SELECT id FROM closed_window_events
             WHERE browser = ?1 AND profile = ?2 AND window_id = ?3 AND closed_ms = ?4
             LIMIT 1",
            rusqlite::params![browser, profile, window_id, closed_ms],
            |r| r.get(0),
        )
        .optional()?)
}

/// Imports recovered tabs as closed-tab events, tagged by their source.
///
/// Re-importing the same file is idempotent: a row with the same browser,
/// profile, URL key and close time is skipped instead of duplicated.
pub fn import_recovered_tabs(
    db: &Db,
    batch_id: i64,
    _source_label: &str,
    browser: &str,
    profile: &str,
    tabs: &[(TabRecord, Option<i64>)],
    part_of_closed_window: bool,
) -> Result<ImportStats> {
    let mut stats = ImportStats {
        items_found: tabs.len(),
        ..Default::default()
    };
    let now = now_ms();
    let tx = db.conn().unchecked_transaction()?;
    let mut skip_existing = existing_import_counts(
        &tx,
        browser,
        profile,
        tabs.iter().map(|(tab, closed_ms)| (url_key(&tab.url), closed_ms.unwrap_or(now))),
    )?;
    for (tab, closed_ms) in tabs {
        let closed = closed_ms.unwrap_or(now);
        let ukey = url_key(&tab.url);
        if ukey.is_empty() || snapshot::should_skip_url(&tab.url, &[]) {
            continue;
        }
        if let Some(remaining) = skip_existing.get_mut(&(ukey.clone(), closed)) {
            if *remaining > 0 {
                *remaining -= 1;
                continue;
            }
        }
        let rec = ClosedTabRecord {
            browser: browser.to_string(),
            profile: profile.to_string(),
            url: tab.url.clone(),
            title: tab.title.clone(),
            favicon: tab.favicon.clone(),
            pinned: tab.pinned,
            tab_index: tab.tab_index,
            window_id: tab.window_id.clone(),
            group_name: tab.group_name.clone(),
            group_color: tab.group_color.clone(),
            opened_ms: tab.opened_ms,
            closed_ms: closed,
            last_active_ms: tab.last_active_ms,
            active_ms: tab.active_ms,
            visit_count: tab.visit_count.max(1),
            part_of_closed_window,
            source: tab.source,
            confidence: tab.confidence,
        };
        insert_closed_tab_event(&tx, &rec, None, Some(batch_id))?;
        if tab.pinned {
            // Imported history is not what is pinned *now*.
            record_imported_pin(
                &tx,
                browser,
                profile,
                &tab.url,
                &tab.title,
                tab.favicon.as_deref(),
                tab.group_name.as_deref(),
                tab.group_color.as_deref(),
                closed,
            )?;
        }
        stats.items_imported += 1;
        if tab.pinned {
            stats.pinned_imported += 1;
        }
    }
    tx.execute(
        "UPDATE import_batches SET items_found = items_found + ?1, items_imported = items_imported + ?2 WHERE id = ?3",
        rusqlite::params![tabs.len() as i64, stats.items_imported as i64, batch_id],
    )?;
    tx.commit()?;
    Ok(stats)
}

/// Imports a recovered window as a closed_window_events row plus its tabs.
///
/// The returned counts are the *actual* rows added, so callers can report an
/// accurate "N imported" total when a file is imported twice.
#[allow(clippy::too_many_arguments)]
pub fn import_recovered_window(
    db: &Db,
    batch_id: i64,
    browser: &str,
    profile: &str,
    window_id: &str,
    closed_ms: Option<i64>,
    tabs: &[TabRecord],
    source: &str,
) -> Result<ImportStats> {
    let mut stats = ImportStats {
        items_found: tabs.len(),
        ..Default::default()
    };
    let now = now_ms();
    let closed = closed_ms.unwrap_or(now);
    if imported_window_exists(&db.conn(), browser, profile, window_id, closed)?.is_some() {
        db.conn().execute(
            "UPDATE import_batches SET items_found = items_found + ?1 WHERE id = ?2",
            rusqlite::params![tabs.len() as i64, batch_id],
        )?;
        return Ok(stats);
    }
    let tx = db.conn().unchecked_transaction()?;
    let mut skip_existing = existing_import_counts(
        &tx,
        browser,
        profile,
        tabs.iter().map(|tab| (url_key(&tab.url), closed)),
    )?;
    let mut to_import: Vec<&TabRecord> = Vec::new();
    for tab in tabs {
        let ukey = url_key(&tab.url);
        if ukey.is_empty() || snapshot::should_skip_url(&tab.url, &[]) {
            continue;
        }
        if let Some(remaining) = skip_existing.get_mut(&(ukey, closed)) {
            if *remaining > 0 {
                *remaining -= 1;
                continue;
            }
        }
        to_import.push(tab);
    }
    if to_import.is_empty() {
        tx.execute(
            "UPDATE import_batches SET items_found = items_found + ?1 WHERE id = ?2",
            rusqlite::params![tabs.len() as i64, batch_id],
        )?;
        tx.commit()?;
        return Ok(stats);
    }
    let tab_count = to_import.len() as i64;
    let pinned = to_import.iter().filter(|t| t.pinned).count() as i64;
    let event_id = insert_window_event(&tx, browser, profile, window_id, closed, tab_count, pinned, None, source, Some(batch_id))?;
    for tab in to_import {
        let rec = ClosedTabRecord {
            browser: browser.to_string(),
            profile: profile.to_string(),
            url: tab.url.clone(),
            title: tab.title.clone(),
            favicon: tab.favicon.clone(),
            pinned: tab.pinned,
            tab_index: tab.tab_index,
            window_id: tab.window_id.clone(),
            group_name: tab.group_name.clone(),
            group_color: tab.group_color.clone(),
            opened_ms: tab.opened_ms,
            closed_ms: closed,
            last_active_ms: tab.last_active_ms,
            active_ms: tab.active_ms,
            visit_count: tab.visit_count.max(1),
            part_of_closed_window: true,
            source: tab.source,
            confidence: tab.confidence,
        };
        insert_closed_tab_event(&tx, &rec, Some(event_id), Some(batch_id))?;
        if tab.pinned {
            record_imported_pin(
                &tx,
                browser,
                profile,
                &tab.url,
                &tab.title,
                tab.favicon.as_deref(),
                tab.group_name.as_deref(),
                tab.group_color.as_deref(),
                closed,
            )?;
        }
        stats.items_imported += 1;
        if tab.pinned {
            stats.pinned_imported += 1;
        }
    }
    tx.execute(
        "UPDATE import_batches SET items_found = items_found + ?1, items_imported = items_imported + ?2 WHERE id = ?3",
        rusqlite::params![tabs.len() as i64, stats.items_imported as i64, batch_id],
    )?;
    tx.commit()?;
    Ok(stats)
}

/// Creates a fresh import batch row.
pub fn begin_import_batch(
    db: &Db,
    source: &str,
    source_path: Option<&Path>,
    browser: Option<&str>,
    profile: Option<&str>,
) -> Result<i64> {
    db.conn().execute(
        "INSERT INTO import_batches (started_ms, source, source_path, browser, profile, status)
         VALUES (?1, ?2, ?3, ?4, ?5, 'running')",
        rusqlite::params![
            now_ms(),
            source,
            source_path.map(|p| p.display().to_string()),
            browser,
            profile,
        ],
    )?;
    Ok(db.conn().last_insert_rowid())
}

pub fn finish_import_batch(db: &Db, batch_id: i64, error: Option<&str>) -> Result<()> {
    db.conn().execute(
        "UPDATE import_batches
         SET finished_ms = ?1, status = ?2, error = ?3
         WHERE id = ?4",
        rusqlite::params![
            now_ms(),
            if error.is_some() { "failed" } else { "done" },
            error,
            batch_id,
        ],
    )?;
    Ok(())
}

/// Exact number of rows currently linked to an import batch.
#[derive(Debug, Clone, serde::Serialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ImportBatchCounts {
    pub tabs: i64,
    pub windows: i64,
}

fn batch_row_counts(conn: &Connection, batch_id: i64) -> Result<ImportBatchCounts> {
    let tabs: i64 = conn.query_row(
        "SELECT count(*) FROM closed_tab_events WHERE source_batch_id = ?1",
        [batch_id],
        |r| r.get(0),
    )?;
    let windows: i64 = conn.query_row(
        "SELECT count(*) FROM closed_window_events WHERE source_batch_id = ?1",
        [batch_id],
        |r| r.get(0),
    )?;
    Ok(ImportBatchCounts { tabs, windows })
}

/// What an undo removed (and what the confirmation can promise to remove).
pub fn import_batch_counts(db: &Db, batch_id: i64) -> Result<ImportBatchCounts> {
    batch_row_counts(db.conn(), batch_id)
}

/// Undoes one import batch: removes exactly the closed-tab and closed-window
/// rows linked to it (never live captures or other batches) and marks the
/// batch `undone`. Once removed, re-importing the same file works again.
pub fn undo_import_batch(db: &Db, batch_id: i64) -> Result<ImportBatchCounts> {
    let tx = db.conn().unchecked_transaction()?;
    let exists: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM import_batches WHERE id = ?1)",
        [batch_id],
        |r| r.get(0),
    )?;
    if !exists {
        return Err(crate::error::Error::NotFound(format!(
            "import batch {batch_id} was not found"
        )));
    }
    let counts = batch_row_counts(&tx, batch_id)?;
    tx.execute(
        "DELETE FROM closed_tab_events WHERE source_batch_id = ?1",
        [batch_id],
    )?;
    tx.execute(
        "DELETE FROM closed_window_events WHERE source_batch_id = ?1",
        [batch_id],
    )?;
    tx.execute(
        "UPDATE import_batches
         SET status = 'undone', finished_ms = COALESCE(finished_ms, ?1), error = NULL
         WHERE id = ?2",
        rusqlite::params![now_ms(), batch_id],
    )?;
    tx.commit()?;
    Ok(counts)
}

// ---------------------------------------------------------------------------
// First-run import from the extension (sessions + history seed)
// ---------------------------------------------------------------------------

/// An entry reported by the browser's sessions API (recently closed tab).
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportSessionEntry {
    pub url: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub favicon: Option<String>,
    /// Milliseconds since the Unix epoch. The extension converts the browser's
    /// seconds-based `lastModified` before sending it.
    #[serde(default)]
    pub last_active_ms: Option<i64>,
}

/// One aggregated visit entry reported by the extension's history seeding.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportHistoryEntry {
    pub url: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub visit_count: i64,
    /// Milliseconds since the Unix epoch (the extension's history API gives ms).
    #[serde(default)]
    pub last_visit_time: Option<i64>,
}

/// Imports the browser's own recently-closed entries as closed-tab events.
///
/// The browser's session API knows pinned state authoritatively, so confidence
/// is High; `source` is recorded as `import` because these rows did not come
/// from live capture or from a session-file replay.
pub fn import_session_entries(
    db: &Db,
    browser_name: &str,
    profile: &str,
    entries: &[ImportSessionEntry],
) -> Result<ImportStats> {
    let batch_id = begin_import_batch(
        db,
        "browser_sessions",
        None,
        Some(browser_name),
        Some(profile),
    )?;
    let outcome = (|| -> Result<ImportStats> {
        let mut stats = ImportStats::default();
        let now = now_ms();
        let tx = db.conn().unchecked_transaction()?;
        let mut skip_existing = existing_import_counts(
            &tx,
            browser_name,
            profile,
            entries.iter().map(|entry| {
                (url_key(&entry.url), entry.last_active_ms.unwrap_or(now))
            }),
        )?;
        for entry in entries {
            stats.items_found += 1;
            let key = url_key(&entry.url);
            if key.is_empty() || snapshot::should_skip_url(&entry.url, &[]) {
                continue;
            }
            let closed = entry.last_active_ms.unwrap_or(now);
            if let Some(remaining) = skip_existing.get_mut(&(key.clone(), closed)) {
                if *remaining > 0 {
                    *remaining -= 1;
                    continue;
                }
            }
            let tab = TabRecord {
                url: entry.url.clone(),
                title: entry.title.clone(),
                favicon: entry.favicon.clone(),
                pinned: entry.pinned,
                tab_index: 0,
                window_id: String::new(),
                group_name: None,
                group_color: None,
                browser: browser_name.to_string(),
                profile: profile.to_string(),
                opened_ms: None,
                closed_ms: Some(closed),
                last_active_ms: Some(closed),
                active_ms: 0,
                visit_count: 1,
                part_of_closed_window: false,
                incognito: false,
                source: crate::model::Source::Import,
                confidence: crate::model::Confidence::High,
                browser_tab_id: None,
            };
            let rec = ClosedTabRecord {
                browser: browser_name.to_string(),
                profile: profile.to_string(),
                url: tab.url.clone(),
                title: tab.title.clone(),
                favicon: tab.favicon.clone(),
                pinned: tab.pinned,
                tab_index: 0,
                window_id: String::new(),
                group_name: None,
                group_color: None,
                opened_ms: None,
                closed_ms: closed,
                last_active_ms: Some(closed),
                active_ms: 0,
                visit_count: 1,
                part_of_closed_window: false,
                source: tab.source,
                confidence: tab.confidence,
            };
            insert_closed_tab_event(&tx, &rec, None, Some(batch_id))?;
            if tab.pinned {
                record_imported_pin(
                    &tx,
                    browser_name,
                    profile,
                    &tab.url,
                    &tab.title,
                    tab.favicon.as_deref(),
                    None,
                    None,
                    closed,
                )?;
            }
            stats.items_imported += 1;
            if tab.pinned {
                stats.pinned_imported += 1;
            }
        }
        tx.commit()?;
        Ok(stats)
    })();
    match outcome {
        Ok(stats) => {
            db.conn().execute(
                "UPDATE import_batches SET items_found = ?1, items_imported = ?2 WHERE id = ?3",
                rusqlite::params![stats.items_found as i64, stats.items_imported as i64, batch_id],
            )?;
            finish_import_batch(db, batch_id, None)?;
            Ok(stats)
        }
        Err(e) => {
            let _ = finish_import_batch(db, batch_id, Some(&e.to_string()));
            Err(e)
        }
    }
}

/// Seeds `visit_stats` and the search index with aggregated counts from the
/// browser's history. Never creates closed-tab events (these were visits, not
/// closures) and never downgrades an existing, richer count — it keeps the max.
pub fn import_history_entries(
    db: &Db,
    browser_name: &str,
    profile: &str,
    entries: &[ImportHistoryEntry],
) -> Result<ImportStats> {
    let mut stats = ImportStats::default();
    let tx = db.conn().unchecked_transaction()?;
    for entry in entries {
        stats.items_found += 1;
        if entry.visit_count <= 0 || snapshot::should_skip_url(&entry.url, &[]) {
            continue;
        }
        seed_visit_stats(
            &tx,
            browser_name,
            profile,
            &entry.url,
            &entry.title,
            entry.visit_count,
            entry.last_visit_time,
            entry.last_visit_time,
        )?;
        search_docs_upsert(
            &tx,
            browser_name,
            profile,
            &entry.url,
            &entry.title,
            "visited",
            false,
            entry.visit_count,
            0,
            entry.last_visit_time.unwrap_or_else(now_ms),
        )?;
        stats.items_imported += 1;
    }
    tx.commit()?;
    Ok(stats)
}

/// Flips the recording pause in vault settings.
pub fn set_recording_paused(db: &Db, paused: bool) -> Result<()> {
    let mut settings = db.settings();
    settings.recording_paused = paused;
    db.set_settings(&settings)
}

// ---------------------------------------------------------------------------
// Retention
// ---------------------------------------------------------------------------

/// Applies the configured retention policy to snapshots and low-value visit
/// stats. Closed-tab/window history is permanent and is never deleted here.
///
/// Returns removed-row counts for the diagnostics screen.
pub fn apply_retention(db: &Db, now: i64) -> Result<BTreeMap<String, usize>> {
    let settings = db.settings();
    let policy = retention::RetentionPolicy {
        keep_all_hours: settings.retention_keep_all_hours,
        hourly_days: settings.retention_hourly_days,
        daily_days: settings.retention_daily_days,
        keep_recovery_points_forever: settings.keep_recovery_points_forever,
    };

    let mut metas: Vec<SnapshotMeta> = {
        let mut stmt = db.conn().prepare(
            "SELECT id, taken_ms, browser, profile, fingerprint, tab_count, window_count, reason, recovery_point
             FROM snapshots",
        )?;
        let collected = stmt
            .query_map([], |r| {
                Ok(SnapshotMeta {
                    id: r.get(0)?,
                    taken_ms: r.get(1)?,
                    browser: r.get(2)?,
                    profile: r.get(3)?,
                    fingerprint: r.get(4)?,
                    tab_count: r.get(5)?,
                    window_count: r.get(6)?,
                    reason: SnapshotReason::parse(&r.get::<_, String>(7)?).unwrap_or(SnapshotReason::Interval),
                    recovery_point: r.get::<_, i64>(8)? != 0,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        collected
    };
    metas.sort_by_key(|m| m.taken_ms);

    let plan = retention::plan(&metas, policy, now);
    let mut removed = BTreeMap::new();

    if !plan.delete.is_empty() {
        let tx = db.conn().unchecked_transaction()?;
        for chunk in plan.delete.chunks(500) {
            let placeholders = chunk.iter().map(|_| "?").collect::<Vec<_>>().join(",");
            let sql = format!("DELETE FROM snapshots WHERE id IN ({placeholders})");
            tx.execute(&sql, rusqlite::params_from_iter(chunk.iter()))?;
        }
        tx.commit()?;
        removed.insert("snapshots".to_string(), plan.delete.len());
    }

    // Visit stats: keep anything with real usage.
    let doomed: Vec<i64> = {
        let mut stmt = db.conn().prepare(
            "SELECT id, visit_count, active_ms, last_seen_ms FROM visit_stats",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((r.get::<_, i64>(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })?;
        let collected = rows
            .filter_map(|r| r.ok())
            .filter(|(_, vc, active, last_seen)| {
                !retention::visit_stat_is_worth_keeping(*vc, *active, *last_seen, now)
            })
            .map(|(id, _, _, _)| id)
            .collect();
        collected
    };
    if !doomed.is_empty() {
        let tx = db.conn().unchecked_transaction()?;
        for chunk in doomed.chunks(500) {
            let placeholders = chunk.iter().map(|_| "?").collect::<Vec<_>>().join(",");
            let sql = format!("DELETE FROM visit_stats WHERE id IN ({placeholders})");
            tx.execute(&sql, rusqlite::params_from_iter(chunk.iter()))?;
        }
        tx.commit()?;
        removed.insert("visit_stats".to_string(), doomed.len());
    }

    // Rollups are only needed for the period views (today / week / month) and
    // as a bounded history. Drop buckets for deleted sites and expired days so
    // the table cannot grow forever.
    let rollup_cutoff = now - 400 * 86_400_000;
    let tx = db.conn().unchecked_transaction()?;
    let removed_rollups = tx.execute(
        "DELETE FROM visit_daily WHERE day_ms < ?1",
        [rollup_cutoff],
    )?;
    let orphaned = tx.execute(
        "DELETE FROM visit_daily
         WHERE NOT EXISTS (
             SELECT 1 FROM visit_stats s
             WHERE s.browser = visit_daily.browser
               AND s.profile = visit_daily.profile
               AND s.url_key = visit_daily.url_key
         )",
        [],
    )?;
    tx.commit()?;
    let rollup_rows = removed_rollups + orphaned;
    if rollup_rows > 0 {
        removed.insert("visit_daily".to_string(), rollup_rows);
    }

    Ok(removed)
}

/// Computes the retention plan without deleting anything.
pub fn preview_retention(db: &Db, now: i64) -> Result<(usize, usize, usize, usize)> {
    let settings = db.settings();
    let policy = retention::RetentionPolicy {
        keep_all_hours: settings.retention_keep_all_hours,
        hourly_days: settings.retention_hourly_days,
        daily_days: settings.retention_daily_days,
        keep_recovery_points_forever: settings.keep_recovery_points_forever,
    };
    let mut metas: Vec<SnapshotMeta> = {
        let mut stmt = db.conn().prepare(
            "SELECT id, taken_ms, browser, profile, fingerprint, tab_count, window_count, reason, recovery_point FROM snapshots",
        )?;
        let collected = stmt
            .query_map([], |r| {
                Ok(SnapshotMeta {
                    id: r.get(0)?,
                    taken_ms: r.get(1)?,
                    browser: r.get(2)?,
                    profile: r.get(3)?,
                    fingerprint: r.get(4)?,
                    tab_count: r.get(5)?,
                    window_count: r.get(6)?,
                    reason: SnapshotReason::parse(&r.get::<_, String>(7)?).unwrap_or(SnapshotReason::Interval),
                    recovery_point: r.get::<_, i64>(8)? != 0,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        collected
    };
    metas.sort_by_key(|m| m.taken_ms);
    let plan = retention::plan(&metas, policy, now);
    Ok((plan.kept_recent, plan.kept_hourly, plan.kept_daily, plan.delete.len()))
}

// ---------------------------------------------------------------------------
// Restore request queue (desktop app -> native host -> browser extension)
// ---------------------------------------------------------------------------

/// Enqueues a restore job for the extension to pick up.
///
/// The payload is opaque here — the extension interprets it — so the desktop
/// app and the host can never disagree about its shape.
pub fn enqueue_restore_request(
    db: &Db,
    action: &str,
    payload: &serde_json::Value,
) -> Result<i64> {
    db.conn().execute(
        "INSERT INTO restore_requests (created_ms, action, payload, status)
         VALUES (?1, ?2, ?3, 'pending')",
        rusqlite::params![now_ms(), action, payload.to_string()],
    )?;
    Ok(db.conn().last_insert_rowid())
}

/// How long the extension has to acknowledge a picked-up restore job before
/// the host offers it again.
const RESTORE_LEASE_MS: i64 = 120_000;
/// A job that is picked up but never acknowledged is retried this many times
/// before it is marked failed.
const RESTORE_MAX_ATTEMPTS: i64 = 3;

/// Lists pending restore jobs (used by the host when the extension polls).
///
/// Jobs the extension picked up but never acknowledged (service worker killed,
/// browser crashed) are reclaimed after [`RESTORE_LEASE_MS`], up to
/// `RESTORE_MAX_ATTEMPTS` tries. A job that exhausted its attempts is marked
/// `failed` so the UI can stop waiting for it.
pub fn drain_restore_requests(db: &Db, limit: u32) -> Result<Vec<(i64, String, String)>> {
    let tx = db.conn().unchecked_transaction()?;
    let now = now_ms();
    let stale_before = now - RESTORE_LEASE_MS;

    tx.execute(
        "UPDATE restore_requests
         SET status = 'failed', done_ms = ?1,
             error = COALESCE(error, 'browser did not confirm the restore after 3 attempts')
         WHERE status = 'sent' AND sent_ms IS NOT NULL AND sent_ms < ?2
           AND attempts >= ?3",
        rusqlite::params![now, stale_before, RESTORE_MAX_ATTEMPTS],
    )?;
    tx.execute(
        "UPDATE restore_requests
         SET status = 'pending', sent_ms = NULL
         WHERE status = 'sent' AND sent_ms IS NOT NULL AND sent_ms < ?1
           AND attempts < ?2",
        rusqlite::params![stale_before, RESTORE_MAX_ATTEMPTS],
    )?;

    let rows = {
        let mut stmt = tx.prepare(
            "SELECT id, action, payload FROM restore_requests
             WHERE status = 'pending' ORDER BY id ASC LIMIT ?1",
        )?;
        let rows = stmt
            .query_map([limit as i64], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows
    };
    if !rows.is_empty() {
        let placeholders = rows.iter().map(|_| "?").collect::<Vec<_>>().join(",");
        let sql = format!(
            "UPDATE restore_requests
             SET status = 'sent', sent_ms = ?1, attempts = attempts + 1
             WHERE id IN ({placeholders})"
        );
        let mut params: Vec<Box<dyn rusqlite::ToSql>> = Vec::with_capacity(rows.len() + 1);
        params.push(Box::new(now));
        for (id, _, _) in &rows {
            params.push(Box::new(*id));
        }
        tx.execute(&sql, rusqlite::params_from_iter(params.iter().map(|b| b.as_ref())))?;
    }
    tx.commit()?;
    Ok(rows)
}

/// Marks a restore job complete.
pub fn finish_restore_request(db: &Db, id: i64, error: Option<&str>) -> Result<()> {
    db.conn().execute(
        "UPDATE restore_requests SET status = ?1, done_ms = ?2, error = ?3 WHERE id = ?4",
        rusqlite::params![
            if error.is_some() { "failed" } else { "done" },
            now_ms(),
            error,
            id
        ],
    )?;
    Ok(())
}

/// Recent restore jobs, newest first (diagnostics screen).
pub fn recent_restore_requests(
    db: &Db,
    limit: u32,
) -> Result<Vec<(i64, String, String, String, Option<i64>)>> {
    let mut stmt = db.conn().prepare(
        "SELECT id, action, status, COALESCE(error, ''), done_ms
         FROM restore_requests ORDER BY id DESC LIMIT ?1",
    )?;
    let rows = stmt
        .query_map([limit as i64], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, Option<i64>>(4)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

/// Backup helper: checkpoint the WAL, then copy the database file.
///
/// A backup must be a single self-contained file. `wal_checkpoint(TRUNCATE)`
/// reports `busy > 0` when another connection still has a read snapshot open;
/// in that case the main file alone is not the whole database, so retry briefly
/// and refuse rather than writing a silently inconsistent backup.
pub fn backup_database(db: &Db, dest: &Path) -> Result<std::path::PathBuf> {
    let mut checkpointed = false;
    for attempt in 0..5 {
        let busy: i64 = db
            .conn()
            .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| r.get(0))?;
        if busy == 0 {
            checkpointed = true;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50 * (attempt + 1)));
    }
    if !checkpointed {
        return Err(crate::error::Error::Other(
            "the vault is busy with another reader, so a consistent single-file backup could not be made. Close browsers using TabVault and try again.".into(),
        ));
    }
    let source_path = db.conn().path().map(std::path::PathBuf::from).ok_or_else(|| {
        crate::error::Error::Other("database is not attached to a file".into())
    })?;
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent).map_err(|e| crate::error::Error::io(parent.display(), e))?;
    }
    std::fs::copy(&source_path, dest).map_err(|e| {
        crate::error::Error::Other(format!(
            "backup from {} to {} failed: {e}",
            source_path.display(),
            dest.display()
        ))
    })?;
    Ok(dest.to_path_buf())
}
