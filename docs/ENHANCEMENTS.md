# TabVault Enhancement Register

This register tracks **500 concrete feature enhancements** for TabVault. It is
organized by area and numbered 1–500 so items can be referenced individually.

**Status key**

- ✅ — implemented in this enhancement pass (static review only in the
  environment where it was written; run `cargo test --workspace`,
  `cd app && npm run typecheck && npm run build` to verify).
- ◻ — planned / backlog; concrete enough to implement without further design.

**Current count:** 110 of the 500 register items are marked implemented (in
addition to the 20 new features listed below); the remaining 390 are concrete
backlog items, not yet coded.

The companion list of 20 new features delivered with this pass:

1. Undo the last restore (Settings + in-memory safety record)
2. Export snapshot comparison as HTML/JSON report
3. Choose a custom portable bundle folder (`%VAR%` expansion, relative path support)
4. Weekly scheduled portable backup bundles (DPAPI passphrase outside the DB)
5. Vault diagnostics card (integrity, file/page stats, row counts)
6. Optimize vault (VACUUM) with reclaimed-space report
7. CSV export of closed-tab history
8. CSV export of snapshot timeline
9. Backup integrity verification (`PRAGMA integrity_check` per backup)
10. Backup list search, filter and sort
11. Recently Closed sort order selector
12. Recently Closed per-row Open and Copy URL
13. Timeline custom From/To date range
14. Recover from the past file/kind filters
15. Pinned Vault sort selector and Copy URL
16. Global Search kind filters (All / Pinned / Closed / Visited)
17. Keyboard shortcut reference (`?` and sidebar entry)
18. UI error boundary with reload and error details
19. Remember the last screen between launches
20. Copy URL actions across Recently Closed, Pinned Vault and comparison views

---

## 1. Recently Closed (1–25)

1. ✅ Add a sort selector (newest, oldest, title, domain, most active time).
2. ✅ Add a per-row **Open** button that launches the URL in the default browser.
3. ✅ Add a per-row **Copy** button that copies the URL to the clipboard.
4. ✅ Add a **Clear filters** button that resets search, pinned-only, browser, source and range.
5. ✅ Show a "no tabs match these filters" empty state with a clear-filters action.
6. ✅ Remember the filter, sort and grouping choices in localStorage.
7. ✅ Add a **Restore all visible** action separate from "Restore all pinned".
8. ✅ Support Shift-click range selection across visible rows.
9. ✅ Add **Copy selected URLs** (newline-separated) for the current selection.
10. ◻ Export the current filtered view to CSV directly from the toolbar.
11. ◻ Show a "already in list" duplicate badge for repeated URLs.
12. ◻ Add a **Hide imported** quick toggle alongside pinned-only.
13. ◻ Show exact close timestamps in a tooltip on relative times.
14. ◻ Add `Ctrl+F` to focus the Recently Closed search box.
15. ◻ Highlight matching search terms inside titles and domains.
16. ◻ Make grouped-view banners sticky within the virtualized list.
17. ◻ Allow closed-window groups to collapse and expand.
18. ◻ Add a per-row "Why was this recorded?" provenance popover.
19. ◻ Add an "unpinned only" state to the pinned filter.
20. ✅ Add **Undo import** to a per-row overflow menu when a batch id exists.
21. ✅ Confirm before restoring more than 20 tabs at once.
22. ◻ Add a per-row "Restore here" action in addition to the current-window bulk button.
23. ◻ Show the original tab position in row details.
24. ◻ Show the imported file path in a tooltip for imported rows.
25. ◻ Add keyboard shortcut documentation to the empty state.

## 2. Timeline (26–50)

