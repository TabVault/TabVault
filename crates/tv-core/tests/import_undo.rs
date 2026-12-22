//! Undoing an import batch removes exactly its rows, leaves live capture and
//! other batches alone, and lets the same file be imported again.

use tv_core::db::{open_vault, write};
use tv_core::model::{Confidence, Source, TabRecord};

fn tab(url: &str, index: i64) -> TabRecord {
    TabRecord {
        url: url.into(),
        title: url.into(),
        pinned: true,
        tab_index: index,
        window_id: "w1".into(),
        browser: "chrome".into(),
        profile: "Default".into(),
        source: Source::ChromiumSnss,
        confidence: Confidence::High,
        ..Default::default()
    }
}

#[test]
fn undo_removes_only_the_batch_and_reimport_works() {
    let dir = std::env::temp_dir().join(format!("tv-undo-batch-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let db = open_vault(&dir.join("vault.db")).unwrap();
    let closed = 1_760_000_000_000i64;

    // A live-capture close (no batch) must survive the undo.
    db.conn()
        .execute(
            "INSERT INTO closed_tab_events (browser, profile, url, url_key, title, closed_ms, source)
             VALUES ('chrome', 'Default', 'https://live.example.com/', 'https://live.example.com/', 'Live', ?1, 'extension')",
            rusqlite::params![closed],
        )
        .unwrap();

    let batch = write::begin_import_batch(&db, "session_tabs", None, Some("chrome"), Some("Default")).unwrap();
    let tabs = vec![tab("https://one.example.com/", 0), tab("https://two.example.com/", 1)];
    let imported = write::import_recovered_window(
        &db,
        batch,
        "chrome",
        "Default",
        "w1",
        Some(closed),
        &tabs,
        "chromium_snss",
    )
    .unwrap();
    assert_eq!(imported.items_imported, 2);
    assert_eq!(
        write::import_batch_counts(&db, batch).unwrap(),
        write::ImportBatchCounts { tabs: 2, windows: 1 }
    );

    let removed = write::undo_import_batch(&db, batch).unwrap();
    assert_eq!(removed, write::ImportBatchCounts { tabs: 2, windows: 1 });

    let total_tabs: i64 = db
        .conn()
        .query_row("SELECT count(*) FROM closed_tab_events", [], |r| r.get(0))
        .unwrap();
    let total_windows: i64 = db
        .conn()
        .query_row("SELECT count(*) FROM closed_window_events", [], |r| r.get(0))
        .unwrap();
    assert_eq!(total_tabs, 1, "live capture remains");
    assert_eq!(total_windows, 0, "batch window rows are gone");
    let status: String = db
        .conn()
        .query_row(
            "SELECT status FROM import_batches WHERE id = ?1",
            [batch],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(status, "undone");

    // Re-importing the same file must not be blocked by stale dedupe rows.
    let again = write::begin_import_batch(&db, "session_tabs", None, Some("chrome"), Some("Default")).unwrap();
    let reimported = write::import_recovered_window(
        &db,
        again,
        "chrome",
        "Default",
        "w1",
        Some(closed),
        &tabs,
        "chromium_snss",
    )
    .unwrap();
    assert_eq!(reimported.items_imported, 2);

    let _ = std::fs::remove_dir_all(&dir);
}
