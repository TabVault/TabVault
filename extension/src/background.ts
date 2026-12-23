// TabVault service worker: orchestrates capture, host messaging, mass-close
// detection and active-time accounting.
//
// Message flow:
//   browser event → debounced capture → full BrowserSnapshot → host
//   host poll reply → restore jobs → we execute them → restoreDone
//
// The host, not this worker, decides what to store — we ship state, it diffs,
// dedupes, retains and notifies.

import browser from 'webextension-polyfill';
import { captureSnapshot, shouldSkipUrl } from './capture';
import { host } from './host';
import { addActiveMs, clearRecentCloses, getLiveSettings, markVisit, recordClose, recentCloseCount, setFavicon, forgetTab, setLiveSettings } from './state';
import { runRestoreJob } from './restore';
import { debounce, log, nowMs, warn } from './util';
import type { SnapshotReason } from './types';

const CAPTURE_ALARM = 'tabvault.capture';
const POLL_ALARM = 'tabvault.poll';
const FLUSH_ALARM = 'tabvault.flush';

// Browsers rebuild windows during startup/restore: the identical tab set is
// closed and re-created within a second of each other. Mass-close detection
// inside this grace window would page the user about nothing.
const STARTUP_GRACE_MS = 20_000;
const workerStartedAt = Date.now();

// ---------------------------------------------------------------------------
// Capture scheduling
// ---------------------------------------------------------------------------

let pendingCloses = 0;

async function capture(reason: SnapshotReason): Promise<void> {
  const settings = await getLiveSettings();
  if (settings.paused) {
    log('recording paused; skipping capture');
    return;
  }
  try {
    const snapshot = await captureSnapshot();
    const sent = await host.send({ type: 'state', snapshot, reason });
    if (!sent) {
      log('host down; snapshot queued');
    }
    if (reason === 'tab_closed' || reason === 'mass_close') {
      pendingCloses = 0;
    }
  } catch (error) {
    warn('capture failed', error);
  }
}

const scheduleCapture = debounce(() => {
  const reason: SnapshotReason = pendingCloses > 0 ? 'tab_closed' : 'interval';
  void capture(reason);
}, 1500);

// ---------------------------------------------------------------------------
// Active time accounting
// ---------------------------------------------------------------------------

let activeTabId: number | null = null;
let activeSince: number | null = null;

async function rollActiveClock(): Promise<void> {
  if (activeTabId !== null && activeSince !== null) {
    const now = nowMs();
    const delta = now - activeSince;
    if (delta > 0) {
      await addActiveMs(activeTabId, delta);
    }
    activeSince = now;
  }
}

async function setActiveTab(tabId: number | null): Promise<void> {
  await rollActiveClock();
  activeTabId = tabId;
  activeSince = tabId !== null ? nowMs() : null;
}

/** Start the active-time clock for the tab that is already focused at boot;
 * without this, no active time is recorded until the user switches tabs. */
async function initActiveTab(): Promise<void> {
  try {
    const [tab] = (await browser.tabs.query({ active: true, lastFocusedWindow: true })) as {
      id?: number;
    }[];
    await setActiveTab(tab?.id ?? null);
  } catch {
    await setActiveTab(null);
  }
}

// ---------------------------------------------------------------------------
// Event wiring
// ---------------------------------------------------------------------------

browser.tabs.onCreated.addListener(() => {
  scheduleCapture();
});

browser.tabs.onUpdated.addListener(
  (tabId, changeInfo) => {
    const url = changeInfo.url;
    if (url) {
      if (!shouldSkipUrl(url)) {
        void markVisit(tabId);
      }
    }
    if (changeInfo.title || changeInfo.favIconUrl) {
      if (changeInfo.favIconUrl) {
        void setFavicon(tabId, changeInfo.favIconUrl);
      }
      scheduleCapture();
    }
  },
);

