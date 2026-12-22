// Per-tab runtime bookkeeping kept in storage.session.
//
// The browser gives us no creation time, no visit count and no active time,
// so we track all three ourselves. storage.session survives service-worker
// restarts within the same browser run but is wiped when the browser exits —
// which is the correct lifetime for this data (a restarted browser opens
// tabs we never saw opened).
//
// Every read-modify-write goes through `serial()`: tab events fire several
// listeners at once, and without a queue two concurrent updates would read
// the same map and one would overwrite the other (losing a close count or
// active time).

import browser from 'webextension-polyfill';

export interface TabRuntimeState {
  visitCount: number;
  activeMs: number;
  openedMs: number;
  lastActiveMs: number | null;
  favicon: string | null;
}

const STATE_KEY = 'tabvault:tabstate';
const CLOSES_KEY = 'tabvault:recentCloses';
const SETTINGS_KEY = 'tabvault:settings';

export interface LiveSettings {
  paused: boolean;
  captureIntervalSecs: number;
  captureIncognito: boolean;
  notifyOnMassClose: boolean;
  massCloseTabThreshold: number;
  massCloseWindowSecs: number;
}

export const DEFAULT_SETTINGS: LiveSettings = {
  paused: false,
  captureIntervalSecs: 60,
  captureIncognito: false,
  notifyOnMassClose: true,
  massCloseTabThreshold: 5,
  massCloseWindowSecs: 5,
};

// Promise chain used as a mutex for all storage.session read-modify-writes.
let serialQueue: Promise<unknown> = Promise.resolve();

function serial<T>(op: () => Promise<T>): Promise<T> {
  const next = serialQueue.then(op, op);
  serialQueue = next.then(
    () => undefined,
    () => undefined,
  );
  return next;
}

function emptyState(now: number = Date.now()): TabRuntimeState {
  return {
    visitCount: 0,
    activeMs: 0,
    openedMs: now,
    lastActiveMs: null,
    favicon: null,
  };
}

async function readMap(): Promise<Record<string, TabRuntimeState>> {
  const data = await browser.storage.session.get(STATE_KEY);
  return (data[STATE_KEY] as Record<string, TabRuntimeState> | undefined) ?? {};
}

async function writeMap(map: Record<string, TabRuntimeState>): Promise<void> {
  await browser.storage.session.set({ [STATE_KEY]: map });
}

/** Record that a tab finished loading a new page: count it as a visit. */
export function markVisit(tabId: number): Promise<void> {
  return serial(async () => {
    const map = await readMap();
    const key = String(tabId);
    const now = Date.now();
    const entry = map[key] ?? emptyState(now);
    entry.visitCount += 1;
    entry.lastActiveMs = now;
    map[key] = entry;
    await writeMap(map);
  });
}

/** Persist active-time accumulated by the background clock. */
export function addActiveMs(tabId: number, ms: number): Promise<void> {
  if (ms <= 0) return Promise.resolve();
  return serial(async () => {
    const map = await readMap();
    const key = String(tabId);
    const now = Date.now();
    const entry = map[key] ?? emptyState(now);
    entry.activeMs += ms;
    entry.lastActiveMs = now;
    map[key] = entry;
    await writeMap(map);
  });
}

export function setFavicon(tabId: number, url: string): Promise<void> {
  return serial(async () => {
    const map = await readMap();
    const key = String(tabId);
    const entry = map[key] ?? emptyState();
    entry.favicon = url;
    map[key] = entry;
    await writeMap(map);
  });
}

export function getTabState(tabId: number): Promise<TabRuntimeState> {
  return serial(async () => {
    const map = await readMap();
    return map[String(tabId)] ?? emptyState();
  });
}

export function forgetTab(tabId: number): Promise<void> {
  return serial(async () => {
    const map = await readMap();
    delete map[String(tabId)];
    await writeMap(map);
  });
}

/** Snapshot the per-tab counters so a capture can embed them. */
export function getAllTabState(): Promise<Record<number, TabRuntimeState>> {
  return serial(async () => {
    const map = await readMap();
    const out: Record<number, TabRuntimeState> = {};
    for (const [k, v] of Object.entries(map)) {
      out[Number(k)] = v;
    }
    return out;
  });
}

// ---------------------------------------------------------------------------
// Recent closes (for client-side mass-close detection)
// ---------------------------------------------------------------------------

export function recordClose(at: number = Date.now()): Promise<void> {
  return serial(async () => {
    const data = await browser.storage.session.get(CLOSES_KEY);
    const list = (data[CLOSES_KEY] as number[] | undefined) ?? [];
    list.push(at);
    // Never grow unboundedly; we only need the last few seconds.
    while (list.length > 200) list.shift();
    await browser.storage.session.set({ [CLOSES_KEY]: list });
  });
}

export function recentCloseCount(windowMs: number): Promise<number> {
  return serial(async () => {
    const data = await browser.storage.session.get(CLOSES_KEY);
    const list = (data[CLOSES_KEY] as number[] | undefined) ?? [];
    const cutoff = Date.now() - windowMs;
    return list.filter((t) => t >= cutoff).length;
  });
}

/** Clears the recent-close window after one mass close has been handled, so
 * the next closes do not keep re-triggering recovery points. */
export function clearRecentCloses(): Promise<void> {
  return serial(async () => {
    await browser.storage.session.set({ [CLOSES_KEY]: [] });
  });
}

// ---------------------------------------------------------------------------
// Settings cached locally (authoritative copy lives in the vault database and
// is pushed down by the desktop app via the host's poll reply)
// ---------------------------------------------------------------------------

async function readLiveSettings(): Promise<LiveSettings> {
  const data = await browser.storage.local.get(SETTINGS_KEY);
  return { ...DEFAULT_SETTINGS, ...(data[SETTINGS_KEY] as Partial<LiveSettings> | undefined) };
}

export function getLiveSettings(): Promise<LiveSettings> {
  return serial(readLiveSettings);
}

export function setLiveSettings(patch: Partial<LiveSettings>): Promise<LiveSettings> {
  return serial(async () => {
    const current = await readLiveSettings();
    const merged = { ...current, ...patch };
    // Every poll reply carries the settings; skip the storage write when
    // nothing changed so open popup/options pages are not refreshed needlessly.
    if (JSON.stringify(current) === JSON.stringify(merged)) return current;
    await browser.storage.local.set({ [SETTINGS_KEY]: merged });
    return merged;
  });
}