26. ✅ Add custom **From** and **To** date pickers that filter snapshots by local day.
27. ✅ Add a **Clear dates** button that returns to the preset ranges.
28. ✅ Validate that From is before To and show a clear message.
29. ✅ Clear custom dates when a preset range chip is selected.
30. ◻ Display the active custom date range in the screen subtitle.
31. ✅ Remember the last range, browser, dates and recovery-only state across launches.
32. ◻ Restrict snapshot search to the current date range.
33. ◻ Show per-window match counts in snapshot search results.
34. ◻ Add `/` to focus the snapshot search box.
35. ✅ Add **Copy URL** to preview tabs next to **Open**.
36. ◻ Add **Open all tabs in window** with a confirmation showing the tab count.
37. ◻ Show a "will be pruned soon" hint on snapshots passing a retention boundary.
38. ◻ Add a calendar button that jumps the list to a chosen date.
39. ◻ Add "compare with first/last in range" shortcuts to the compare picker.
40. ◻ Show added/removed/changed counts on the preview header.
41. ◻ Export the selected snapshot's tabs to CSV.
42. ◻ Page very large snapshot windows instead of rendering every tab at once.
43. ◻ Pin the selected snapshot preview while scrolling the list.
44. ◻ Allow snapshot search to filter pinned tabs only.
45. ◻ Use a distinct icon for recovery points in the list.
46. ◻ Collapse empty windows in the preview (snapshots with zero-tab windows).
47. ◻ Add internal deep links to a specific snapshot id.
48. ◻ Add an optional auto-refresh interval for the Timeline list.
49. ◻ Populate browser filter options from actual snapshot data instead of a static list.
50. ◻ Link the empty Timeline state to **Recover from the past**.

## 3. Snapshot comparison & reports (51–75)

51. ✅ Export the comparison as a standalone HTML report into `exports/`.
52. ✅ Export the comparison as JSON into `exports/`.
53. ✅ Keep the HTML report fully self-contained (inline CSS, no network requests).
54. ✅ Show the exported report path in a toast.
55. ✅ Add CSV export for comparisons.
56. ◻ Make report tab URLs clickable links.
57. ◻ Add per-change collapse/expand for long changed-field tables.
58. ◻ Include app version and export timestamp metadata in reports.
59. ✅ Add print-friendly page styles to the HTML report.
60. ◻ Add **Copy summary** to the clipboard from the comparison view.
61. ◻ Filter changes by field type (URL, title, pinned, group, order).
62. ◻ Flag windows whose only difference is tab reordering.
63. ◻ Persist the selected before/after snapshots while the dialog is closed.
64. ◻ Add **Export all comparisons** for the current session.
65. ◻ Add a side-by-side diff layout toggle.
66. ◻ Show added/removed/changed totals in the comparison header.
67. ◻ Add an app deep link from exported reports back to the comparison.
68. ◻ Include snapshot reason and recovery-point flags in reports.
69. ◻ Warn when the two snapshots belong to different browsers/profiles.
70. ◻ Auto-run the diff when both pickers change after the first compare.
71. ◻ Page huge diffs instead of rendering every changed row.
72. ◻ Add **Restore window** for an entire window from the comparison view.
73. ◻ Support Enter in the comparison pickers to run the comparison.
74. ◻ Return focus to the opener after closing the comparison dialog.
75. ✅ Add an **Open exports folder** button next to report export actions.

## 4. Pinned Vault (76–100)

76. ✅ Add a sort selector (recently pinned, first pinned, most pinned, title, domain).
77. ✅ Add a **Copy** URL button on each pinned-site card.
78. ✅ Add **Copy all visible URLs** for the filtered pinned list.
79. ◻ Export the pinned-site history to CSV.
80. ◻ Add a group-by-domain view for pinned sites.
81. ◻ Show a small pin-count history sparkline per site.
82. ◻ Show the last snapshot in which a site was seen pinned.
83. ◻ Add a "never restored" filter.
84. ◻ Support bulk restore of selected pinned sites.
85. ◻ Confirm before **Re-pin everything ever pinned** with the exact count.
86. ◻ Add a "restore into current window" option for pinned sites.
87. ◻ Show per-site pin history details (first/last/count timeline).
88. ◻ Preview group color choices consistently with browser colors.
89. ◻ Add search by group color.
90. ✅ Remember pinned-vault sort/filter preferences.
91. ◻ Link the empty pinned state to setup guidance for pinning in a browser.
92. ◻ Add arrow-key navigation through pinned-site cards.
93. ◻ Make Enter restore the focused pinned-site card.
94. ◻ Add a "hide from pinned vault" suppression flag.
95. ◻ Track restore counts per pinned site.
96. ◻ Show a consistent favicon letter fallback when favicon loading fails.
97. ✅ Add **Copy title** beside **Copy URL** (in the pinned-site action menu).
98. ◻ Add batch copy URLs for a selection of pinned sites.
99. ◻ Export pinned history as JSON.
100. ◻ Virtualize the pinned grid for very large histories.

