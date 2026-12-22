// Settings: capture cadence, retention tiers, exclusions, theme, backup.
// The vault stays the single source of truth; the extension reads these via poll.

import { useCallback, useEffect, useState } from 'react';
import { api, type BackupInfo, type Settings as SettingsData } from '../api';
import { fmtDateTime } from './Shared';

type EncryptionState = 'off' | 'busy' | 'on';

function fmtBytes(n: number): string {
  if (n < 1024) return `${n} B`;
  if (n < 1024 * 1024) return `${(n / 1024).toFixed(0)} KB`;
  return `${(n / (1024 * 1024)).toFixed(1)} MB`;
}

export default function Settings({
  notify,
  onChanged,
}: {
  notify: (msg: string) => void;
  onChanged?: (settings: SettingsData) => void;
}) {
  const [settings, setSettings] = useState<SettingsData | null>(null);
  const [exclusionsText, setExclusionsText] = useState('');
  const [preview, setPreview] = useState<[number, number, number, number] | null>(null);
  const [encryption, setEncryption] = useState<EncryptionState>('off');
  const [backups, setBackups] = useState<BackupInfo[]>([]);
  const [backupsLoading, setBackupsLoading] = useState(true);
  const [restoringBackup, setRestoringBackup] = useState<string | null>(null);

  const loadBackups = useCallback(async () => {
    setBackupsLoading(true);
    try {
      setBackups(await api.listBackups());
    } catch (e) {
      notify(`Could not list backups: ${String(e)}`);
      setBackups([]);
    } finally {
      setBackupsLoading(false);
    }
  }, [notify]);

  useEffect(() => {
    let cancelled = false;
    void api.settingsGet()
      .then((s) => {
        if (cancelled) return;
        setSettings(s);
        setExclusionsText(s.exclusions.join('\n'));
        setEncryption(s.encryptionEnabled ? 'on' : 'off');
      })
      .catch((e) => {
        if (!cancelled) notify(`Could not read settings: ${String(e)}`);
      });
    void api.retentionPreview()
      .then((p) => {
        if (!cancelled) setPreview(p);
      })
      .catch(() => {
        if (!cancelled) setPreview(null);
      });
    void loadBackups();
    return () => {
      cancelled = true;
    };
  }, [notify, loadBackups]);

  const refreshPreview = () => {
    void api.retentionPreview().then(setPreview).catch(() => setPreview(null));
  };

  const restoreBackup = (backup: BackupInfo) => {
    if (restoringBackup !== null) return;
    const ok = window.confirm(
      `Restore "${backup.name}"?\n\n` +
        `The current vault and key.dpapi are copied into backups/ first. ` +
        `The restored vault replaces the database and key together; any open browser host ` +
        `must be closed first or the restore will stop without changing anything.`,
    );
    if (!ok) return;
    setRestoringBackup(backup.path);
    void (async () => {
      try {
        const result = await api.restoreBackup(backup.path);
        notify(
          `Restored ${backup.name}${result.encrypted ? ' (encrypted)' : ''}. ` +
            `Previous vault safe at ${result.safetyBackup.split(/[\\/]/).pop()}.` +
            (result.encrypted ? ' Restart browsers so the host reloads the key.dpapi.' : ''),
        );
        const current = await api.settingsGet().catch(() => null);
        if (current) {
          setSettings(current);
          setEncryption(current.encryptionEnabled ? 'on' : 'off');
          onChanged?.(current);
        }
        await loadBackups();
        refreshPreview();
      } catch (e) {
        notify(`Restore failed: ${String(e)}`);
        await loadBackups();
      } finally {
        setRestoringBackup(null);
      }
    })();
  };

  const update = (patch: Partial<SettingsData>) => {
    if (!settings) return;
    const next = { ...settings, ...patch };
    setSettings(next);
    onChanged?.(next);
    void api.settingsSet(next)
      .then(() => {
        refreshPreview();
      })
      .catch(async (e) => {
        notify(`Could not save settings: ${String(e)}`);
        // Re-read the vault so the UI never shows a change that was not stored.
        try {
          const current = await api.settingsGet();
          setSettings(current);
          setExclusionsText(current.exclusions.join('\n'));
          setEncryption(current.encryptionEnabled ? 'on' : 'off');
          onChanged?.(current);
        } catch {
          // keep the optimistic value; the toast already explained the failure
        }
      });
  };

  const saveExclusions = () => {
    const list = exclusionsText
      .split('\n')
      .map((l) => l.trim())
      .filter((l) => l && !l.startsWith('#'));
    setExclusionsText(list.join('\n'));
    update({ exclusions: list });
    notify('Exclusion list saved.');
  };

  if (!settings) {
    return <div className="screen"><div className="muted">Loading…</div></div>;
  }

  return (
    <div className="screen" style={{ overflow: 'hidden' }}>
      <div className="screen-header">
        <h1>Settings</h1>
      </div>
      <div className="settings-grid">
        <section className="card">
          <h2>Recording</h2>
          <div className="form-row">
            <div>
              <div className="label">Pause recording</div>
              <div className="help">Stops all capture. Stored history is untouched. Toggle from the tray anytime.</div>
            </div>
            <button className={`btn ${settings.recordingPaused ? 'primary' : 'danger'}`} onClick={() => update({ recordingPaused: !settings.recordingPaused })}>
              {settings.recordingPaused ? 'Paused — resume' : 'Pause now'}
            </button>
          </div>
          <div className="form-row">
            <div>
              <div className="label">Capture interval</div>
              <div className="help">Full-state snapshot every N seconds (deduplicated — idle browser writes nothing).</div>
            </div>
            <select
              value={settings.captureIntervalSecs}
              onChange={(e) => update({ captureIntervalSecs: Number(e.target.value) })}
            >
              {[30, 60, 120, 300, 600].map((s) => (
                <option key={s} value={s}>{s < 60 ? `${s}s` : `${s / 60} min`}</option>
              ))}
            </select>
          </div>
          <div className="form-row">
            <div>
              <div className="label">Private / incognito windows</div>
              <div className="help">Capture them too. Off by default — private means private.</div>
            </div>
            <button className={`chip ${settings.captureIncognito ? 'active' : ''}`} onClick={() => update({ captureIncognito: !settings.captureIncognito })}>
              {settings.captureIncognito ? 'Captured' : 'Skipped'}
            </button>
          </div>
          <div className="form-row">
            <div>
              <div className="label">Domain exclusions</div>
              <div className="help">One per line. These never get recorded — banking, password managers, mail. Suffix match: <code>bank.com</code> covers <code>www.bank.com</code>.</div>
            </div>
            <div style={{ display: 'flex', flexDirection: 'column', gap: 8, minWidth: 320 }}>
              <textarea
                rows={5}
                value={exclusionsText}
                onChange={(e) => setExclusionsText(e.target.value)}
                spellCheck={false}
                placeholder={'bank.com\nchase.com\n1password.com'}
              />
              <button className="btn small" onClick={saveExclusions}>Save exclusions</button>
              <button
                className="btn small"
                title="Add the built-in banking / password-manager / SSO host list to your exclusions"
                onClick={() =>
                  void api.addSensitiveExclusions()
                    .then((merged) => {
                      setExclusionsText(merged.join('\n'));
                      const next = { ...settings, exclusions: merged };
                      setSettings(next);
                      onChanged?.(next);
                      notify(`Exclusions now cover ${merged.length} hosts.`);
                    })
                    .catch((e) => notify(`Could not add exclusions: ${String(e)}`))
                }
              >
                + Add banking &amp; password hosts
              </button>
            </div>
          </div>
        </section>

        <section className="card">
          <h2>Retention (snapshots only — closed-tab history is permanent)</h2>
          <div className="form-row">
            <div>
              <div className="label">Keep everything for …</div>
              <div className="help">The rolling recent window, every minute, untouched.</div>
            </div>
            <select value={settings.retentionKeepAllHours} onChange={(e) => update({ retentionKeepAllHours: Number(e.target.value) })}>
              {[6, 12, 24, 48, 72, 168].map((h) => <option key={h} value={h}>{h < 48 ? `${h}h` : `${h / 24} days`}</option>)}
            </select>
          </div>
          <div className="form-row">
            <div>
              <div className="label">…then hourly for …</div>
              <div className="help">One snapshot per hour past the recent window.</div>
            </div>
            <select value={settings.retentionHourlyDays} onChange={(e) => update({ retentionHourlyDays: Number(e.target.value) })}>
              {[7, 14, 30, 90, 180].map((d) => <option key={d} value={d}>{d} days</option>)}
            </select>
          </div>
          <div className="form-row">
            <div>
              <div className="label">…then daily for …</div>
              <div className="help">One snapshot per day, then deletion. {preview ? `Now keeping ${preview[0]} recent + ${preview[1]} hourly + ${preview[2]} daily, deleting ${preview[3].toLocaleString()}.` : ''}</div>
            </div>
            <select value={settings.retentionDailyDays} onChange={(e) => update({ retentionDailyDays: Number(e.target.value) })}>
              {[90, 180, 365, 730, 1825].map((d) => <option key={d} value={d}>{d === 1825 ? '5 years' : `${d} days`}</option>)}
            </select>
          </div>
          <div className="form-row">
            <div>
              <div className="label">Recovery points live forever</div>
              <div className="help">Mass-close snapshots (many tabs or a whole window at once) are never auto-deleted.</div>
            </div>
            <button className={`chip ${settings.keepRecoveryPointsForever ? 'active' : ''}`} onClick={() => update({ keepRecoveryPointsForever: !settings.keepRecoveryPointsForever })}>
              {settings.keepRecoveryPointsForever ? 'Kept forever' : 'Deletable'}
            </button>
          </div>
          <div className="form-row">
            <div>
              <div className="label">Prune old snapshots now</div>
              <div className="help">Applies the tiers above immediately. Retention also runs automatically once a day.</div>
            </div>
            <button
              className="btn"
              onClick={() =>
                void api.retentionRun()
                  .then((r) => {
                    notify(`Pruned: ${Object.entries(r).map(([k, v]) => `${v} ${k}`).join(', ') || 'nothing to prune'}.`);
                    refreshPreview();
                  })
                  .catch((e) => notify(`Prune failed: ${String(e)}`))
              }
            >
              Prune now
            </button>
          </div>
        </section>

        <section className="card">
          <h2>Notifications</h2>
          <div className="form-row">
            <div>
              <div className="label">Mass-close toast</div>
              <div className="help">Notification when a burst of tabs or a whole window closes at once.</div>
            </div>
            <button className={`chip ${settings.notifyOnMassClose ? 'active' : ''}`} onClick={() => update({ notifyOnMassClose: !settings.notifyOnMassClose })}>
              {settings.notifyOnMassClose ? 'On' : 'Off'}
            </button>
          </div>
          <div className="form-row">
            <div>
              <div className="label">Mass-close threshold</div>
              <div className="help">Tabs within {settings.massCloseWindowSecs}s that trigger a recovery point.</div>
            </div>
            <select value={settings.massCloseTabThreshold} onChange={(e) => update({ massCloseTabThreshold: Number(e.target.value) })}>
              {[3, 5, 8, 10, 15, 20].map((n) => <option key={n} value={n}>{n} tabs</option>)}
            </select>
          </div>
          <div className="form-row">
            <div>
              <div className="label">Mass-close time window</div>
              <div className="help">How closely the closes must cluster in time.</div>
            </div>
            <select value={settings.massCloseWindowSecs} onChange={(e) => update({ massCloseWindowSecs: Number(e.target.value) })}>
              {[3, 5, 10, 15, 30, 60].map((s) => <option key={s} value={s}>{s} seconds</option>)}
            </select>
          </div>
        </section>

        <section className="card">
          <h2>Appearance &amp; startup</h2>
          <div className="form-row">
            <div>
              <div className="label">Theme</div>
            </div>
            <select value={settings.theme} onChange={(e) => update({ theme: e.target.value as SettingsData['theme'] })}>
              <option value="system">System</option>
              <option value="dark">Dark</option>
              <option value="light">Light</option>
            </select>
          </div>
          <div className="form-row">
            <div>
              <div className="label">Start with Windows</div>
              <div className="help">Launches minimized to the tray at login.</div>
            </div>
            <button className={`chip ${settings.startWithWindows ? 'active' : ''}`} onClick={() => update({ startWithWindows: !settings.startWithWindows })}>
              {settings.startWithWindows ? 'Enabled' : 'Disabled'}
            </button>
          </div>
          <div className="form-row">
            <div>
              <div className="label">Minimize to tray</div>
              <div className="help">Closing the window keeps TabVault recording in the tray. Use Quit in the tray menu to exit.</div>
            </div>
            <button className={`chip ${settings.minimiseToTray ? 'active' : ''}`} onClick={() => update({ minimiseToTray: !settings.minimiseToTray })}>
              {settings.minimiseToTray ? 'Enabled' : 'Disabled'}
            </button>
          </div>
          <div className="form-row">
            <div>
              <div className="label">Daily backup</div>
              <div className="help">Keeps a consistent copy of the vault in backups/; the newest {settings.backupKeep} copies are kept.</div>
            </div>
            <div style={{ display: 'flex', gap: 8, alignItems: 'center' }}>
              <button className={`chip ${settings.dailyBackup ? 'active' : ''}`} onClick={() => update({ dailyBackup: !settings.dailyBackup })}>
                {settings.dailyBackup ? 'On' : 'Off'}
              </button>
              <button
                className="btn small"
                onClick={() =>
                  void api.backupNow()
                    .then((p) => {
                      notify(`Backup written to ${p}`);
                      void loadBackups();
                    })
                    .catch((e) => notify(`Backup failed: ${String(e)}`))
                }
              >
                Back up now
              </button>
            </div>
          </div>
          <div className="form-row">
            <div>
              <div className="help">Daily backups are taken automatically at most once per 24h; “Back up now” resets that timer.</div>
            </div>
          </div>
          <div className="form-row">
            <div>
              <div className="label">Backups to keep</div>
              <div className="help">Older automatic and manual copies are pruned after each new backup.</div>
            </div>
            <select value={settings.backupKeep} onChange={(e) => update({ backupKeep: Number(e.target.value) })}>
              {[7, 14, 30, 60, 90].map((n) => <option key={n} value={n}>{n} copies</option>)}
            </select>
          </div>
          <div className="form-row">
            <div>
              <div className="label">Encrypt database (DPAPI + SQLCipher)</div>
              <div className="help">Encrypts the vault file with a key only your Windows user can unwrap. The native host reads it after your next browser restart.</div>
            </div>
            <button
              className={`chip ${encryption === 'on' ? 'active' : ''}`}
              disabled={encryption === 'busy'}
              onClick={() => {
                const target = encryption !== 'on';
                const previous = encryption;
                setEncryption('busy');
                void api.setEncryption(target)
                  .then((enabled) => {
                    setEncryption(enabled ? 'on' : 'off');
                    const next = { ...settings, encryptionEnabled: enabled };
                    setSettings(next);
                    onChanged?.(next);
                    notify(enabled ? 'Vault encrypted. The browser needs a restart for the host to use the key.' : 'Vault decrypted.');
                    // key.dpapi changes; encrypted backups may become readable/unreadable.
                    void loadBackups();
                  })
                  .catch((e) => {
                    setEncryption(previous);
                    notify(`Encryption change failed: ${String(e)}`);
                  });
              }}
            >
              {encryption === 'busy' ? 'Working…' : encryption === 'on' ? 'Encrypted — decrypt' : 'Encrypt vault'}
            </button>
          </div>
          <div className="form-row">
            <div>
              <div className="label">Export history</div>
              <div className="help">JSON (machine-readable) or HTML bookmarks-style (importable anywhere).</div>
            </div>
            <div style={{ display: 'flex', gap: 8 }}>
              <button className="btn" onClick={() => void api.exportJson().then((p) => notify(`Exported to ${p}`)).catch((e) => notify(`Export failed: ${String(e)}`))}>JSON</button>
              <button className="btn" onClick={() => void api.exportHtml().then((p) => notify(`Exported to ${p}`)).catch((e) => notify(`Export failed: ${String(e)}`))}>HTML</button>
              <button className="btn small" onClick={() => void api.exportOpenFolder()}>Open folder</button>
            </div>
          </div>
          <div className="form-row">
            <div>
              <div className="label">Import seed file</div>
              <div className="help">Place a <code>tabvault-export</code> JSON at <code>%APPDATA%\TabVault\exports\tabvault-import.json</code> and import it here. Re-importing the same seed is idempotent.</div>
            </div>
            <button className="btn" onClick={() => void api.importSeed().then((r) => notify(`Imported ${r.itemsImported} of ${r.itemsFound} entries.`)).catch((e) => notify(String(e)))}>
              Import seed
            </button>
          </div>
          <div className="form-row">
            <div>
              <div className="label">Database folder</div>
              <div className="help">Everything stays on this machine — %APPDATA%\TabVault. No network, no cloud, no telemetry.</div>
            </div>
            <button className="btn" onClick={() => void api.openDataFolder()}>Open folder</button>
          </div>
        </section>

        <section className="card">
          <div style={{ display: 'flex', alignItems: 'center', gap: 10, marginBottom: 8 }}>
            <h2 style={{ margin: 0 }}>Local backups</h2>
            <button
              className="btn small"
              style={{ marginLeft: 'auto' }}
              disabled={backupsLoading || restoringBackup !== null}
              onClick={() => void loadBackups()}
            >
              {backupsLoading ? 'Scanning…' : 'Refresh'}
            </button>
          </div>
          <div className="help" style={{ marginBottom: 10 }}>
            Files in <code>%APPDATA%\TabVault\backups</code>. Restoring keeps a fresh{' '}
            <code>tabvault-pre-restore-*</code> copy of the current vault and key.dpapi first,
            then swaps the database and key together. Browser hosts must be closed or the swap
            stops without changing anything.
          </div>
          {backups.length === 0 && !backupsLoading ? (
            <div className="empty" style={{ padding: 24 }}>
              <h3>No local backups yet</h3>
              <p>Use “Back up now” above or leave daily backups on; copies appear here with size and readability.</p>
            </div>
          ) : (
            <div>
              {backups.map((backup) => (
                <div key={backup.path} className="row" style={{ padding: '8px 4px', minHeight: 0 }}>
                  <div className="row-text" style={{ flex: 1, minWidth: 0 }}>
                    <div className="row-title" style={{ fontFamily: 'Consolas, monospace', fontSize: 12 }} title={backup.path}>
                      {backup.name}
                    </div>
                    <div className="row-meta">
                      <span>{fmtDateTime(backup.modifiedMs)}</span>
                      <span>{fmtBytes(backup.sizeBytes)}</span>
                      {backup.readable ? (
                        backup.encrypted
                          ? <span className="badge source">readable · encrypted</span>
                          : <span className="badge source">readable · plaintext</span>
                      ) : (
                        <span className="badge low" title="Corrupt, or encrypted with a key that is no longer available">unreadable</span>
                      )}
                    </div>
                  </div>
                  <button
                    className="btn small"
                    disabled={!backup.readable || restoringBackup !== null}
                    title={backup.readable ? 'Save the current vault, then restore this backup' : 'This backup could not be opened'}
                    onClick={() => restoreBackup(backup)}
                  >
                    {restoringBackup === backup.path ? 'Restoring…' : 'Restore'}
                  </button>
                </div>
              ))}
            </div>
          )}
        </section>
      </div>
    </div>
  );
}