browser.tabs.onRemoved.addListener((tabId) => {
  pendingCloses += 1;
  void (async () => {
    await recordClose();
    // Roll the active clock into the tab before forgetting it, and only clear
    // the active-tab pointer when the *active* tab was the one removed. Then
    // immediately adopt whichever tab the browser made active next so active
    // time does not stop until another event happens to fire.
    if (activeTabId === tabId) {
      await setActiveTab(null);
      await forgetTab(tabId);
      await initActiveTab();
    } else {
      await forgetTab(tabId);
    }
    if (!(await massCloseCheck())) {
      scheduleCapture();
    }
  })();
});

browser.tabs.onMoved.addListener(() => {
  scheduleCapture();
});

browser.tabs.onAttached.addListener(() => {
  scheduleCapture();
});

browser.tabs.onDetached.addListener(() => {
  scheduleCapture();
});

browser.tabs.onActivated.addListener((activeInfo) => {
  void setActiveTab(activeInfo.tabId);
});

browser.windows.onFocusChanged.addListener((windowId) => {
  if (windowId === browser.windows.WINDOW_ID_NONE) {
    void setActiveTab(null);
    return;
  }
  // Focus moved to another window: the previously focused tab is no longer active.
  void (async () => {
    try {
      await setActiveTab(null);
      const [tab] = (await browser.tabs.query({ active: true, windowId })) as { id?: number }[];
      await setActiveTab(tab?.id ?? null);
    } catch {
      await setActiveTab(null);
    }
  })();
  scheduleCapture();
});

browser.windows.onCreated.addListener(() => {
  scheduleCapture();
});

browser.windows.onRemoved.addListener((_windowId) => {
  // A window closing usually implies many tab closes. The tabs are already
  // gone at this point, so capture synchronously instead of debouncing: when
  // the browser is exiting (Alt+F4 / window X / File > Exit) the service
  // worker may be torn down before a 1.5 s debounce fires, and the close
  // would otherwise never reach the vault.
  //
  // We do NOT call recordClose here: tabs.onRemoved already recorded each
  // tab, and adding one more event for the window would double-count the
  // threshold (and fire mass-close too early).
  void (async () => {
    const settings = await getLiveSettings();
    const count = await recentCloseCount(settings.massCloseWindowSecs * 1000);
    if (count >= settings.massCloseTabThreshold) {
      pendingCloses = Math.max(pendingCloses, count);
      await capture('mass_close');
      await clearRecentCloses();
    } else {
      await capture('tab_closed');
    }
  })();
});

const tabGroupsApi = (browser as unknown as {
  tabGroups?: {
    onCreated?: { addListener: (cb: (g: unknown) => void) => void };
    onRemoved?: { addListener: (cb: (g: unknown) => void) => void };
    onUpdated?: { addListener: (cb: (g: unknown) => void) => void };
    onMoved?: { addListener: (cb: (g: unknown) => void) => void };
  };
}).tabGroups;
if (tabGroupsApi) {
  for (const event of [tabGroupsApi.onCreated, tabGroupsApi.onRemoved, tabGroupsApi.onUpdated, tabGroupsApi.onMoved]) {
    event?.addListener(() => scheduleCapture());
  }
}

// ---------------------------------------------------------------------------
// Mass-close detection (in addition to the host's)
// ---------------------------------------------------------------------------
//
// The host owns the notification: it checks the vault's authoritative
// `notifyOnMassClose` setting and sends a `notify` message, which this worker
// shows with `browser.notifications.create`. Showing a second notification
// here would produce duplicate toasts for every mass close.

async function massCloseCheck(): Promise<boolean> {
  // Startup grace: while the browser is rebuilding windows, don't flag
  // anything. Capture itself is unaffected.
  if (Date.now() - workerStartedAt < STARTUP_GRACE_MS) return false;
  const settings = await getLiveSettings();
  const threshold = settings.massCloseTabThreshold;
  const windowMs = settings.massCloseWindowSecs * 1000;
  const count = await recentCloseCount(windowMs);
  if (count >= threshold) {
    // Tell the host this is a mass close; it flags a recovery point and
    // notifies the user (if the setting is enabled in the vault).
    pendingCloses = Math.max(pendingCloses, count);
    // Reset the window before the capture so each following close does not
    // re-trigger another recovery point for the same accident.
    await clearRecentCloses();
    await capture('mass_close');
    return true;
  }
  return false;
}