## 5. Most Used & activity chart (101–125)

101. ◻ Show visits and active-time bars side by side when both metrics are meaningful.
102. ◻ Add percentage labels to top-site bars.
103. ◻ Click a chart bar to filter top sites to that day.
104. ◻ Add a week-over-week trend indicator per site.
105. ◻ Add a top-domains aggregation toggle.
106. ◻ Add an "exclude from stats" link that adds a domain to Settings exclusions.
107. ◻ Export top sites to CSV.
108. ◻ Make the activity chart keyboard-navigable day by day.
109. ◻ Show exact date and metric values in the chart tooltip.
110. ◻ Link the empty chart state to **Recover from the past** history import.
111. ◻ Add a limit selector (top 10 / 25 / 50 / 100).
112. ✅ Remember metric/window/browser selections.
113. ◻ Add a per-browser breakdown of top sites.
114. ◻ Add a **Show all sites** pagination control.
115. ◻ Format active-time tooltips consistently with the list.
116. ◻ Add a name-sort option to the Most Used list.
117. ◻ Export the 30-day activity series to CSV.
118. ◻ Highlight unusual spikes in the activity chart.
119. ◻ Document local-day boundaries for rollups in the chart help text.
120. ◻ Add search within top sites.
121. ◻ Add **Copy URL** on top-site rows.
122. ◻ Add a pinned-only statistics filter.
123. ◻ Add a compare-two-periods view.
124. ◻ Add an accessible text summary of the chart for screen readers.
125. ◻ Show loading skeletons instead of empty states while stats load.

## 6. Global Search & command palette (126–150)

126. ✅ Add kind filter chips (All, Pinned, Closed tabs, Visited).
127. ✅ Show an "N of M" result counter when a filter is active.
128. ✅ Show a filter-aware empty state explaining how to widen results.
129. ✅ Raise the fetch cap to 150 so client-side filtering has more to work with.
130. ◻ Add inline search-syntax help (prefix, quoted phrases).
131. ◻ Add a `domain:` filter operator.
132. ✅ Remember recent searches locally.
133. ✅ Allow saving named searches.
134. ◻ Add scope shortcuts (`pin:`, `closed:`) mapped to the filter chips.
135. ◻ Include matching snapshot tabs in global search results.
136. ◻ Highlight matched terms inside result titles.
137. ◻ Add a keyboard shortcut to copy the selected result URL.
138. ◻ Add Ctrl+Enter to open a result in a new window.
139. ◻ Add a fuzzy/prefix matching toggle.
140. ◻ Show distinct icons per result kind instead of raw text.
141. ◻ Add a per-result action menu (Open, Copy, Restore).
142. ✅ Persist recent searches in localStorage.
143. ◻ Keep results open when opening with Ctrl+Enter.
144. ◻ Show a "searching…" state while the debounce runs.
145. ◻ Add a result-limit selector.
146. ◻ Group results by domain when multiple results share one.
147. ◻ Add PageUp/PageDown navigation in results.
148. ◻ Make Escape clear a non-empty query first, then close on the second press.
149. ◻ Export the current search results to CSV.
150. ◻ Show a footer hint about the FTS index coverage.

## 7. Recover from the past (151–175)

151. ✅ Add a text filter for file name, kind, profile and browser.
152. ✅ Add All files / Session files / History files kind filters.
153. ✅ Show the visible file count alongside the filters.
154. ✅ Show a filtered empty state with a clear-filters action.
155. ✅ Match files against the profile's browser/display name/path.
156. ◻ Sort recovered files by modified time (newest first) by default.
157. ✅ Support selecting multiple files and importing them sequentially.
158. ◻ Show detected browser versions when available.
159. ◻ Summarize encrypted/unreadable files in a filter summary.
160. ✅ Remember Recover filter preferences.
161. ◻ Add `/` to focus the file filter.
162. ◻ Make profile cards collapsible.
163. ◻ Show the last import time for each file that has been imported.
164. ✅ Show per-file import progress while a large file is read.
165. ✅ Add a batch "import history + sessions" action with confirmation.
166. ◻ Add an "only importable files" toggle.
167. ◻ Add a copy-path button for profile and file paths.
168. ✅ Add an "open profile folder" button.
169. ◻ Retry locked-file copies with a clear message after a short wait.
170. ◻ Display file format details (SNSS version, compression, encryption).
171. ◻ Add per-profile rescan without rescanning everything.
172. ◻ Explain where portable browser installations are checked.
173. ◻ Link each import result row to Recently Closed grouped by that batch.
174. ◻ Show a "duplicate" badge per outcome when everything was already imported.
175. ◻ Audit accessible names for every import and seed button.

