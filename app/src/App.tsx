// TabVault desktop shell: sidebar + screens, global hotkeys, pause state.
//
// The vault is the single source of truth. Settings changed from the tray or
// another window are picked up whenever this window regains focus; changes
// made in the Settings screen are pushed back into the shell immediately.

import { useCallback, useEffect, useRef, useState } from 'react';
import { listen } from '@tauri-apps/api/event';
import Sidebar, { type Screen } from './components/Sidebar';
import RecentlyClosed from './components/RecentlyClosed';
import Timeline from './components/Timeline';
import PinnedVault from './components/PinnedVault';
import MostUsed from './components/MostUsed';
import Settings from './components/Settings';
import Recover from './components/Recover';
import GlobalSearch from './components/GlobalSearch';
import Overview from './components/Overview';
import CommandPalette from './components/CommandPalette';
import ShortcutsHelp from './components/ShortcutsHelp';
import { api, type Settings as SettingsData } from './api';
import { notifyRestoreResult } from './components/restoreFeedback';

const SCREENS: Screen[] = ['recently', 'timeline', 'pinned', 'mostused', 'recover', 'settings'];
const ALL_SCREENS: Screen[] = ['overview', ...SCREENS];
const SCREEN_PREF_KEY = 'tabvault.screen';

function isScreen(value: unknown): value is Screen {
  return typeof value === 'string' && (ALL_SCREENS as string[]).includes(value);
}

function initialScreen(): Screen {
  try {
    const saved = window.localStorage.getItem(SCREEN_PREF_KEY);
    return isScreen(saved) ? saved : 'recently';
  } catch {
    return 'recently';
  }
}

