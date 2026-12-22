//! Pinned Vault "currently pinned" must follow the latest live capture:
//! a pin that disappears (unpinned, closed, or its window closed) must stop
//! claiming to be current while its history row survives.

use tv_core::db::{open_vault, write};
use tv_core::model::{BrowserSnapshot, Confidence, SnapshotReason, Source, TabRecord, WindowSnapshot};

fn snapshot(tabs: Vec<TabRecord>) -> BrowserSnapshot {
    BrowserSnapshot {
        browser: "chrome".into(),
        profile: "Default".into(),
        windows: vec![WindowSnapshot {
            window_id: "7".into(),
            focused: true,
            incognito: false,
            tabs,
        }],
    }
}

fn tab(pinned: bool) -> TabRecord {
    TabRecord {
        url: "https://pin-me.example.com/".into(),
        title: "Pin me".into(),
        pinned,
        tab_index: 0,
        window_id: "7".into(),
        browser: "chrome".into(),
        profile: "Default".into(),
        source: Source::Extension,
        confidence: Confidence::High,
        ..Default::default()
    }
}

#[test]
fn currently_pinned_follows_live_state_and_history_survives() {
    let dir = std::env::temp_dir().join(format!("tv-pinned-state-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let db = open_vault(&dir.join("vault.db")).unwrap();

    write::ingest_full_state(&db, &snapshot(vec![tab(true)]), SnapshotReason::Manual).unwrap();
    let (current, count): (i64, i64) = db
        .conn()
        .query_row(
            "SELECT currently_pinned, pin_count FROM pinned_sites WHERE url = ?1",
            rusqlite::params!["https://pin-me.example.com/"],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(current, 1);
    assert_eq!(count, 1);

    // The same URL stays open, now unpinned.
    write::ingest_full_state(&db, &snapshot(vec![tab(false)]), SnapshotReason::Manual).unwrap();
    let (current, count): (i64, i64) = db
        .conn()
        .query_row(
            "SELECT currently_pinned, pin_count FROM pinned_sites WHERE url = ?1",
            rusqlite::params!["https://pin-me.example.com/"],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(current, 0, "unpinning must clear the live state");
    assert_eq!(count, 1, "history row and its pin count survive");

    let _ = std::fs::remove_dir_all(&dir);
}