## 8. Backups & restore (176–200)

176. ✅ Add **Undo last restore** using the in-memory pre-restore safety record.
177. ✅ Add per-backup **Verify** that runs `PRAGMA integrity_check` read-only.
178. ✅ Add backup name/path search, filter and sort controls.
179. ✅ Show an undo banner with the safety copy name and restore time.
180. ✅ Show verification results (readable/integrity/messages) via toast.
181. ✅ Include the backup's tab/snapshot summary in the restore confirmation.
182. ◻ Show a clear expiry hint when the undo safety copy has been pruned.
183. ✅ Add a **Delete backup** action with confirmation.
184. ✅ Preview a backup's row counts before restoring.
185. ◻ Take an automatic backup when the app exits.
186. ◻ Add a pre-restore backup-integrity check before swapping files.
187. ◻ Exclude `tabvault-pre-restore-*` copies from rotation pruning.
188. ✅ Show a "newest backup" age and size summary at the top of the backups card.
189. ◻ Export the backup list to CSV.
190. ✅ Add an **Open backups folder** button.
191. ◻ Show a progress state for restores of very large vaults.
192. ◻ Support a multi-level undo stack for restores in one session.
193. ◻ Warn if a backup's schema version is newer than the running app.
194. ◻ Show backup metadata (size, modified, encrypted, readable) in a details panel.
195. ◻ Validate a backup fully before allowing the Restore button.
196. ◻ Explain how to close browser hosts when a restore hits a lock.
197. ◻ Add keyboard shortcuts for restoring the focused backup.
198. ◻ Show the safety-copy path with a copy-to-clipboard button.
199. ◻ Include backup verification results in diagnostics.
200. ◻ Add a configurable "keep N pre-restore copies" limit.

## 9. Portable bundles & scheduling (201–225)

201. ✅ Add a configurable portable bundle folder setting.
202. ✅ Expand `%VAR%` references and resolve relative paths from the data folder.
203. ✅ Add optional weekly automatic portable bundle creation.
204. ✅ Store the schedule passphrase DPAPI-protected in a file outside the database.
205. ✅ Show schedule status: stored passphrase, last run, last error, latest bundle path.
206. ✅ Rotate old scheduled bundles according to `portableKeep`.
207. ✅ Add **Use default** to return to `backups/portable`.
208. ✅ Add a **Run now** action for immediate scheduled bundle creation.
209. ✅ Show the next scheduled run time (last run + 7 days) in the schedule status.
210. ◻ Revalidate an enabled schedule when encryption is toggled.
211. ✅ Allow importing a bundle from any folder via a native folder picker.
212. ◻ Add drag-and-drop import for a bundle folder.
213. ◻ Show bundle contents and size before importing.
214. ◻ Allow a custom bundle name prefix.
215. ✅ Add **Delete bundle** with confirmation.
216. ✅ Add a **Verify bundle** button that re-checks manifest size and BLAKE3.
217. ◻ Require confirming the passphrase when importing as plaintext.
218. ◻ Show how old the stored schedule passphrase is.
219. ◻ Support rotating the schedule passphrase without re-exporting bundles.
220. ✅ Add an **Open folder** button next to the resolved portable folder.
221. ◻ Export a JSON index of portable bundles.
222. ◻ Notify on weekly bundle success or failure.
223. ◻ Document catch-up behavior when the app was closed on the scheduled day.
224. ◻ Support daily / weekly / monthly schedule choices.
225. ◻ Confirm before replacing a stored schedule passphrase.

## 10. Encryption & security (226–250)