export default function App() {
  const [screen, setScreen] = useState<Screen>(initialScreen);
  const [searchOpen, setSearchOpen] = useState(false);
  const [paletteOpen, setPaletteOpen] = useState(false);
  const [shortcutsOpen, setShortcutsOpen] = useState(false);
  const [paused, setPaused] = useState(false);
  const [theme, setTheme] = useState<SettingsData['theme']>('system');
  const [stats, setStats] = useState<{ closedTabs: number; snapshots: number } | null>(null);
  const [toast, setToast] = useState<string | null>(null);
  const toastTimer = useRef<number | undefined>(undefined);

  const notify = useCallback((message: string) => {
    setToast(message);
    window.clearTimeout(toastTimer.current);
    toastTimer.current = window.setTimeout(() => setToast(null), 6000);
  }, []);

  const applySettings = useCallback((s: SettingsData) => {
    setPaused(s.recordingPaused);
    setTheme(s.theme);
  }, []);

  // Theme: resolved value is written to <html data-theme>; "system" follows
  // the OS live and removes its listener on cleanup (no leaked listeners).
  useEffect(() => {
    const media = window.matchMedia('(prefers-color-scheme: light)');
    const apply = () => {
      document.documentElement.dataset.theme =
        theme === 'system' ? (media.matches ? 'light' : 'dark') : theme;
    };
    apply();
    if (theme === 'system') {
      media.addEventListener('change', apply);
      return () => media.removeEventListener('change', apply);
    }
    return undefined;
  }, [theme]);

  // Load settings + dashboard once, then refresh on focus. This is how a
  // tray pause/resume or a Settings change in another window reaches the UI.
  useEffect(() => {
    let cancelled = false;
    const refresh = () => {
      void api.settingsGet()
        .then((s) => {
          if (!cancelled) applySettings(s);
        })
        .catch(() => undefined);
      void api.dashboard()
        .then((d) => {
          if (!cancelled) setStats({ closedTabs: d.closedTabs, snapshots: d.snapshots });
        })
        .catch(() => undefined);
    };
    refresh();
    window.addEventListener('focus', refresh);
    return () => {
      cancelled = true;
      window.removeEventListener('focus', refresh);
    };
  }, [applySettings]);

  // Tray "Recently Closed" emits `navigate`; switch to the requested screen.
  useEffect(() => {
    let unlisten: (() => void) | undefined;
    let cancelled = false;
    void listen<string>('navigate', (event) => {
      if (isScreen(event.payload)) setScreen(event.payload);
    })
      .then((fn) => {
        if (cancelled) fn();
        else unlisten = fn;
      })
      .catch(() => undefined);
    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, []);

  // Tray pause/resume emits `settings-changed`; reload the vault's settings
  // so the sidebar indicator flips even if the window was already focused.
  useEffect(() => {
    let unlisten: (() => void) | undefined;
    let cancelled = false;
    void listen<boolean>('settings-changed', () => {
      void api.settingsGet()
        .then((s) => {
          if (!cancelled) applySettings(s);
        })
        .catch(() => undefined);
    })
      .then((fn) => {
        if (cancelled) fn();
        else unlisten = fn;
      })
      .catch(() => undefined);
    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, [applySettings]);

  useEffect(() => () => window.clearTimeout(toastTimer.current), []);

  // Remember the last screen so relaunching lands where the user left off.
  useEffect(() => {
    try {
      window.localStorage.setItem(SCREEN_PREF_KEY, screen);
    } catch {
      // localStorage can be unavailable; the default screen still works.
    }
  }, [screen]);

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      const tag = (e.target as HTMLElement)?.tagName;
      const inField = tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT' || (e.target as HTMLElement)?.isContentEditable;
      if (e.key === 'Escape' && shortcutsOpen) {
        setShortcutsOpen(false);
        return;
      }
      if ((e.ctrlKey || e.metaKey) && e.shiftKey && e.key.toLowerCase() === 'p') {
        e.preventDefault();
        setPaletteOpen((v) => !v);
        return;
      }
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'k') {
        e.preventDefault();
        setSearchOpen((v) => !v);
        return;
      }
      if (e.ctrlKey && e.altKey && e.key.toLowerCase() === 'r') {
        e.preventDefault();
        void notifyRestoreResult(
          notify,
          api.restoreLastClosedWindow().then((id) => {
            if (id === null) throw new Error('no closed window on record yet');
            return id;
          }),
        );
        return;
      }
      if (inField) return;
      if (e.key === '?') {
        e.preventDefault();
        setShortcutsOpen((v) => !v);
        return;
      }
      // Alt+1..6 jumps straight to a screen.
      if (e.altKey && ['1', '2', '3', '4', '5', '6'].includes(e.key)) {
        e.preventDefault();
        setScreen(SCREENS[Number(e.key) - 1]);
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [notify, shortcutsOpen]);

  return (
    <div className="app-shell">
      <Sidebar
        current={screen}
        onSelect={setScreen}
        onSearch={() => setSearchOpen(true)}
        onCommands={() => setPaletteOpen(true)}
        onShortcuts={() => setShortcutsOpen(true)}
        paused={paused}
        stats={stats}
      />
      <main className="main">
        {screen === 'overview' && <Overview notify={notify} onNavigate={setScreen} />}
        {screen === 'recently' && <RecentlyClosed notify={notify} />}
        {screen === 'timeline' && <Timeline notify={notify} onNavigate={setScreen} />}
        {screen === 'pinned' && <PinnedVault notify={notify} />}
        {screen === 'mostused' && <MostUsed notify={notify} />}
        {screen === 'recover' && <Recover notify={notify} />}
        {screen === 'settings' && <Settings notify={notify} onChanged={applySettings} />}
      </main>

      <GlobalSearch open={searchOpen} onClose={() => setSearchOpen(false)} notify={notify} />

      <CommandPalette
        open={paletteOpen}
        onClose={() => setPaletteOpen(false)}
        onNavigate={setScreen}
        onPausedChange={setPaused}
        notify={notify}
      />

      <ShortcutsHelp open={shortcutsOpen} onClose={() => setShortcutsOpen(false)} />

      {toast && (
        <div className="toast" role="status" aria-live="polite">
          {toast}
        </div>
      )}
    </div>
  );
}
