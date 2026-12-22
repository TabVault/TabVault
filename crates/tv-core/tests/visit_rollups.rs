//! "Most Used" must report visits inside the selected period, not every visit
//! ever recorded on a site that happened to be seen again today.

use tv_core::db::query;
use tv_core::db::{open_vault, write};

#[test]
fn period_queries_use_daily_rollups() {
    let dir = std::env::temp_dir().join(format!("tv-visit-rollups-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let db = open_vault(&dir.join("vault.db")).unwrap();
    let now = tv_core::time::now_ms();
    let day = 86_400_000i64;

    // Seen today.
    write::seed_visit_stats(
        db.conn(),
        "chrome",
        "Default",
        "https://today.example.com/",
        "Today",
        5,
        Some(now),
        Some(now - day),
    )
    .unwrap();
    // Seen three days ago.
    write::seed_visit_stats(
        db.conn(),
        "chrome",
        "Default",
        "https://week.example.com/",
        "Week",
        7,
        Some(now - 3 * day),
        Some(now - 30 * day),
    )
    .unwrap();
    // Seen twenty days ago.
    write::seed_visit_stats(
        db.conn(),
        "chrome",
        "Default",
        "https://month.example.com/",
        "Month",
        9,
        Some(now - 20 * day),
        Some(now - 60 * day),
    )
    .unwrap();

    let today = query::top_sites(db.conn(), "day", "count", 10, None).unwrap();
    assert_eq!(today.len(), 1, "only today's site in Today");
    assert_eq!(today[0].domain, "today.example.com");
    assert_eq!(today[0].visit_count, 5);

    let week = query::top_sites(db.conn(), "week", "count", 10, None).unwrap();
    let week_domains: Vec<&str> = week.iter().map(|r| r.domain.as_str()).collect();
    assert!(week_domains.contains(&"today.example.com"));
    assert!(week_domains.contains(&"week.example.com"));
    assert!(!week_domains.contains(&"month.example.com"));

    let month = query::top_sites(db.conn(), "month", "count", 10, None).unwrap();
    assert_eq!(month.len(), 3);

    let all = query::top_sites(db.conn(), "all", "count", 10, None).unwrap();
    assert_eq!(all.len(), 3);
    assert_eq!(all[0].visit_count, 9, "all-time view sums visit_stats");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn activity_chart_series_fills_zero_days_and_aggregates_totals() {
    let dir = std::env::temp_dir().join(format!("tv-activity-chart-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let db = open_vault(&dir.join("vault.db")).unwrap();
    let now = tv_core::time::now_ms();
    let day = 86_400_000i64;

    write::seed_visit_stats(
        db.conn(),
        "chrome",
        "Default",
        "https://one.example.com/",
        "One",
        4,
        Some(now),
        Some(now - 60 * day),
    )
    .unwrap();
    write::seed_visit_stats(
        db.conn(),
        "edge",
        "Work",
        "https://two.example.com/",
        "Two",
        3,
        Some(now - 2 * day),
        Some(now - 60 * day),
    )
    .unwrap();

    let series = query::daily_activity(db.conn(), 30, now, None).unwrap();
    assert!(series.len() >= 29 && series.len() <= 30, "one row per unique day");
    assert!(series.windows(2).all(|w| w[0].day_ms < w[1].day_ms), "oldest first");
    assert_eq!(series.iter().map(|d| d.visit_count).sum::<i64>(), 7);
    assert!(series.iter().any(|d| d.visit_count == 0), "quiet days are zero-filled");
    assert_eq!(series.last().unwrap().visit_count, 4, "today's rollup is last");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn browser_filter_narrows_top_sites_and_activity_chart() {
    let dir = std::env::temp_dir().join(format!("tv-browser-filter-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let db = open_vault(&dir.join("vault.db")).unwrap();
    let now = tv_core::time::now_ms();

    write::seed_visit_stats(
        db.conn(),
        "chrome",
        "Default",
        "https://chrome.example.com/",
        "Chrome",
        5,
        Some(now),
        Some(now),
    )
    .unwrap();
    write::seed_visit_stats(
        db.conn(),
        "edge",
        "Work",
        "https://edge.example.com/",
        "Edge",
        3,
        Some(now),
        Some(now),
    )
    .unwrap();

    let chrome = query::daily_activity(db.conn(), 30, now, Some("chrome")).unwrap();
    assert_eq!(chrome.iter().map(|d| d.visit_count).sum::<i64>(), 5);
    let edge = query::daily_activity(db.conn(), 30, now, Some("edge")).unwrap();
    assert_eq!(edge.iter().map(|d| d.visit_count).sum::<i64>(), 3);
    let firefox = query::daily_activity(db.conn(), 30, now, Some("firefox")).unwrap();
    assert_eq!(firefox.iter().map(|d| d.visit_count).sum::<i64>(), 0);

    let today_chrome = query::top_sites(db.conn(), "day", "count", 10, Some("chrome")).unwrap();
    assert_eq!(today_chrome.len(), 1);
    assert_eq!(today_chrome[0].domain, "chrome.example.com");
    let today_edge = query::top_sites(db.conn(), "day", "count", 10, Some("edge")).unwrap();
    assert_eq!(today_edge.len(), 1);
    assert_eq!(today_edge[0].visit_count, 3);
    let all_chrome = query::top_sites(db.conn(), "all", "count", 10, Some("chrome")).unwrap();
    assert_eq!(all_chrome.len(), 1);
    assert_eq!(all_chrome[0].visit_count, 5);
    assert_eq!(
        query::stat_browsers(db.conn()).unwrap(),
        vec!["chrome".to_string(), "edge".to_string()]
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn restore_jobs_are_leased_and_retried_a_bounded_number_of_times() {
    let dir = std::env::temp_dir().join(format!("tv-restore-lease-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let db = open_vault(&dir.join("vault.db")).unwrap();

    let id = write::enqueue_restore_request(
        &db,
        "open_window",
        &serde_json::json!({ "tabs": [], "newWindow": true }),
    )
    .unwrap();
    let first = write::drain_restore_requests(&db, 5).unwrap();
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].0, id);

    // While the lease is fresh it is not offered again.
    assert!(write::drain_restore_requests(&db, 5).unwrap().is_empty());

    // Expire the lease: attempt 2, then attempt 3.
    for expected_attempts in [2i64, 3] {
        db.conn()
            .execute(
                "UPDATE restore_requests SET sent_ms = ?1 WHERE id = ?2",
                rusqlite::params![tv_core::time::now_ms() - 200_000, id],
            )
            .unwrap();
        let again = write::drain_restore_requests(&db, 5).unwrap();
        assert_eq!(again.len(), 1, "stale lease must be offered again");
        let attempts: i64 = db
            .conn()
            .query_row(
                "SELECT attempts FROM restore_requests WHERE id = ?1",
                rusqlite::params![id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(attempts, expected_attempts);
    }

    // After the third unacknowledged attempt the job is failed, not retried.
    db.conn()
        .execute(
            "UPDATE restore_requests SET sent_ms = ?1 WHERE id = ?2",
            rusqlite::params![tv_core::time::now_ms() - 200_000, id],
        )
        .unwrap();
    assert!(write::drain_restore_requests(&db, 5).unwrap().is_empty());
    let status: String = db
        .conn()
        .query_row(
            "SELECT status FROM restore_requests WHERE id = ?1",
            rusqlite::params![id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(status, "failed");

    let _ = std::fs::remove_dir_all(&dir);
}