226. ✅ Validate that schedule passphrases are at least 8 characters.
227. ✅ Write the schedule passphrase to `portable-passphrase.dpapi` with DPAPI.
228. ✅ Restore or remove `key.dpapi` together with the vault during undo.
229. ◻ Require confirmation before decrypting the vault.
230. ◻ Require the current schedule passphrase before replacing it.
231. ◻ Add an idle auto-lock option for the UI.
232. ◻ Clear passphrase inputs when the Settings screen loses focus.
233. ◻ Add an optional "clear clipboard after copying a URL" setting.
234. ◻ Show the encryption state in the sidebar status pill.
235. ◻ Detect a missing `key.dpapi` at startup and offer backup restore guidance.
236. ◻ Detect Windows credential changes and prompt to re-wrap the DPAPI key.
237. ◻ Display a short vault-key fingerprint in diagnostics.
238. ◻ Add a recovery wizard link when the encrypted vault cannot be opened.
239. ◻ Warn that importing an encrypted bundle as plaintext removes at-rest encryption.
240. ◻ Add a setting to redact sensitive URL paths in exported reports.
241. ◻ Add secure deletion of old pre-restore copies as an option.
242. ✅ Log restore/undo operations to a local audit log.
243. ◻ Add a passphrase strength meter for bundle passphrases.
244. ◻ Add a "Lock vault" tray action that drops the DB connection until unlocked.
245. ◻ Add an option to lock the vault when the window is hidden to the tray.
246. ◻ Verify backup encryption metadata matches the key probe result.
247. ◻ Include key presence flags in backup verification output.
248. ◻ Document `portable-passphrase.dpapi` in `docs/PERMISSIONS.md`.
249. ◻ Add an option to encrypt the portable manifest metadata.
250. ✅ Add a **Forget** button that removes the DPAPI schedule passphrase file.

## 11. Settings & preferences (251–275)

251. ✅ Add the portable folder field to Settings.
252. ✅ Add portable schedule fields to the persisted settings model.
253. ✅ Clamp `portableKeep` and normalize the folder path in `Settings::sanitize`.
254. ✅ Tolerate older settings JSON without the new portable fields.
255. ◻ Add a settings search/filter box.
256. ◻ Add a **Reset to defaults** button with confirmation.
257. ✅ Add settings JSON import/export.
258. ◻ Allow typing a custom capture interval value.
259. ◻ Explain retention tiers with example counts in plain language.
260. ◻ Add section navigation links at the top of Settings.
261. ◻ Warn before leaving Settings with unsaved text edits.
262. ◻ Add a show/hide toggle for passphrase inputs.
263. ◻ Audit keyboard focus order through every Settings control.
264. ◻ Split advanced options into a separate collapsible section.
265. ◻ Show app version and build metadata in Settings.
266. ◻ Show data-folder size in the Settings header.
267. ◻ Make "Open folder" actions consistently open the relevant folder.
268. ◻ Preview theme choices with swatches.
269. ◻ Standardize confirmation text for all destructive actions.
270. ◻ Link help tooltips to relevant docs sections.
271. ◻ Remember which Settings section was last viewed.
272. ◻ Disable Settings mutation controls during encryption migration.
273. ✅ Add a copy-path button next to the vault path in diagnostics.
274. ◻ Add a toast duration preference.
275. ◻ Add explicit `aria-label`s to every Settings input and select.

## 12. Keyboard, accessibility & navigation (276–300)

276. ✅ Add a keyboard shortcut reference opened with `?`.
277. ✅ Add a sidebar **Keyboard shortcuts** entry.
278. ✅ Remember the last selected screen between launches.
279. ✅ Add an error boundary with error details and a reload button.
280. ✅ Close the shortcut reference with Escape.
281. ✅ Trap keyboard focus inside modal dialogs.
282. ✅ Restore focus to the opener when a modal closes.
283. ✅ Add arrow-key navigation in the sidebar.
284. ◻ Add a skip-to-content link.
285. ✅ Announce toasts through an `aria-live` region.
286. ◻ Add a high-contrast theme option.
287. ◻ Respect `prefers-reduced-motion`.
288. ◻ Add a UI font-size adjustment option.
289. ◻ Allow customizing keyboard shortcuts.
290. ◻ Add a global shortcut to pause/resume recording.
291. ◻ Add a global shortcut to open Settings.
292. ◻ Audit visible focus rings on all interactive elements.
293. ◻ Use table semantics for diagnostic key/value output.
294. ◻ Add tooltips to every icon-only button.
295. ◻ Add keyboard shortcuts to confirmation dialogs.
296. ◻ Announce screen changes to assistive technology.
297. ◻ Remember scroll positions per screen.
298. ◻ Support opening a screen through a URL hash or deep link.
299. ◻ Fix tab order across Recently Closed row action buttons.
300. ◻ Add a localization scaffold for UI strings.

