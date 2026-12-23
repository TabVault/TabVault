# TabVault â€” Manual Test Plan

This is the human half of the verification story. The automated half is
`cargo test --workspace` (80+ tests covering schema/migrations, retention,
snapshot diffing, SNSS/mozlz4 parsers, DPAPI, SQLCipher round-trips and WAL).

Run these **in order**. Each step builds on the previous one. Estimated
time: 30â€“45 minutes.

## Preconditions

1. TabVault installed (or run from source, `cargo run`), extensions loaded as
   described in the README for your browser.
2. `%APPDATA%\TabVault\tabvault.db` exists.
3. A test browser profile you are comfortable closing windows in. (Tabs you
   restore in these steps can be closed again afterwards.)
4. The extension popup shows **"host connected"**.

---

## 1. Basic capture

| # | Step | Expected result |
|---|------|-----------------|
| 1.1 | Open 5 tabs (github.com, news.ycombinator.com, example.com, bing.com, wikipedia.org). | Nothing visible yet â€” capture is silent by design. |
| 1.2 | Popup â†’ **Snapshot now**. Open the app â†’ **Recently Closed** (or Timeline). | A snapshot with exactly those 5 tabs in that order is recorded; window focused flag is visible in the detail pane. |
| 1.3 | Close one tab. | Within ~2 seconds, *Recently Closed* lists it (title, URL, domain, relative time, pinned state). |
| 1.4 | Pin two of the tabs. Reload the popup. | Pinned badge appears on those tabs in the timeline detail; the pinned state survives snapshots. |
| 1.5 | Close the whole window with 4 tabs still open. | All 4 appear in Recently Closed tagged with the same window marker; the **window** group is visually grouped. |

## 2. Mass-close recovery point (the headline feature)

| # | Step | Expected result |
|---|------|-----------------|
| 2.1 | Open 8 tabs. Pin 3 of them. | â€” |
| 2.2 | Close the entire window (X button). | Within ~5 seconds: the vault records a **Recovery Point**; a Windows toast appears: *"N tabs just closed. Restore?"* (If toasts are disabled in Settings â†’ Notifications, verify the recovery point exists in the Timeline instead.) |
| 2.3 | In the app â†’ **Recently Closed** â†’ filter **Pinned only**. | The 3 pinned tabs from the closed window are listed. |
| 2.4 | Select them â†’ **Restore 3 in new window**. | A new browser window opens with the 3 tabs, **pinned**. |
| 2.5 | Filter to the **source** "Live capture". | The recovery rows carry it; the rest are unaffected. |

## 3. Restore semantics

| # | Step | Expected result |
|---|------|-----------------|
| 3.1 | Recently Closed â†’ check **skip already-open** â†’ restore a tab you already have open elsewhere. | Nothing opens (correctly skipped). |
| 3.2 | Same, with the checkbox off. | The tab opens again (duplicate, deliberately). |
| 3.3 | Restore a full window from Recently Closed via **Restore window**. | All its tabs reopen, pinned ones pinned, in one new window. |
| 3.4 | Re-pin: Pinned Vault -> **Re-pin currently pinned**. | Your live pinned sites re-open pinned in one new window; already-open ones are skipped (checkbox). |

## 4. Pinned-restore UX

| # | Step | Expected result |
|---|------|-----------------|
| 5.1 | Recently Closed -> press **Restore all pinned (N)** (N = pinned rows in view). | The pinned tabs open pinned in one new window. |
| 5.2 | After any restore, read the toast. | Shows the actual outcome (restored N tabs / failed reason / dispatched), not just Restoring. |
| 5.3 | Pinned Vault -> keep **new window** on -> **Re-pin currently pinned (N)**. | Your live pinned sites re-open pinned together. |
| 5.4 | Pinned Vault -> **Re-pin everything ever pinned (M)**. | Everything the vault ever recorded as pinned re-opens pinned, with original group names/colors. |
| 5.5 | Pinned Vault -> per-row **Restore**. | That one site opens pinned (as the active tab) in the new window. |
| 5.6 | Tray -> **Re-pin current pinned tabs**. | Same as 5.3 without opening the app. |

