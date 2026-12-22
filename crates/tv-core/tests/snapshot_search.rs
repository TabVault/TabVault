//! Timeline snapshot search finds tabs by title, URL or domain across stored
//! snapshots and returns enough snapshot metadata to jump the preview there.

use tv_core::db::{open_vault, query, write};
use tv_core::model::{BrowserSnapshot, Confidence, SnapshotReason, Source, TabRecord, WindowSnapshot};

fn tab(url: &str, title: &str, window: &str, index: i64) -> TabRecord {
    TabRecord {
        url: url.into(),
        title: title.into(),
        tab_index: index,
        window_id: window.into(),
        browser: "chrome".into(),
        profile: "Default".into(),
        source: Source::Extension,
        confidence: Confidence::High,
        ..Default::default()
    }
}

#[test]
fn snapshot_search_matches_title_url_and_domain() {
    let dir = std::env::temp_dir().join(format!("tv-snapshot-search-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let db = open_vault(&dir.join("vault.db")).unwrap();

    let snapshot = BrowserSnapshot {
        browser: "chrome".into(),
        profile: "Default".into(),
        windows: vec![
            WindowSnapshot {
                window_id: "7".into(),
                focused: true,
                incognito: false,
                tabs: vec![
                    tab("https://github.com/rust-lang/rust", "Rust · GitHub", "7", 0),
                    tab("https://example.com/docs", "Documentation", "7", 1),
                ],
            },
            WindowSnapshot {
                window_id: "8".into(),
                focused: false,
                incognito: false,
                tabs: vec![tab("https://docs.rs/anyhow", "anyhow - Rust", "8", 0)],
            },
        ],
    };
    write::ingest_full_state(&db, &snapshot, SnapshotReason::Manual).unwrap();

    let title_hits = query::search_snapshots(db.conn(), "github", 50).unwrap();
    assert_eq!(title_hits.len(), 1);
    assert_eq!(title_hits[0].title, "Rust · GitHub");
    assert_eq!(title_hits[0].window_id, "7");
    assert_eq!(title_hits[0].tab_count, 3);
    assert_eq!(title_hits[0].window_count, 2);
    assert!(!title_hits[0].recovery_point);
    assert!(title_hits[0].snapshot_id > 0);

    let domain_hits = query::search_snapshots(db.conn(), "example.com", 50).unwrap();
    assert_eq!(domain_hits.len(), 1);
    assert_eq!(domain_hits[0].url, "https://example.com/docs");

    let url_hits = query::search_snapshots(db.conn(), "docs.rs", 50).unwrap();
    assert_eq!(url_hits.len(), 1);
    assert_eq!(url_hits[0].window_id, "8");

    assert!(query::search_snapshots(db.conn(), "   ", 50).unwrap().is_empty());
    assert!(query::search_snapshots(db.conn(), "no-such-tab-anywhere", 50).unwrap().is_empty());

    let _ = std::fs::remove_dir_all(&dir);
}