## 13. Performance & virtualization (301–325)

301. ◻ Virtualize the Pinned Vault grid for large lists.
302. ◻ Memoize filtered and sorted Pinned Vault rows.
303. ◻ Run integrity diagnostics off the UI thread.
304. ◻ Throttle `timelineChanges` recomputation on rapid reloads.
305. ◻ Cache snapshot detail responses within a session.
306. ◻ Virtualize the backup list above a threshold.
307. ◻ Review indexes for date-range and browser-filtered queries.
308. ◻ Cap snapshot search work for very broad terms.
309. ◻ Batch `timelineChanges` calls across loaded rows.
310. ◻ Avoid re-rendering the whole list when only the sort changes.
311. ◻ Cache favicon failures to avoid repeated network attempts.
312. ◻ Lazy-load the activity chart module.
313. ◻ Cancel stale IPC requests when filters change.
314. ◻ Debounce settings text-field saves.
315. ◻ Make diagnostics incremental for large vaults.
316. ✅ Add an optional scheduled VACUUM maintenance run.
317. ◻ Stream CSV exports instead of building large strings.
318. ◻ Add a memory check for the 100k-row list budget.
319. ◻ Add startup timing instrumentation in debug builds.
320. ◻ Reuse the last dashboard snapshot while focus refresh runs.
321. ◻ Measure first paint and report it in diagnostics.
322. ◻ Cache last dashboard counts between window focuses.
323. ◻ Debounce window-focus refresh bursts.
324. ◻ Avoid duplicate initial Timeline loads in React StrictMode.
325. ◻ Tune virtualizer overscan based on row height.

## 14. Database & maintenance (326–350)

326. ✅ Add a diagnostics command reporting integrity, counts, sizes and schema version.
327. ✅ Add a VACUUM command with before/after page-usage reporting.
328. ✅ Sanitize and clamp the new portable settings fields.
329. ◻ Take a backup automatically before running VACUUM.
330. ◻ Add an auto-VACUUM threshold setting.
331. ✅ Run a periodic integrity check from the maintenance thread.
332. ◻ Compute and display a page-fragmentation metric.
333. ◻ Show schema version and migration history in the UI.
334. ◻ Add a migration dry-run test harness.
335. ◻ Checkpoint the WAL when the main window closes.
336. ◻ Monitor and display WAL file size in diagnostics.
337. ◻ Add observability for SQLite busy retries.
338. ◻ Add a rebuild-FTS-index maintenance command.
339. ◻ Add a REINDEX maintenance command.
340. ◻ Add an index-usage analysis report.
341. ◻ Validate imported timestamps for sanity ranges.
342. ◻ Clean up orphaned import-batch rows.
343. ◻ Add a snapshot dedupe audit.
344. ◻ Show progress feedback while VACUUM runs.
345. ◻ Add a query timeout guard for diagnostics.
346. ◻ Use a read-only connection for diagnostics and verification.
347. ◻ Keep a schema backup before every migration.
348. ◻ Link the corruption guide from integrity-check failures.
349. ✅ Record and display the last VACUUM timestamp.
350. ◻ Add tests for settings sanitize, path resolution and CSV helpers.

## 15. Exports & data portability (351–375)