## 5. Timeline fidelity

| # | Step | Expected result |
|---|------|-----------------|
| 4.1 | Timeline â†’ pick any snapshot. | Windows, tab order, pins, groups shown exactly as captured. |
| 4.2 | **Restore this snapshot**. | The whole layout reopens in a new window. |
| 4.3 | With exclusions configured (Settings â†’ Recording â†’ Exclusions: `example.com`), open example.com tabs, snapshot, and check the snapshot. | example.com tabs are **absent** from the snapshot and from Recently Closed; the rest are recorded. |
| 4.4 | Timeline â†’ filter by browser and date range, then toggle **Recovery points only**. | The list narrows to matching snapshots only; the preview moves to a visible row instead of showing stale detail. |
| 4.5 | Timeline â†’ preview a snapshot and press **Open** on a single tab. | That URL opens in the default browser; the rest of the snapshot is untouched. |

## 6. Pause + retention

| # | Step | Expected result |
|---|------|-----------------|
| 5.1 | Tray or Settings â†’ **Pause recording**. Open/close tabs. | No new snapshots, no Recently Closed rows. Unpause â†’ capture resumes. |
| 5.2 | Settings → retention hourly = 7 days, daily = 90. | The live preview immediately shows kept recent/hourly/daily and deleted counts. Press **Prune now**; the counts refresh and closed-tab history is untouched (it is permanent). Retention also runs automatically once a day. |

## 7. Recover from the past (the anti-disaster feature)

| # | Step | Expected result |
|---|------|-----------------|
| 6.1 | Before doing anything, in your browser close a window with 3 tabs you care about. Wait â‰¤ 1 minute (session files are rewritten on an interval). | â€” |
| 6.2 | TabVault â†’ **Recover from the past**. | Your browser profiles are listed with every session/history file found, sizes and mtimes. |
| 6.3 | Click **Import** on the newest `Tabs_*` file. | Import reports "N tabs imported". They appear in Recently Closed with the `Chrome/Edge file` source badge. |
| 6.4 | Import the Firefox `recovery.jsonlz4` (if present). | Same flow; badge `Firefox file`. |
| 6.5 | Import the history `History` / `places.sqlite`. | Visit counts appear in **Most Used** (choose All time, or the period containing the last visit); no tab rows are created from history. |
| 6.6 | Import the same file twice. | Second import creates no duplicates (dedupe by URL key + close time window). |
| 6.7 | Import the `Sessions_Encrypted` (v20) file. | Clear explanation: *App-Bound Encryption â€” unreadable outside the browser; import the cleartext `Sessions/` mirror instead.* Nothing is fabricated. |

## 8. Encryption at rest (optional)

| # | Step | Expected result |
|---|------|-----------------|
| 7.1 | Settings â†’ **Encrypt database**. | Toggle succeeds; vault recreated encrypted; backups folder contains `tabvault-pre-migration-*.db`. |
| 7.2 | Restart the app with `TABVAULT_DB=â€¦` unset. | App opens normally (key unwraps transparently via DPAPI). |
| 7.3 | Try to open `%APPDATA%\TabVault\tabvault.db` in any SQLite tool. | "file is not a database" â€” no schema, no rows. |
| 7.4 | Toggle **off**. | Vault returns to plaintext; all data intact (verified by counts before/after). |

## 9. Tray + shortcuts

| # | Step | Expected result |
|---|------|-----------------|
| 8.1 | Close the window with X. | App remains in the tray (if "minimize to tray" is on). Tray → **Quit TabVault** exits for real. |
| 8.1b | Enable **Start with Windows**, sign out/in (or inspect the HKCU Run entry). | The value includes `--minimized`; at login TabVault starts in the tray without flashing a window. |
| 8.2 | Tray â†’ **Restore Last Closed Window** (or `Ctrl+Alt+R`). | The most recent closed window's tabs reopen. |
| 8.3 | `Ctrl+K` â†’ type a distinctive word from an old tab. | Result list shows it; Enter opens it in the browser. |
| 8.4 | `Alt+1`â€¦`Alt+6`. | Jumps to each screen. |

## 10. Restore-feedback & keyboard

