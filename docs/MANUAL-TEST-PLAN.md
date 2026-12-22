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

## 13. Failure drills

| # | Step | Expected result |
|---|------|-----------------|
| 9.1 | Restart the browser (so the service worker restarts). | Popup re-shows "host connected"; queued events flush (visible if you had any pending). |
| 9.2 | Rename `com.tabvault.host.json`'s target in the registry to a bogus path. | Popup says host offline with the exact reason; app still opens; history untouched. Restore the key to fix. |
| 9.3 | Start two browsers at once (Chrome + Edge). | Both capture independently into the same vault (different `browser` values). |