351. ✅ Add closed-tab history CSV export.
352. ✅ Add snapshot timeline CSV export.
353. ✅ Add comparison HTML/JSON report export.
354. ✅ Show export paths in toast notifications.
355. ◻ Add CSV import for closed-tab rows.
356. ◻ Export the current filtered Recently Closed view.
357. ◻ Export pinned-site history as CSV.
358. ◻ Export the activity chart series as CSV.
359. ◻ Export diagnostics as JSON.
360. ◻ Add an optional UTF-8 BOM for Excel CSV compatibility.
361. ◻ Make the export folder configurable.
362. ◻ Add a configurable export filename prefix.
363. ◻ Add an **Open exports folder** action to the export toast.
364. ◻ Add a "zip all exports" action (external tool or existing zip support).
365. ◻ Export comparisons as CSV.
366. ◻ Guard CSV exports against spreadsheet formula injection.
367. ◻ Show progress for large exports.
368. ◻ Stream large JSON exports.
369. ◻ Include an export manifest with counts and a checksum.
370. ◻ Accept CSV in the seed importer.
371. ◻ Accept a dropped folder for portable bundle import.
372. ◻ Document every export format in the README.
373. ◻ Export only selected tabs from Recently Closed.
374. ◻ Export one snapshot window's tabs.
375. ◻ Export the backup listing as JSON.

## 16. Browser extension capture & queue (376–400)

376. ◻ Persist the pending queue safely across extension updates.
377. ◻ Show a user-visible warning when the queue cap is reached.
378. ◻ Retry queue flushes with exponential backoff.
379. ◻ Prevent overlapping queue flush calls.
380. ◻ Batch multiple snapshot updates into one host message when possible.
381. ◻ Reflect the vault's pause state in the extension popup.
382. ◻ Show queue depth in the popup.
383. ◻ Show the last host error in the popup.
384. ◻ Capture tab group colors consistently across browsers.
385. ◻ Tag incognito windows in captured snapshots.
386. ◻ Document startup snapshot suppression behavior.
387. ◻ Improve active-time sampling around focus changes.
388. ◻ Treat discarded/restored tabs accurately.
389. ◻ Handle prerender tab replacement events without phantom closes.
390. ◻ Record pin-state changes without waiting for a close.
391. ◻ Ignore pure tab reorder events for identity tracking.
392. ◻ Show a badge with queued event count.
393. ◻ Reduce service worker wakeups for idle browsers.
394. ◻ Audit Firefox event-page compatibility.
395. ◻ Minimize data collection for excluded sensitive hosts.
396. ◻ Add an option to exclude a whole browser profile.
397. ◻ Make the popup fully keyboard accessible.
398. ◻ Add a short first-run onboarding screen in the popup.
399. ◻ Warn when extension and host versions differ.
400. ◻ Migrate stored queue schema across extension updates.

## 17. Native host & protocol (401–425)

401. ◻ Add a protocol version handshake between extension and host.
402. ◻ Reject oversized payloads with a clear error message.
403. ◻ Return structured JSON error objects from the host.
404. ◻ Expand the host `--selftest` coverage.
405. ◻ Add host log rotation.
406. ◻ Add a configurable host idle timeout.
407. ◻ Improve writer coordination when both processes write close events.
408. ◻ Add exponential backoff for SQLite busy errors in the host.
409. ◻ Flush pending writes on graceful host shutdown.
410. ◻ Expose restore-job lease details in the UI.
411. ◻ Report restore-job completion/failure results from the extension.
412. ◻ Show restore retry counts in the UI.
413. ◻ Add a host diagnostics command surfaced in Settings.
414. ◻ Detect host version drift from the app.
415. ◻ Add a timeout for restore acknowledgements.
416. ◻ Add tests for UTF-8 edge cases in native-messaging frames.
417. ◻ Test paths with non-ASCII Windows usernames.
418. ◻ Load-test large snapshot payload handling.
419. ◻ Validate URLs before writing them to the vault.
420. ◻ Rate-limit incoming snapshots per second.
421. ◻ Show a last-seen timestamp for the host in the popup.
422. ◻ Validate the native-messaging manifest at install time.
423. ◻ Add a registration verification command to the installer scripts.
424. ◻ Batch close-event writes for bursts.
425. ◻ Apply backpressure when the vault is locked by another process.

## 18. UI polish, empty states & feedback (426–450)