// ---------------------------------------------------------------------------
// Host messages: restore jobs and notifications
// ---------------------------------------------------------------------------

host.onMessage(async (message) => {
  switch (message.type) {
    case 'restore': {
      if (message.settings) {
        // The vault is the single source of truth for live settings; apply the
        // pushed copy so capture decisions match the desktop app instantly.
        const previous = await getLiveSettings();
        await setLiveSettings({
          paused: message.settings.paused,
          captureIntervalSecs: message.settings.captureIntervalSecs,
          captureIncognito: message.settings.captureIncognito,
          notifyOnMassClose: message.settings.notifyOnMassClose,
          massCloseTabThreshold: message.settings.massCloseTabThreshold,
          massCloseWindowSecs: message.settings.massCloseWindowSecs,
        });
        // Recreate the alarm only when the interval actually changed: creating
        // it on every poll would reset the countdown every 30 seconds and the
        // capture alarm would never fire.
        if (previous.captureIntervalSecs !== message.settings.captureIntervalSecs) {
          await configureAlarms();
        }
      }
      for (const job of message.jobs) {
        if (job.action === 'capture_now') {
          // On-demand snapshot requested from the desktop app.
          await capture('manual');
          await host.send({ type: 'restoreDone', jobId: job.id, error: null });
          continue;
        }
        const error = await runRestoreJob(job);
        await host.send({ type: 'restoreDone', jobId: job.id, error: error ?? null });
      }
      break;
    }
    case 'notify': {
      try {
        await browser.notifications.create(message.tag, {
          type: 'basic',
          iconUrl: browser.runtime.getURL('icons/icon-128.png'),
          title: message.title,
          message: message.body,
          priority: 2,
        });
      } catch (error) {
        warn('notification failed', error);
      }
      break;
    }
    case 'hostError':
      warn('host reported error', message.code, message.message);
      break;
    default:
      break;
  }
});

// Notification click: tell the host to launch the desktop app.
browser.notifications.onClicked.addListener(() => {
  void host.send({ type: 'openApp' });
});

// ---------------------------------------------------------------------------
// Alarms
// ---------------------------------------------------------------------------

browser.alarms.onAlarm.addListener((alarm) => {
  switch (alarm.name) {
    case CAPTURE_ALARM:
      void capture('interval');
      break;
    case POLL_ALARM:
      void pollRestore();
      break;
    case FLUSH_ALARM:
      void host.flushQueue();
      break;
    default:
      break;
  }
});

async function pollRestore(): Promise<void> {
  try {
    await host.send({ type: 'pollRestore', limit: 10 });
  } catch (error) {
    warn('restore poll failed', error);
  }
}

async function configureAlarms(): Promise<void> {
  const settings = await getLiveSettings();
  const intervalMinutes = Math.max(0.5, Math.min(60, settings.captureIntervalSecs / 60));
  await browser.alarms.create(CAPTURE_ALARM, { periodInMinutes: intervalMinutes });
  await browser.alarms.create(POLL_ALARM, { periodInMinutes: 0.5 });
  await browser.alarms.create(FLUSH_ALARM, { periodInMinutes: 1 });
}

// ---------------------------------------------------------------------------
// Lifecycle
// ---------------------------------------------------------------------------

browser.runtime.onInstalled.addListener(() => {
  void (async () => {
    await configureAlarms();
    await host.hello();
    await initActiveTab();
    await capture('startup');
  })();
});

browser.runtime.onStartup.addListener(() => {
  void (async () => {
    await configureAlarms();
    await host.hello();
    await initActiveTab();
    // On browser startup, the extension sees only the tabs the browser re-opened;
    // the vault's history is the source of truth for everything else.
    await capture('startup');
  })();
});

// When Chrome kills the service worker, a bare boot must restore state.
void (async () => {
  await configureAlarms();
  await host.ensureConnected();
  await initActiveTab();
})();