| # | Step | Expected result |
|---|------|-----------------|
| 9.1 | Recently Closed → select rows with the keyboard: press `Tab` to the list, `â†“`/`â†‘` to move, `Space` to toggle selection, `Enter` to restore the focused row, `Esc` to clear. | Focus highlight follows the arrow keys; selection toggles; Enter restores; Esc clears. |
| 9.2 | Timeline â†’ focus the snapshot list, use `â†“`/`â†‘` (or `Home`/`End`) to move the selection, `Enter` to restore. | The detail pane follows the selection; Enter restores that snapshot into a new window. |
| 9.3 | Trigger a restore with the browser closed. | The toast reports the dispatch outcome (sent / failed / "tabs will open on next launch"), not just "restoringâ€¦". |
| 9.4 | Import a `Tabs_*` file, then **Recently Closed â†’ Group by source file**. | A banner per imported file (name, import time, counts) with that file's tabs under it; live captures sit under a "Live capture" banner. |

## 12. Import undo, comparison, backups and activity

| # | Step | Expected result |
|---|------|-----------------|
| 12.1 | Import a `Tabs_*` file, turn on **Group by source file**, press **Undo import** on its banner and confirm. | The confirmation states the exact tab/window row counts. Only that batch's rows disappear; live captures and other imports stay. Its batch status becomes `undone`. Re-import the same file: it imports again. |
| 12.2 | Timeline → preview a snapshot with two windows → press **Restore window** on one window. | Only that window's tabs open in a new browser window, with its pins and groups; the other window is untouched. |
| 12.3 | Timeline → **Compare snapshots…** → pick a before and after, press **Compare**. | Differences appear grouped by window: added in the later, removed in the later, and changed fields with each side's exact before/after value (URL, title, pinned, group, position). Open and Restore work on both sides. |
| 12.4 | Settings → **Local backups** → **Back up now**, then **Refresh** (or reopen Settings). | Every `.db` in `backups/` is listed newest first with time, size and readable/unreadable (encrypted backups show `readable · encrypted`). |
| 12.5 | With the browser host closed, **Restore** a readable backup and confirm. | A fresh `tabvault-pre-restore-*.db` (plus its `.key.dpapi` when the vault was encrypted) is created first; the chosen backup is put in place, `key.dpapi` is handled consistently, and the vault reopens. With a browser host still holding the vault, the restore reports the clear "open elsewhere" error and changes nothing. |
| 12.6 | Most Used → view the **Last 30 days** chart, hover/focus bars and switch **Visits** / **Active time**. | 30 daily bars appear oldest→newest with a readout per day; the switch updates both chart and list. With no rollups, the empty-state guidance appears. |
| 12.7 | Timeline → type a distinctive word from an old tab into the snapshot search box. | Matches appear grouped by snapshot, then window, with title/URL/domain; picking a hit loads that snapshot and highlights/scrolls to the matched window. With no snapshots, the text explains snapshots are only searchable once recorded. |
| 12.8 | Most Used → choose a browser in the header selector and in the chart header. | Top sites, totals and 30-day chart all follow that browser; All browsers restores the aggregate. A browser with no stats shows its own empty state. |
| 12.9 | Settings → enter a passphrase (8+ chars) → **Create portable bundle**; then **Import** it, and separately test **Import as plaintext**. | The bundle folder contains `tabvault.db`, `manifest.json` (encrypted flag, size, checksum), `key.dpapi` and `key.passphrase`. Import validates manifest/checksum before touching the vault, keeps a safety copy, re-wraps the key for this Windows user, and the plaintext option converts the restored vault back to plaintext. A wrong passphrase or damaged bundle changes nothing and reports why. |
| 12.10 | Timeline → look at a snapshot row with a predecessor, then press **Compare prev**. | The row shows a compact +N -M (and ~C when changed tabs exist) badge with no badge for the first snapshot. **Compare prev** opens the comparison view with both snapshots pre-selected and the diff already running. |
| 12.11 | Restore a backup, then press **Undo last restore** in the same session and confirm. | The vault and key from immediately before that restore are put back; the replaced vault is saved as a new `tabvault-pre-restore-*` copy. After the undo the banner disappears. Restarting the app also clears it. With a browser host holding the vault, the undo reports the clear error and the undo banner stays available. |
| 12.12 | Settings → Local backups → press **Verify** on a readable backup and on an unreadable one. | Readable backups report "passed the integrity check" (encrypted or plaintext as appropriate); unreadable ones explain they could not be opened. Corrupt/damaged files report the integrity findings. |
| 12.13 | Settings → Local backups → type in the filter box, switch All/Readable/Encrypted/Unreadable, and change the sort order. | Only matching backups are listed with an "N of M" count; newest/oldest/name/largest ordering works without touching the files. |
| 12.14 | Timeline → compare two snapshots → press **Export HTML report** and **Export JSON report**. | A `tabvault-compare-*.html` or `.json` file appears in `exports/` with the before/after summary and every added/removed/changed tab; the toast shows the path. The HTML opens standalone in a browser with no external resources. |
| 12.15 | Settings → Portable backup bundle → enter a custom folder (try `%APPDATA%\TabVault\custom-bundles` or a relative path) → **Save folder**, create a bundle, then **Use default**. | New bundles are written to the chosen folder and listed from there; import accepts bundles only from that folder. Clearing or **Use default** returns to `backups\portable`. A path that cannot be created reports a clear error. |
| 12.16 | Settings → weekly automatic bundle → save a passphrase, toggle **Weekly — on** (do this while the vault is encrypted and no passphrase is stored first to see the error). | Enabling without a stored passphrase for an encrypted vault is refused with a clear message. With one saved, `portable-passphrase.dpapi` appears beside the vault (not in the database), the status shows "Passphrase stored", and the next maintenance pass writes a bundle and records its path. Rotating keeps only the newest N bundles. |
| 12.17 | Settings → Diagnostics & storage → **Run diagnostics**, then **Optimize vault**. | A grid shows integrity OK, vault size, encryption, schema version, journal mode, page count/size, row counts, and last retention/backup times. Optimize reports before/after sizes and reclaimed space, then refreshes the diagnostics. |
| 12.18 | Settings → Export history → press **CSV (tabs)** and **CSV (snapshots)**. | Timestamped CSV files appear in `exports/` with quoted fields where needed; tabs CSV has URL/title/pinned/browser/profile/closedMs/group/active/visits/source/confidence and window/batch ids; snapshots CSV has id/takenMs/browser/profile/tab/window counts/reason/recovery/dropped. |
| 12.19 | Recently Closed → sort by each option, press **Open**, **Copy**, and **Clear filters** after applying a search/date/browser filter. | Rows reorder (including grouped view), Open launches the URL in the default browser, Copy puts the URL on the clipboard with a toast, and Clear filters resets search, pinned-only, browser, source and range. With no matches the empty state offers **Clear filters**. |
| 12.20 | Timeline → set **From** and **To** dates (including From after To). | The list shows only snapshots in that local-day range; clicking a range chip or **Clear dates** returns to the standard ranges. From after To shows a clear message and an empty list. |
| 12.21 | Recover from the past → type a file/profile word and switch All/Session/History files. | Only matching files stay visible, profiles with no matches disappear, the header shows the visible file count, and a no-match state offers **Clear filters**. Importing still works on the filtered rows. |
| 12.22 | Pinned Vault → change the sort selector and press **Copy** on a row. | Sort order changes between recently/first pinned, most pinned, title and domain; Copy places the site URL on the clipboard with a toast. |
| 12.23 | `Ctrl+K` → search a common word and use the All / Pinned / Closed tabs / Visited filters. | Results narrow to the selected kind/pinned filter, the counter shows "N of M", and keyboard navigation stays within the visible results. |
| 12.24 | Press `?` (or use the sidebar **Keyboard shortcuts**), then restart the app after switching screens. | The shortcut reference opens/closes with Escape/click; after restart the app reopens on the last screen you used. |
| 12.25 | Settings → Local backups → look at the summary line, press **Open folder**, **Delete** an unneeded backup, and confirm. | The newest backup name/age/size appears above the list; Open folder opens `backups/`; only that backup file disappears after Delete and the list refreshes. Delete the safety copy shown in the undo banner: the banner disappears after the list refreshes. |
| 12.26 | Settings → Portable backup bundle → save a schedule passphrase, press **Run now**, then **Verify** and **Delete** a bundle, and **Open folder**. | Run now creates a timestamped bundle using the stored passphrase and updates Last run/latest path; Verify reports manifest/checksum/readability (a bundle from another Windows user reports that the passphrase is needed); Delete removes only that bundle folder; Open folder opens the resolved folder. |
| 12.27 | Enable weekly bundles, inspect the schedule status, then press **Forget** and confirm. | The status shows the next run (a date after a run, otherwise "next hourly maintenance pass"); Forget removes `portable-passphrase.dpapi` and, for an encrypted enabled schedule, shows the warning that bundles will fail until a new passphrase is saved. |
| 12.28 | Settings → Diagnostics & storage → run diagnostics and optimize, copy the path. | The grid includes Last optimize after a VACUUM; **Copy path** copies the vault path and shows a toast. |
| 12.29 | Recently Closed → select several tabs → **Copy URLs**; Pinned Vault → filter → **Copy URLs**; Timeline → preview a snapshot → per-tab **Copy**. | Each action copies newline-separated URLs (or one URL) with a count/toast; clipboard contents match the visible selection. |
| 12.30 | Timeline → compare two snapshots → press **Open exports folder**; Global Search → open a result, reopen search, then press **Clear recent searches**. | The exports folder opens from the comparison view; the last search appears as a chip when search is reopened/empty and clicking it fills the query; Clear removes the chips and the stored preference. |
| 12.31 | Recover from the past → press **Open folder** on a profile card. | File Explorer opens that profile's folder; a missing profile folder reports "that folder no longer exists". |
| 12.32 | Trigger any toast with a screen reader running (or inspect the element). | Toasts are exposed as a polite live region (`role="status"` + `aria-live="polite"`). |
| 12.33 | Settings → Portable backup bundle → **Browse…**, pick a folder, then **Save folder**; also press **Import from folder…** and pick a bundle outside the configured root. | The native Windows folder picker opens; choosing a folder fills the field (Save folder applies it). Import from folder validates manifest, size, checksum, keys and database before replacing anything, saves a safety copy, and reports success or the exact validation error. Cancelling either picker changes nothing. |
| 12.34 | Settings → Local backups → **Preview** a readable backup and an unreadable/corrupt one; then press **Restore** on a readable backup. | Preview shows a read-only summary (snapshots, captured tabs, closed tabs/windows, schema version, encrypted/plaintext) with no vault changes; an unreadable backup shows its error. Restore loads the preview first, includes the counts in the confirmation, and explains clearly instead of restoring if the preview cannot be loaded. |
| 12.35 | Recently Closed → Shift-click two checkboxes far apart; use **Restore all visible**; use **Restore window** and **Window here** on a closed-window row; try a bulk restore with more than 20 tabs. | Shift-click selects the whole visible range; Restore all visible opens every shown tab; Window here opens the window's tabs in the current window; more than 20 tabs prompts for confirmation before opening. |
| 12.36 | Change sort/filter/date range/browser in Recently Closed, Timeline, Pinned Vault, Recover and Most Used; restart the app; then press each screen's reset action. | Each screen reopens with the last chosen view/filter restored. **Clear filters** / **Reset view** returns that screen to defaults without touching the vault (Recently Closed also resets sort, grouping and skip-open). |
| 12.37 | Inspect the portable folder picker in a non-Windows build (if any) or on an unsupported environment. | It reports a clear "only supported on Windows" error while the typed path field and `%VAR%` expansion still work. |
| 12.38 | Restore a backup, undo it, then import a portable bundle; in Settings open **Restore & undo log**, press **Export JSON**, then **Clear log** and confirm. | Newest entries appear with timestamp, action, ok/failed badge, encrypted badge, source filename, safety copy and error text when failed. Export writes `exports/tabvault-audit-*.json`; Clear empties the list without touching backups or vault data. Failed restore/import attempts are recorded with the error message. |
| 12.39 | `Ctrl+K` → search a term, choose a filter, press **Save search…** and name it; reopen search with an empty query; click the saved chip, then **Rename** and **Delete** it. | The saved search appears beside recent searches and restores both the query and filter; Rename/Delete persist locally and survive restart. No vault data is changed. |
| 12.40 | Settings → Diagnostics & storage → turn on **Daily scheduled integrity check** and **Weekly scheduled optimize**, then restart or wait for the hourly tick and run diagnostics. | After the tick, diagnostics shows Scheduled integrity OK/Failed with a timestamp; a failed check shows a warning with up to three messages and skips the scheduled VACUUM. With integrity OK, the weekly VACUUM runs once, updates Last optimize, and records its own status/error. |
| 12.41 | Use Tab/Shift+Tab inside Global Search, the shortcut reference and the snapshot comparison, then close each with Escape; use Up/Down/Home/End in the sidebar. | Focus stays trapped within the open dialog, Escape closes it, focus returns to the button/field that opened it, and sidebar arrow keys move between all rail buttons including Search and Shortcuts. |
| 12.42 | Timeline → compare two snapshots → press **Export CSV report**, then **Print report**. | CSV has one row per window added/removed, tab added/removed, or changed field with both snapshots' ids/capture times/browser/profile and before/after values. Print report writes a print-friendly HTML file, opens it, and (if the browser allows) opens the print dialog; `@media print` hides non-report chrome. |
| 12.43 | Recover from the past → select several files across profiles → **Import selected (N)**, then test a batch that includes a bad/locked file. | One confirmation names the file count; a progress card shows "Importing X of N"; successes land in Import results and failures in an Import failures card; the batch continues after a failure and ends with a succeeded/failed summary. |
| 12.44 | Recently Closed → open a row's **⋯** menu and use Copy/Open/Restore in new window/Restore here/Restore window/Window here/Undo import; Pinned Vault → open a card's **⋯** menu. | The menu opens near the trigger without being clipped by the virtualized list, focus moves into it, Up/Down/Home/End move between items, Escape or clicking outside closes it, and every action matches its inline counterpart. |
| 12.45 | Open **Overview** from the sidebar; press **Take snapshot** and **Back up now**; check backup health, recent activity and restore requests; use the shortcut buttons. | Today's/total counts, pending request count, backup readable count/newest backup, recent audit entries and request statuses are shown. Take snapshot queues a `capture_now` request that the extension handles on its next poll; Back up now writes a timestamped backup and refreshes the overview; shortcut buttons open Recover, Timeline or Recently Closed. |
| 12.46 | Settings → Restore & undo log → type in the filter box, choose action/result filters, toggle **Encrypted only**, then press **Export CSV**. | The list narrows with an "N of M" counter; a no-match state offers **Reset filters**. Export writes `exports/tabvault-audit-*.csv` with timestamp, action, source, safety backup, encrypted, ok and message columns. |
| 12.47 | Press `Ctrl+Shift+P` (or use the sidebar **Command palette**), type "backup" or "recover", move with arrows and press Enter. | The palette opens with focus in the search box; matching screens and actions narrow as typed; Enter runs the highlighted command and closes the palette; Escape or outside click closes it. Take snapshot, Back up now, pause/resume, retention pruning and export commands all work from it. |
| 12.48 | Settings → Settings export & import → **Export settings**, then **Preview** that file, and apply when keys differ. | Export writes `exports/tabvault-settings-*.json`; Preview lists each changed camelCase key with before and after values (or says no differences); Apply confirms, sanitizes values, saves settings, syncs autostart/tray pause, and leaves the vault database and backups untouched. A file outside exports or with a bad format is rejected with a clear error. |
| 12.49 | On Overview inspect the **First-run setup checklist** (with incomplete and complete states), use its buttons, press **Dismiss**, then use **Setup checklist** in the header to bring it back. | Each step shows done/todo; missing steps offer Recheck, Take snapshot, Back up now or Open Settings; the dismissed state persists locally and the header button restores it. With all four steps done the checklist says everything is set up. |
| 12.50 | Settings → type "portable" or "retention" in the search box, then type gibberish and clear it. | Only matching sections remain visible (an "N sections" count appears); the first match scrolls into view; controls keep their values when hidden; no-match shows a clear message with **Clear search**. |
| 12.51 | Pinned Vault → tick several cards, press **Select all visible**, **Restore selected (N)**, then **Clear selection**. | Selection count updates in the button; bulk restore uses the current new-window/skip-already-open options and reports N sites requested; Clear selection empties checks. Per-row buttons and menus still work. |
| 12.52 | Timeline → select a snapshot → **Export CSV**; also run "Export latest snapshot tabs as CSV" from the command palette. | Timeline writes `exports/tabvault-snapshot-<id>-*.csv` with snapshot metadata and window/pin/group columns for every captured tab. The palette exports the newest snapshot's tabs. |
| 12.53 | Settings → Local backups → **Preview** a readable backup that has snapshots, and one without. | The preview lists up to five sample tab titles/URLs (with pinned badges) from the newest snapshot; a backup with no snapshots says so clearly, and an unreadable backup still shows its error. |
| 12.54 | On Recently Closed press `Ctrl+F` from anywhere in the list, then type a query. | The search box scrolls into view, receives focus with its text selected, and the browser's own find bar does not open. The shortcut reference lists Ctrl + F under Recently Closed. |
| 12.55 | Timeline with no snapshots recorded → inspect the empty state. | A **Recover from the past** button appears and opens the Recover screen; with snapshots present but filtered empty, no button is shown. |
| 12.56 | Snapshot comparison → check the header summary and press **Copy summary**, then paste into Notepad. | The header shows added/removed/changed totals across windows; the clipboard contains a plain-text summary with before/after metadata, tab/window counts and the same totals; a toast confirms the copy. |
| 12.57 | Pinned Vault → press **Export CSV**, and run "Export pinned-site history as CSV" from the command palette. | Both write `exports/tabvault-pinned-<stamp>.csv` with browser, profile, domain, title, URL, first/last pinned times, pin count, current state, group name and group color; fields containing commas/quotes are escaped. |
| 12.58 | Pinned Vault → **Re-pin everything ever pinned (N)** → cancel, then accept. | The confirmation names the exact count N; Cancel queues nothing; OK queues one restore request for all N sites with the current restore options. |
| 12.59 | Recently Closed → apply a filter and sort, then press **Export filtered CSV**. | `exports/tabvault-closed-view-<stamp>.csv` contains every row matching the current filters, in the chosen sort order, with URL, title, pin, browser, profile, close time and group columns escaped for CSV. With no matches the button is disabled. |
| 12.60 | Recently Closed → hover a row's relative close time. | A tooltip shows the exact close date and time; the relative label itself is unchanged. |
| 12.61 | Timeline → press `/` when focus is outside any field, then type; also check the browser filter. | The snapshot search box receives focus (no `/` typed into it); the browser select lists only browsers that have recorded snapshots, with All browsers default; pressing `/` inside a text field types normally. |
| 12.62 | Timeline → Compare snapshots… → press Enter in either picker after choosing two different snapshots; compare snapshots from different browsers or profiles. | Enter runs the comparison when both sides are chosen (and does nothing while loading); a warning line appears in the summary when before and after come from different browsers or profiles, and disappears when they match. |
| 12.63 | Settings → **Reset to defaults** → cancel, then confirm; also type a custom capture interval (for example 45) and press Enter, then try 1 and 9999. | Confirmation explains the vault, backups and history are untouched; confirming restores defaults and syncs autostart/tray settings; 45 is saved and clamped to 5–3600 on blur/Enter; invalid text reverts with a clear message. |

## 13. Failure drills

| # | Step | Expected result |
|---|------|-----------------|
| 9.1 | Restart the browser (so the service worker restarts). | Popup re-shows "host connected"; queued events flush (visible if you had any pending). |
| 9.2 | Rename `com.tabvault.host.json`'s target in the registry to a bogus path. | Popup says host offline with the exact reason; app still opens; history untouched. Restore the key to fix. |
| 9.3 | Start two browsers at once (Chrome + Edge). | Both capture independently into the same vault (different `browser` values). |