426. ◻ Use consistent loading skeletons instead of plain loading text.
427. ◻ Include a recovery action in error toasts where possible.
428. ◻ Audit confirmations for every destructive action.
429. ◻ Add a dismiss button to toasts.
430. ◻ Offer **Undo last restore** directly from a restore success toast.
431. ◻ Rewrite Most Used empty states with concrete next steps.
432. ◻ Add a clear-filters hint to the Global Search empty state.
433. ◻ Show progress bars for long-running operations.
434. ◻ Disable action buttons consistently while async work is running.
435. ◻ Explain why disabled buttons are disabled via tooltips.
436. ◻ Add a 12/24-hour time format preference.
437. ◻ Keep relative times updating live.
438. ◻ Standardize "copied" toast wording across screens.
439. ◻ Show the active filter count on filter buttons.
440. ◻ Add keyboard-hint chips to empty states.
441. ✅ Restore focus after overlays close.
442. ◻ Improve layout at narrow window widths.
443. ◻ Verify icon crispness at high DPI.
444. ◻ Audit color contrast in both themes.
445. ◻ Ensure hover states on every clickable row/card.
446. ◻ Add scroll affordances for long panels.
447. ◻ Standardize badge terminology (pinned, recovery point, encrypted).
448. ◻ Add title tooltips to truncated titles.
449. ◻ Add a copy-details button to the error boundary.
450. ◻ Add a "Report a problem" link to the docs.

## 19. Testing, diagnostics & observability (451–475)

451. ✅ Add a Rust test for portable settings sanitize and legacy JSON defaults.
452. ◻ Add unit tests for `%VAR%` expansion and relative portable-folder resolution.
453. ◻ Add unit tests for CSV field escaping (commas, quotes, newlines).
454. ◻ Add a test that comparison-report HTML escapes titles and URLs.
455. ◻ Add a Tauri integration test for the undo-last-restore flow.
456. ◻ Add a test for verifying a corrupt backup file.
457. ◻ Add schedule-due logic tests with a fake clock.
458. ◻ Add tests for rotating and pruning portable bundles.
459. ◻ Add frontend component tests for Settings backup search/sort.
460. ✅ Add manual test steps 12.11–12.24 for every feature in this pass.
461. ◻ Add a scripted smoke test running the workspace tests.
462. ◻ Add a CI workflow for Rust tests and typecheck/build.
463. ◻ Add a CI workflow for the extension build.
464. ◻ Add a Clippy configuration and run it in CI.
465. ◻ Add a formatting check to CI.
466. ◻ Add fixtures for encrypted SNSS v5 files.
467. ◻ Add fuzzing for SNSS and mozlz4 parsers.
468. ◻ Add a benchmark for diffing 1000-tab snapshots.
469. ◻ Add a benchmark for retention pruning.
470. ◻ Route frontend errors through a small logging helper.
471. ◻ Add tests for diagnostics integrity message formatting.
472. ◻ Add tests that legacy settings keep their defaults.
473. ◻ Add tests for LIKE escaping in snapshot search.
474. ◻ Add tests for browser filters with no matches.
475. ◻ Add tests for HTML escaping of quotes in titles.

## 20. Documentation, packaging & release (476–500)

476. ✅ Update the README feature table and keyboard shortcuts.
477. ✅ Update `docs/PLAN.md` with milestone M10.
478. ✅ Add manual test steps for every new feature.
479. ✅ Publish this 500-item enhancement register.
480. ◻ Add a CHANGELOG with one entry per release.
481. ◻ Add a screenshot gallery to the README.
482. ◻ Add an in-app About dialog with version and links.
483. ✅ Update `docs/PERMISSIONS.md` for `portable-passphrase.dpapi` and the other new local files.
484. ◻ Document the DPAPI threat model for portable bundles.
485. ◻ Add a backup/restore runbook.
486. ✅ Document the main data-folder files and their roles in `docs/PERMISSIONS.md`.
487. ◻ Add installer version metadata to the NSIS script.
488. ◻ Write a code-signing guide.
489. ◻ Add a release checklist.
490. ◻ Add GitHub issue templates.
491. ◻ Add a CONTRIBUTING guide.
492. ◻ Add a docs index linking README, PLAN and ENHANCEMENTS.
493. ◻ Add a restore/undo sequence diagram.
494. ◻ Add a portable bundle/schedule flow diagram.
495. ◻ Publish the keyboard shortcut reference in `docs/`.
496. ◻ Add an FAQ for common errors and fixes.
497. ◻ Write a localization plan.
498. ◻ Add an accessibility statement.
499. ✅ Update the local-storage/privacy notes to cover the new files and exports.
500. ◻ Add a release notes template.
