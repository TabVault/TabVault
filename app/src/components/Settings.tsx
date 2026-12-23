// Settings: capture cadence, retention tiers, exclusions, theme, backup.
// The vault stays the single source of truth; the extension reads these via poll.

import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  api,
  type AuditEntry,
  type BackupInfo,
  type BackupPreview,
  type LastRestoreInfo,
  type PortableBundleInfo,
  type PortableScheduleStatus,
  type Settings as SettingsData,
  type SettingsExportInfo,
  type SettingsImportPreview,
  type VaultDiagnostics,
} from '../api';
import { copyToClipboard, fmtAge, fmtDateTime } from './Shared';

type EncryptionState = 'off' | 'busy' | 'on';
type BackupFilter = 'all' | 'readable' | 'encrypted' | 'unreadable';
type BackupSort = 'newest' | 'oldest' | 'name' | 'size';
type CsvExport = 'tabs' | 'snapshots';

function fmtBytes(n: number): string {
  if (n < 1024) return `${n} B`;
  if (n < 1024 * 1024) return `${(n / 1024).toFixed(0)} KB`;
  return `${(n / (1024 * 1024)).toFixed(1)} MB`;
}

function auditActionLabel(action: string): string {
  switch (action) {
    case 'restore_backup': return 'Restore backup';
    case 'undo_restore': return 'Undo last restore';
    case 'portable_import': return 'Import portable bundle';
    case 'portable_import_plaintext': return 'Import portable bundle as plaintext';
    default: return action;
  }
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
  const [portableBundles, setPortableBundles] = useState<PortableBundleInfo[]>([]);
  const [portableLoading, setPortableLoading] = useState(true);
  const [portableWorking, setPortableWorking] = useState<string | null>(null);
  const [portablePassphrase, setPortablePassphrase] = useState('');
  const [portableFolder, setPortableFolder] = useState('');
  const [lastRestore, setLastRestore] = useState<LastRestoreInfo | null>(null);
  const [undoingRestore, setUndoingRestore] = useState(false);
  const [backupQuery, setBackupQuery] = useState('');
  const [backupFilter, setBackupFilter] = useState<BackupFilter>('all');
  const [backupSort, setBackupSort] = useState<BackupSort>('newest');
  const [verifying, setVerifying] = useState<string | null>(null);
  const [previewingBackup, setPreviewingBackup] = useState<string | null>(null);
  const [backupPreview, setBackupPreview] = useState<BackupPreview | null>(null);
  const [deletingBackup, setDeletingBackup] = useState<string | null>(null);
  const [schedule, setSchedule] = useState<PortableScheduleStatus | null>(null);
  const [schedulePassphrase, setSchedulePassphrase] = useState('');
  const [scheduleWorking, setScheduleWorking] = useState(false);
  const [diagnostics, setDiagnostics] = useState<VaultDiagnostics | null>(null);
  const [diagnosticsLoading, setDiagnosticsLoading] = useState(false);
  const [vacuuming, setVacuuming] = useState(false);
  const [csvExporting, setCsvExporting] = useState<CsvExport | null>(null);
  const [auditLog, setAuditLog] = useState<AuditEntry[]>([]);
  const [auditLoading, setAuditLoading] = useState(true);
  const [auditExporting, setAuditExporting] = useState<'json' | 'csv' | null>(null);
  const [auditQuery, setAuditQuery] = useState('');
  const [auditActionFilter, setAuditActionFilter] = useState('all');
  const [auditResultFilter, setAuditResultFilter] = useState<'all' | 'ok' | 'failed'>('all');
  const [auditEncryptedOnly, setAuditEncryptedOnly] = useState(false);
  const [settingsExports, setSettingsExports] = useState<SettingsExportInfo[]>([]);
  const [settingsExportsLoading, setSettingsExportsLoading] = useState(true);
  const [settingsExporting, setSettingsExporting] = useState(false);
  const [settingsImportPreview, setSettingsImportPreview] = useState<SettingsImportPreview | null>(null);
  const [settingsApplying, setSettingsApplying] = useState(false);
  const [settingsQuery, setSettingsQuery] = useState('');
  const [settingsMatchCount, setSettingsMatchCount] = useState(0);
  const [captureIntervalText, setCaptureIntervalText] = useState('60');
  const settingsGridRef = useRef<HTMLDivElement>(null);
  const captureIntervalSecs = settings?.captureIntervalSecs;

  useEffect(() => {
    if (captureIntervalSecs !== undefined) setCaptureIntervalText(String(captureIntervalSecs));
  }, [captureIntervalSecs]);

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

  const loadPortable = useCallback(async () => {
    setPortableLoading(true);
    try {
      setPortableBundles(await api.listPortableBundles());
    } catch (e) {
      notify(`Could not list portable bundles: ${String(e)}`);
      setPortableBundles([]);
    } finally {
      setPortableLoading(false);
    }
  }, [notify]);

  const loadRestoreInfo = useCallback(async () => {
    try {
      setLastRestore(await api.lastRestoreInfo());
    } catch {
      setLastRestore(null);
    }
  }, []);

  const loadSchedule = useCallback(async () => {
    try {
      setSchedule(await api.portableScheduleStatus());
    } catch {
      setSchedule(null);
    }
  }, []);

  const loadAudit = useCallback(async () => {
    setAuditLoading(true);
    try {
      setAuditLog(await api.auditLog());
    } catch {
      setAuditLog([]);
    } finally {
      setAuditLoading(false);
    }
  }, []);

  const loadSettingsExports = useCallback(async () => {
    setSettingsExportsLoading(true);
    try {
      setSettingsExports(await api.listSettingsExports());
    } catch {
      setSettingsExports([]);
    } finally {
      setSettingsExportsLoading(false);
    }
  }, []);

  useEffect(() => {
    let cancelled = false;
    void api.settingsGet()
      .then((s) => {
        if (cancelled) return;
        setSettings(s);
        setExclusionsText(s.exclusions.join('\n'));
        setEncryption(s.encryptionEnabled ? 'on' : 'off');
        setPortableFolder(s.portableFolder);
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
    void loadPortable();
    void loadRestoreInfo();
    void loadSchedule();
    void loadAudit();
    void loadSettingsExports();
    return () => {
      cancelled = true;
    };
  }, [notify, loadBackups, loadPortable, loadRestoreInfo, loadSchedule, loadAudit, loadSettingsExports]);

  const shownBackups = useMemo(() => {
    const q = backupQuery.trim().toLowerCase();
    const filtered = backups.filter((b) => {
      if (backupFilter === 'readable' && !b.readable) return false;
      if (backupFilter === 'encrypted' && !(b.readable && b.encrypted)) return false;
      if (backupFilter === 'unreadable' && b.readable) return false;
      if (!q) return true;
      return b.name.toLowerCase().includes(q) || b.path.toLowerCase().includes(q);
    });
    return [...filtered].sort((a, b) => {
      switch (backupSort) {
        case 'oldest':
          return (a.modifiedMs ?? 0) - (b.modifiedMs ?? 0);
        case 'name':
          return a.name.localeCompare(b.name);
        case 'size':
          return b.sizeBytes - a.sizeBytes;
        case 'newest':
        default:
          return (b.modifiedMs ?? 0) - (a.modifiedMs ?? 0);
      }
    });
  }, [backups, backupQuery, backupFilter, backupSort]);

  const auditActions = useMemo(
    () => [...new Set(auditLog.map((entry) => entry.action))].sort(),
    [auditLog],
  );

  const shownAudit = useMemo(() => {
    const q = auditQuery.trim().toLowerCase();
    return auditLog.filter((entry) => {
      if (auditActionFilter !== 'all' && entry.action !== auditActionFilter) return false;
      if (auditResultFilter === 'ok' && !entry.ok) return false;
      if (auditResultFilter === 'failed' && entry.ok) return false;
      if (auditEncryptedOnly && !entry.encrypted) return false;
      if (!q) return true;
      return (
        auditActionLabel(entry.action).toLowerCase().includes(q) ||
        entry.source.toLowerCase().includes(q) ||
        entry.safetyBackup.toLowerCase().includes(q) ||
        entry.message.toLowerCase().includes(q)
      );
    });
  }, [auditLog, auditQuery, auditActionFilter, auditResultFilter, auditEncryptedOnly]);

  const settingsLoaded = settings !== null;

  useEffect(() => {
    const root = settingsGridRef.current;
    if (!root) return;
    const q = settingsQuery.trim().toLowerCase();
    const sections = Array.from(root.querySelectorAll<HTMLElement>(':scope > section.card'));
    let first: HTMLElement | null = null;
    let visibleCount = 0;
    for (const section of sections) {
      const text = (section.textContent ?? '').toLowerCase();
      const matches = !q || text.includes(q);
      section.style.display = matches ? '' : 'none';
      if (matches) {
        visibleCount++;
        if (!first) first = section;
      }
    }
    setSettingsMatchCount(visibleCount);
    if (q && first) {
      first.scrollIntoView({ behavior: 'smooth', block: 'start' });
    }
  }, [settingsQuery, settingsLoaded]);

  const refreshPreview = () => {
    void api.retentionPreview().then(setPreview).catch(() => setPreview(null));
  };

  const showBackupPreview = (backup: BackupInfo) => {
    if (previewingBackup !== null) return;
    setPreviewingBackup(backup.path);
    void api.previewBackup(backup.path)
      .then((preview) => {
        setBackupPreview(preview);
        if (!preview.readable) {
          notify(`${backup.name}: ${preview.error}`);
        }
      })
      .catch((e) => notify(`Could not preview the backup: ${String(e)}`))
      .finally(() => setPreviewingBackup(null));
  };

  const restoreBackup = (backup: BackupInfo) => {
    if (restoringBackup !== null || previewingBackup !== null) return;
    // Always load a read-only preview first so an unreadable backup is
    // explained instead of swapping the vault blindly.
    setRestoringBackup(backup.path);
    void (async () => {
      try {
        const preview =
          backupPreview?.path === backup.path
            ? backupPreview
            : await api.previewBackup(backup.path);
        setBackupPreview(preview);
        if (!preview.readable) {
          notify(`Cannot restore ${backup.name}: ${preview.error || 'the backup could not be opened'}.`);
          return;
        }
        const ok = window.confirm(
          `Restore "${backup.name}"?\n\n` +
            `Backup contents: ${preview.snapshots.toLocaleString()} snapshot${preview.snapshots === 1 ? '' : 's'}, ` +
            `${preview.snapshotTabs.toLocaleString()} captured tab${preview.snapshotTabs === 1 ? '' : 's'}, ` +
            `${preview.closedTabs.toLocaleString()} closed tab${preview.closedTabs === 1 ? '' : 's'}, ` +
            `${preview.closedWindows.toLocaleString()} closed window${preview.closedWindows === 1 ? '' : 's'} · ` +
            `schema v${preview.schemaVersion}${preview.encrypted ? ' · encrypted' : ' · plaintext'}.\n\n` +
            `The current vault and key.dpapi are copied into backups/ first. ` +
            `The restored vault replaces the database and key together; any open browser host ` +
            `must be closed first or the restore will stop without changing anything.`,
        );
        if (!ok) return;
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
          setPortableFolder(current.portableFolder);
          onChanged?.(current);
        }
        setBackupPreview(null);
        await Promise.all([loadBackups(), loadRestoreInfo(), loadSchedule(), loadAudit()]);
        refreshPreview();
      } catch (e) {
        notify(`Restore failed: ${String(e)}`);
        await loadBackups();
      } finally {
        setRestoringBackup(null);
      }
    })();
  };

  const createPortableBundle = () => {
    if (portableWorking) return;
    if (settings?.encryptionEnabled && portablePassphrase.trim().length < 8) {
      notify('Enter a passphrase of at least 8 characters so the encrypted bundle can be restored by another Windows user or machine.');
      return;
    }
    setPortableWorking('export');
    void (async () => {
      try {
        const out = await api.exportPortableBundle(portablePassphrase);
        notify(
          `Portable bundle created${out.encrypted ? ' (encrypted; your passphrase is required on another machine)' : ''}: ${out.path}`,
        );
        await loadPortable();
      } catch (e) {
        notify(`Could not create portable bundle: ${String(e)}`);
        await loadPortable();
      } finally {
        setPortableWorking(null);
      }
    })();
  };

  const importPortableBundle = (bundle: PortableBundleInfo, asPlaintext: boolean) => {
    if (portableWorking) return;
    const ok = window.confirm(
      `Import portable bundle "${bundle.name}"${asPlaintext ? ' as plaintext' : ''}?\n\n` +
        `The current vault and key.dpapi are copied into backups/ first. The manifest and database ` +
        `checksum are validated before anything changes. An encrypted bundle's key is re-wrapped for ` +
        `this Windows user; enter its passphrase when it came from another user or machine.` +
        `${asPlaintext && bundle.encrypted ? ' The restored vault will be converted back to plaintext.' : ''}\n\n` +
        `Close all browser hosts first or the import stops without changing anything.`,
    );
    if (!ok) return;
    const token = `${bundle.path}:${asPlaintext ? 'plain' : 'encrypted'}`;
    setPortableWorking(token);
    void (async () => {
      try {
        const pass = portablePassphrase.trim() || null;
        const result = await api.importPortableBundle(bundle.path, pass, asPlaintext);
        notify(
          `Imported ${bundle.name} as ${result.encrypted ? 'an encrypted vault' : 'a plaintext vault'}. ` +
            `Previous vault safe at ${result.safetyBackup.split(/[\\/]/).pop()}.` +
            (result.encrypted ? ' Restart browsers so the host reloads the new key.dpapi.' : ''),
        );
        const current = await api.settingsGet().catch(() => null);
        if (current) {
          setSettings(current);
          setEncryption(current.encryptionEnabled ? 'on' : 'off');
          setPortableFolder(current.portableFolder);
          onChanged?.(current);
        }
        await Promise.all([loadBackups(), loadPortable(), loadRestoreInfo(), loadSchedule(), loadAudit()]);
        refreshPreview();
      } catch (e) {
        notify(`Portable import failed: ${String(e)}`);
        await loadPortable();
      } finally {
        setPortableWorking(null);
      }
    })();
  };

  const browsePortableFolder = () => {
    void api.pickFolder('Choose the portable bundle folder')
      .then((picked) => {
        if (!picked) return;
        setPortableFolder(picked);
        notify('Folder chosen — press Save folder to use it.');
      })
      .catch((e) => notify(`Could not open the folder picker: ${String(e)}`));
  };

  const importPortableFromFolder = () => {
    if (portableWorking) return;
    void (async () => {
      try {
        const picked = await api.pickFolder('Choose a TabVault portable bundle folder to import');
        if (!picked) return;
        const name = picked.split(/[\\/]/).filter(Boolean).pop() || 'portable bundle';
        const ok = window.confirm(
          `Import portable bundle "${name}"?\n\n` +
            `The folder is validated (manifest, size, BLAKE3 checksum, keys and database) before anything changes; ` +
            `the current vault and key.dpapi are copied into backups/ first. Enter the bundle passphrase above ` +
            `when it was exported by another Windows user or machine. Close all browser hosts first.`,
        );
        if (!ok) return;
        setPortableWorking(`pick:${picked}`);
        const pass = portablePassphrase.trim() || null;
        const result = await api.importPortableBundleFrom(picked, pass, false);
        notify(
          `Imported ${name} as ${result.encrypted ? 'an encrypted vault' : 'a plaintext vault'}. ` +
            `Previous vault safe at ${result.safetyBackup.split(/[\\/]/).pop()}.` +
            (result.encrypted ? ' Restart browsers so the host reloads the new key.dpapi.' : ''),
        );
        const current = await api.settingsGet().catch(() => null);
        if (current) {
          setSettings(current);
          setEncryption(current.encryptionEnabled ? 'on' : 'off');
          setPortableFolder(current.portableFolder);
          onChanged?.(current);
        }
        await Promise.all([loadBackups(), loadPortable(), loadRestoreInfo(), loadSchedule(), loadAudit()]);
        refreshPreview();
      } catch (e) {
        notify(`Portable import failed: ${String(e)}`);
      } finally {
        setPortableWorking(null);
      }
    })();
  };

  const clearAudit = () => {
    if (auditLog.length === 0) return;
    if (!window.confirm('Clear the restore and undo log?\n\nThis removes the local audit entries only; backups and vault data are untouched.')) return;
    void api.clearAuditLog()
      .then(async () => {
        await loadAudit();
        notify('Restore and undo log cleared.');
      })
      .catch((e) => notify(`Could not clear the audit log: ${String(e)}`));
  };

  const resetAuditFilters = () => {
    setAuditQuery('');
    setAuditActionFilter('all');
    setAuditResultFilter('all');
    setAuditEncryptedOnly(false);
  };

  const exportAudit = (format: 'json' | 'csv') => {
    if (auditExporting !== null) return;
    setAuditExporting(format);
    void (format === 'json' ? api.exportAuditLog() : api.exportAuditCsv())
      .then((path) => notify(`Audit log exported to ${path}`))
      .catch((e) => notify(`Could not export the audit log: ${String(e)}`))
      .finally(() => setAuditExporting(null));
  };

  const createSettingsExport = () => {
    if (settingsExporting) return;
    setSettingsExporting(true);
    void api.exportSettings()
      .then(async (path) => {
        notify(`Settings exported to ${path}`);
        await loadSettingsExports();
      })
      .catch((e) => notify(`Could not export settings: ${String(e)}`))
      .finally(() => setSettingsExporting(false));
  };

  const previewSettingsFile = (item: SettingsExportInfo) => {
    void api.previewSettingsImport(item.path)
      .then((preview) => setSettingsImportPreview(preview))
      .catch((e) => notify(`Could not preview settings file: ${String(e)}`));
  };

  const applySettingsFile = (preview: SettingsImportPreview) => {
    if (settingsApplying) return;
    const ok = window.confirm(
      `Apply ${preview.changed.length} settings change${preview.changed.length === 1 ? '' : 's'} from ${preview.name}?\n\n` +
        `Values are sanitized before saving. The vault database and backups are not changed.`,
    );
    if (!ok) return;
    setSettingsApplying(true);
    void (async () => {
      try {
        const count = await api.applySettingsImport(preview.path);
        notify(`Applied ${count} settings change${count === 1 ? '' : 's'}.`);
        const current = await api.settingsGet().catch(() => null);
        if (current) {
          setSettings(current);
          setExclusionsText(current.exclusions.join('\n'));
          setEncryption(current.encryptionEnabled ? 'on' : 'off');
          setPortableFolder(current.portableFolder);
          onChanged?.(current);
        }
        setSettingsImportPreview(null);
        await loadSettingsExports();
        refreshPreview();
      } catch (e) {
        notify(`Could not apply settings: ${String(e)}`);
      } finally {
        setSettingsApplying(false);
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

  const commitCaptureInterval = () => {
    if (!settings) return;
    const trimmed = captureIntervalText.trim();
    const parsed = Number(trimmed);
    if (trimmed === '' || !Number.isFinite(parsed)) {
      setCaptureIntervalText(String(settings.captureIntervalSecs));
      notify('Enter a capture interval in seconds (5–3600).');
      return;
    }
    const clamped = Math.min(3600, Math.max(5, Math.round(parsed)));
    setCaptureIntervalText(String(clamped));
    if (clamped !== settings.captureIntervalSecs) {
      update({ captureIntervalSecs: clamped });
    }
  };

  const resetSettings = () => {
    if (!window.confirm('Reset every setting to its default? Your vault database, backups and history are untouched.')) {
      return;
    }
    void api.settingsReset()
      .then((current) => {
        setSettings(current);
        setExclusionsText(current.exclusions.join('\n'));
        setEncryption(current.encryptionEnabled ? 'on' : 'off');
        setPortableFolder(current.portableFolder);
        onChanged?.(current);
        refreshPreview();
        notify('Settings reset to defaults.');
      })
      .catch((e) => notify(`Could not reset settings: ${String(e)}`));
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

  const undoRestore = () => {
    if (undoingRestore || !lastRestore?.available) return;
    const ok = window.confirm(
      `Undo the last restore?\n\n` +
        `This puts the vault that was replaced back in place (${lastRestore.safetyBackup.split(/[\\/]/).pop()}). ` +
        `The currently restored vault is copied into backups/ first, so nothing is lost. ` +
        `Close all browser hosts first or the undo stops without changing anything.`,
    );
    if (!ok) return;
    setUndoingRestore(true);
    void (async () => {
      try {
        const result = await api.undoLastRestore();
        notify(
          `Undo complete: put back ${result.restored.split(/[\\/]/).pop()}. ` +
            `Previous vault safe at ${result.safetyBackup.split(/[\\/]/).pop()}.` +
            (result.encrypted ? ' Restart browsers so the host reloads key.dpapi.' : ''),
        );
        const current = await api.settingsGet().catch(() => null);
        if (current) {
          setSettings(current);
          setEncryption(current.encryptionEnabled ? 'on' : 'off');
          setPortableFolder(current.portableFolder);
          onChanged?.(current);
        }
        await Promise.all([loadBackups(), loadPortable(), loadRestoreInfo(), loadSchedule(), loadAudit()]);
        refreshPreview();
      } catch (e) {
        notify(`Undo failed: ${String(e)}`);
        await loadRestoreInfo();
      } finally {
        setUndoingRestore(false);
      }
    })();
  };

  const verifyBackup = (backup: BackupInfo) => {
    if (verifying !== null) return;
    setVerifying(backup.path);
    void api.verifyBackup(backup.path)
      .then((v) => {
        if (!v.readable) {
          notify(`${backup.name}: ${v.messages[0] ?? 'could not be opened'}`);
        } else if (v.integrityOk) {
          notify(`${backup.name} passed the integrity check (${v.encrypted ? 'encrypted' : 'plaintext'}).`);
        } else {
          notify(`${backup.name} opened, but integrity_check reported: ${v.messages.slice(0, 3).join('; ')}`);
        }
      })
      .catch((e) => notify(`Verification failed: ${String(e)}`))
      .finally(() => setVerifying(null));
  };

  const deleteBackup = (backup: BackupInfo) => {
    if (deletingBackup !== null) return;
    const ok = window.confirm(
      `Delete backup "${backup.name}"?\n\n` +
        `This permanently removes that backup file. The current vault and all other backups are untouched.`,
    );
    if (!ok) return;
    setDeletingBackup(backup.path);
    void api.deleteBackup(backup.path)
      .then(async () => {
        if (backupPreview?.path === backup.path) setBackupPreview(null);
        notify(`Deleted backup ${backup.name}.`);
        await Promise.all([loadBackups(), loadRestoreInfo()]);
      })
      .catch((e) => notify(`Could not delete the backup: ${String(e)}`))
      .finally(() => setDeletingBackup(null));
  };

  const runPortableNow = () => {
    if (portableWorking !== null) return;
    setPortableWorking('run-now');
    void (async () => {
      try {
        const out = await api.runPortableBundleNow();
        notify(`Portable bundle created${out.encrypted ? ' (encrypted)' : ''}: ${out.path}`);
        await Promise.all([loadPortable(), loadSchedule()]);
      } catch (e) {
        notify(`Could not create the scheduled bundle: ${String(e)}`);
        await loadSchedule();
      } finally {
        setPortableWorking(null);
      }
    })();
  };

  const clearSchedulePassphrase = () => {
    if (scheduleWorking) return;
    const warn =
      settings?.portableScheduleWeekly && settings.encryptionEnabled
        ? '\n\nWeekly bundles are on and the vault is encrypted, so they will fail until you save a new passphrase.'
        : '';
    if (!window.confirm(`Forget the stored schedule passphrase?${warn}`)) return;
    setScheduleWorking(true);
    void api.clearPortablePassphrase()
      .then((status) => {
        setSchedule(status);
        notify('Stored schedule passphrase removed.');
      })
      .catch((e) => notify(`Could not clear the passphrase: ${String(e)}`))
      .finally(() => setScheduleWorking(false));
  };

  const verifyPortableBundle = (bundle: PortableBundleInfo) => {
    if (portableWorking !== null) return;
    setPortableWorking(`verify:${bundle.path}`);
    void api.verifyPortableBundle(bundle.path)
      .then((v) => {
        if (v.manifestOk && v.checksumOk && v.readable) {
          notify(`${bundle.name} verified: manifest and checksum match, and the database opens.`);
        } else if (v.manifestOk && v.checksumOk) {
          notify(`${bundle.name}: manifest and checksum match. ${v.messages.join(' ')}`);
        } else {
          notify(`${bundle.name} failed verification: ${v.messages.join(' ')}`);
        }
      })
      .catch((e) => notify(`Could not verify the bundle: ${String(e)}`))
      .finally(() => setPortableWorking(null));
  };

  const deletePortableBundle = (bundle: PortableBundleInfo) => {
    if (portableWorking !== null) return;
    const ok = window.confirm(
      `Delete portable bundle "${bundle.name}"?\n\n` +
        `This permanently removes that bundle folder. The current vault and other bundles are untouched.`,
    );
    if (!ok) return;
    setPortableWorking(`delete:${bundle.path}`);
    void api.deletePortableBundle(bundle.path)
      .then(async () => {
        notify(`Deleted portable bundle ${bundle.name}.`);
        await Promise.all([loadPortable(), loadSchedule()]);
      })
      .catch((e) => notify(`Could not delete the bundle: ${String(e)}`))
      .finally(() => setPortableWorking(null));
  };

  const savePortableFolderValue = (value: string) => {
    if (!settings) return;
    const trimmed = value.trim();
    const previous = settings;
    const next = { ...settings, portableFolder: trimmed };
    setSettings(next);
    setPortableFolder(trimmed);
    onChanged?.(next);
    void api.settingsSet(next)
      .then(async () => {
        await Promise.all([loadPortable(), loadSchedule()]);
        notify(trimmed ? `Portable bundles will use ${trimmed}.` : 'Portable bundles use the default folder.');
      })
      .catch(async (e) => {
        notify(`Could not save the portable folder: ${String(e)}`);
        try {
          const current = await api.settingsGet();
          setSettings(current);
          setPortableFolder(current.portableFolder);
          onChanged?.(current);
        } catch {
          setSettings(previous);
          setPortableFolder(previous.portableFolder);
        }
      });
  };

  const saveSchedule = (enabled: boolean) => {
    if (!settings || scheduleWorking) return;
    if (
      enabled &&
      settings.encryptionEnabled &&
      !schedule?.hasPassphrase &&
      schedulePassphrase.trim().length < 8
    ) {
      notify('Enter a passphrase of at least 8 characters to enable weekly bundles for an encrypted vault.');
      return;
    }
    setScheduleWorking(true);
    void (async () => {
      try {
        const status = await api.setPortableSchedule(
          enabled,
          settings.portableKeep,
          schedulePassphrase.trim() || null,
        );
        setSchedule(status);
        setSchedulePassphrase('');
        const current = await api.settingsGet().catch(() => null);
        if (current) {
          setSettings(current);
          onChanged?.(current);
        }
        await loadPortable();
        notify(enabled ? 'Weekly portable bundles are on.' : 'Weekly portable bundles are off.');
      } catch (e) {
        notify(`Could not update the schedule: ${String(e)}`);
        await loadSchedule();
      } finally {
        setScheduleWorking(false);
      }
    })();
  };

  const saveSchedulePassphrase = () => {
    if (!settings || scheduleWorking) return;
    if (schedulePassphrase.trim().length < 8) {
      notify('Use at least 8 characters for the schedule passphrase.');
      return;
    }
    setScheduleWorking(true);
    void (async () => {
      try {
        const status = await api.setPortableSchedule(
          settings.portableScheduleWeekly,
          settings.portableKeep,
          schedulePassphrase.trim(),
        );
        setSchedule(status);
        setSchedulePassphrase('');
        notify('Schedule passphrase saved (DPAPI-protected, outside the vault database).');
      } catch (e) {
        notify(`Could not save the passphrase: ${String(e)}`);
      } finally {
        setScheduleWorking(false);
      }
    })();
  };

  const runDiagnostics = () => {
    if (diagnosticsLoading) return;
    setDiagnosticsLoading(true);
    void api.diagnostics()
      .then((d) => setDiagnostics(d))
      .catch((e) => notify(`Diagnostics failed: ${String(e)}`))
      .finally(() => setDiagnosticsLoading(false));
  };

  const vacuumVault = () => {
    if (vacuuming) return;
    const ok = window.confirm(
      'Optimize the vault now?\n\n' +
        'This rebuilds the database file to reclaim free space. It is safe while TabVault is open, ' +
        'but large vaults can take a moment.',
    );
    if (!ok) return;
    setVacuuming(true);
    void api.vacuumDatabase()
      .then((out) => {
        notify(
          `Vault optimized: ${fmtBytes(out.beforeBytes)} → ${fmtBytes(out.afterBytes)} ` +
            `(${fmtBytes(out.freedBytes)} reclaimed).`,
        );
        void api.diagnostics().then(setDiagnostics).catch(() => undefined);
      })
      .catch((e) => notify(`Optimize failed: ${String(e)}`))
      .finally(() => setVacuuming(false));
  };

  const exportCsv = (kind: CsvExport) => {
    if (csvExporting !== null) return;
    setCsvExporting(kind);
    void (kind === 'tabs' ? api.exportCsv() : api.exportSnapshotsCsv())
      .then((path) => notify(`CSV exported to ${path}`))
      .catch((e) => notify(`CSV export failed: ${String(e)}`))
      .finally(() => setCsvExporting(null));
  };

  if (!settings) {
    return <div className="screen"><div className="muted">Loading…</div></div>;
  }

  return (
    <div className="screen" style={{ overflow: 'hidden' }}>
      <div className="screen-header" style={{ gap: 8 }}>
        <h1>Settings</h1>
        <input
          type="search"
          placeholder="Search settings…"
          value={settingsQuery}
          onChange={(e) => setSettingsQuery(e.target.value)}
          aria-label="Search settings"
          spellCheck={false}
          style={{ marginLeft: 'auto', minWidth: 220 }}
        />
        {settingsQuery.trim() && (
          <button className="btn small" onClick={() => setSettingsQuery('')}>Clear</button>
        )}
        {settingsQuery.trim() && settingsMatchCount > 0 && (
          <span className="muted" style={{ fontSize: 11.5 }}>
            {settingsMatchCount} section{settingsMatchCount === 1 ? '' : 's'}
          </span>
        )}
        <button
          className="btn small"
          title="Return every setting to its default value; the vault database, backups and history are untouched"
          onClick={resetSettings}
        >
          Reset to defaults
        </button>
      </div>
      {settingsQuery.trim() && settingsMatchCount === 0 && (
        <div className="empty" style={{ padding: 24 }}>
          <h3>No settings match “{settingsQuery.trim()}”</h3>
          <p>Try a different word, or clear the search to see every section again.</p>
          <button className="btn" onClick={() => setSettingsQuery('')}>Clear search</button>
        </div>
      )}
      <div className="settings-grid" ref={settingsGridRef}>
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
              <div className="help">Full-state snapshot every N seconds (5–3600; deduplicated — idle browser writes nothing).</div>
            </div>
            <div style={{ display: 'flex', gap: 8, alignItems: 'center' }}>
              <input
                type="number"
                min={5}
                max={3600}
                step={5}
                value={captureIntervalText}
                onChange={(e) => setCaptureIntervalText(e.target.value)}
                onBlur={commitCaptureInterval}
                onKeyDown={(e) => {
                  if (e.key === 'Enter') {
                    e.preventDefault();
                    commitCaptureInterval();
                  }
                }}
                aria-label="Capture interval in seconds"
                style={{ width: 110 }}
              />
              <span className="muted" style={{ fontSize: 11.5 }}>seconds</span>
            </div>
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
            <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap' }}>
              <button className="btn" onClick={() => void api.exportJson().then((p) => notify(`Exported to ${p}`)).catch((e) => notify(`Export failed: ${String(e)}`))}>JSON</button>
              <button className="btn" onClick={() => void api.exportHtml().then((p) => notify(`Exported to ${p}`)).catch((e) => notify(`Export failed: ${String(e)}`))}>HTML</button>
              <button
                className="btn"
                disabled={csvExporting !== null}
                title="Closed-tab history as a spreadsheet-friendly CSV"
                onClick={() => exportCsv('tabs')}
              >
                {csvExporting === 'tabs' ? 'Exporting…' : 'CSV (tabs)'}
              </button>
              <button
                className="btn"
                disabled={csvExporting !== null}
                title="Snapshot timeline as a spreadsheet-friendly CSV"
                onClick={() => exportCsv('snapshots')}
              >
                {csvExporting === 'snapshots' ? 'Exporting…' : 'CSV (snapshots)'}
              </button>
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
            <div style={{ marginLeft: 'auto', display: 'flex', gap: 8, flexWrap: 'wrap' }}>
              <button
                className="btn small"
                title="Open the backups folder in File Explorer"
                onClick={() => void api.openBackupsFolder().catch((e) => notify(String(e)))}
              >
                Open folder
              </button>
              <button
                className="btn small"
                disabled={backupsLoading || restoringBackup !== null}
                onClick={() => void loadBackups()}
              >
                {backupsLoading ? 'Scanning…' : 'Refresh'}
              </button>
            </div>
          </div>
          <div className="help" style={{ marginBottom: 10 }}>
            Files in <code>%APPDATA%\TabVault\backups</code>. Restoring keeps a fresh{' '}
            <code>tabvault-pre-restore-*</code> copy of the current vault and key.dpapi first,
            then swaps the database and key together. Browser hosts must be closed or the swap
            stops without changing anything.
          </div>
          {backups.length > 0 && (
            <div className="muted" style={{ fontSize: 11.5, marginBottom: 8 }}>
              Newest backup: {backups[0].name} · {fmtAge(backups[0].modifiedMs)} · {fmtBytes(backups[0].sizeBytes)}
            </div>
          )}
          {backupPreview && (
            <div
              className="form-row"
              style={{ alignItems: 'flex-start', background: 'var(--panel-2)', borderRadius: 8, padding: '10px 12px', marginBottom: 10 }}
            >
              <div style={{ minWidth: 0 }}>
                <div className="label">Backup preview: {backupPreview.name}</div>
                {backupPreview.readable ? (
                  <>
                    <div className="help">
                      {backupPreview.snapshots.toLocaleString()} snapshot{backupPreview.snapshots === 1 ? '' : 's'} ·{' '}
                      {backupPreview.snapshotTabs.toLocaleString()} captured tab{backupPreview.snapshotTabs === 1 ? '' : 's'} ·{' '}
                      {backupPreview.closedTabs.toLocaleString()} closed tab{backupPreview.closedTabs === 1 ? '' : 's'} ·{' '}
                      {backupPreview.closedWindows.toLocaleString()} closed window{backupPreview.closedWindows === 1 ? '' : 's'}<br />
                      Schema v{backupPreview.schemaVersion} · {backupPreview.encrypted ? 'encrypted' : 'plaintext'} · read-only preview, nothing changed
                    </div>
                    {backupPreview.sampleTabs.length > 0 ? (
                      <div style={{ marginTop: 8 }}>
                        <div className="muted" style={{ fontSize: 10.5, textTransform: 'uppercase', letterSpacing: '0.05em' }}>
                          Sample tabs from the newest snapshot
                        </div>
                        <ul style={{ margin: '4px 0 0', paddingLeft: 18, fontSize: 11.5 }}>
                          {backupPreview.sampleTabs.map((tab, i) => (
                            <li key={`${tab.windowId}-${i}-${tab.url}`} style={{ wordBreak: 'break-word' }}>
                              {tab.title || tab.url}{' '}
                              {tab.pinned && <span className="badge pin">pinned</span>}
                              <span className="muted"> — {tab.url}</span>
                            </li>
                          ))}
                        </ul>
                      </div>
                    ) : (
                      <div className="help" style={{ marginTop: 6 }}>
                        No captured tabs are available in this backup yet.
                      </div>
                    )}
                  </>
                ) : (
                  <div className="help" style={{ color: 'var(--warn)' }}>{backupPreview.error}</div>
                )}
              </div>
              <button className="btn small" onClick={() => setBackupPreview(null)}>Close preview</button>
            </div>
          )}
          {lastRestore?.available && (
            <div
              className="form-row"
              style={{ alignItems: 'center', background: 'var(--panel-2)', borderRadius: 8, padding: '8px 12px', marginBottom: 10 }}
            >
              <div style={{ minWidth: 0 }}>
                <div className="label">Last restore can be undone</div>
                <div className="help" title={lastRestore.restoredFrom}>
                  Restored {lastRestore.restoredFrom.split(/[\\/]/).pop()} · safety copy {lastRestore.safetyBackup.split(/[\\/]/).pop()}
                  {lastRestore.takenMs ? ` · ${fmtDateTime(lastRestore.takenMs)}` : ''}
                </div>
              </div>
              <button
                className="btn"
                disabled={undoingRestore || restoringBackup !== null}
                title="Put the vault that was replaced back in place"
                onClick={undoRestore}
              >
                {undoingRestore ? 'Undoing…' : 'Undo last restore'}
              </button>
            </div>
          )}
          {backups.length > 0 && (
            <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap', alignItems: 'center', marginBottom: 8 }}>
              <input
                type="search"
                placeholder="Filter backups…"
                value={backupQuery}
                onChange={(e) => setBackupQuery(e.target.value)}
                aria-label="Filter backups"
                spellCheck={false}
                style={{ minWidth: 170 }}
              />
              <select
                value={backupFilter}
                onChange={(e) => setBackupFilter(e.target.value as BackupFilter)}
                aria-label="Backup filter"
              >
                <option value="all">All backups</option>
                <option value="readable">Readable</option>
                <option value="encrypted">Readable · encrypted</option>
                <option value="unreadable">Unreadable</option>
              </select>
              <select
                value={backupSort}
                onChange={(e) => setBackupSort(e.target.value as BackupSort)}
                aria-label="Backup sort"
              >
                <option value="newest">Newest first</option>
                <option value="oldest">Oldest first</option>
                <option value="name">Name A–Z</option>
                <option value="size">Largest first</option>
              </select>
              <span className="muted" style={{ fontSize: 11.5 }}>
                {shownBackups.length} of {backups.length}
              </span>
            </div>
          )}
          {shownBackups.length === 0 && !backupsLoading ? (
            <div className="empty" style={{ padding: 24 }}>
              <h3>{backups.length === 0 ? 'No local backups yet' : 'No backups match this filter'}</h3>
              <p>
                {backups.length === 0
                  ? 'Use “Back up now” above or leave daily backups on; copies appear here with size and readability.'
                  : 'Try a different name or switch the filter back to All backups.'}
              </p>
            </div>
          ) : (
            <div>
              {shownBackups.map((backup) => (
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
                    disabled={previewingBackup !== null || restoringBackup !== null}
                    title="Show a read-only summary of this backup before restoring"
                    onClick={() => showBackupPreview(backup)}
                  >
                    {previewingBackup === backup.path ? 'Loading…' : 'Preview'}
                  </button>
                  <button
                    className="btn small"
                    disabled={verifying !== null || deletingBackup !== null}
                    title="Open this backup read-only and run PRAGMA integrity_check"
                    onClick={() => verifyBackup(backup)}
                  >
                    {verifying === backup.path ? 'Checking…' : 'Verify'}
                  </button>
                  <button
                    className="btn small"
                    disabled={
                      restoringBackup !== null ||
                      undoingRestore ||
                      deletingBackup !== null
                    }
                    title="Delete this backup file"
                    onClick={() => deleteBackup(backup)}
                  >
                    {deletingBackup === backup.path ? 'Deleting…' : 'Delete'}
                  </button>
                  <button
                    className="btn small"
                    disabled={!backup.readable || restoringBackup !== null || undoingRestore}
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

        <section className="card">
          <div style={{ display: 'flex', alignItems: 'center', gap: 10, marginBottom: 8 }}>
            <h2 style={{ margin: 0 }}>Portable backup bundle</h2>
            <div style={{ marginLeft: 'auto', display: 'flex', gap: 8, flexWrap: 'wrap' }}>
              <button
                className="btn small"
                disabled={portableWorking !== null}
                title="Create a portable bundle now using the saved schedule passphrase"
                onClick={runPortableNow}
              >
                {portableWorking === 'run-now' ? 'Creating…' : 'Run now'}
              </button>
              <button
                className="btn small"
                disabled={portableWorking !== null}
                title="Pick a portable bundle folder outside the configured root and import it"
                onClick={importPortableFromFolder}
              >
                {portableWorking?.startsWith('pick:') ? 'Importing…' : 'Import from folder…'}
              </button>
              <button
                className="btn small"
                title="Open the resolved portable bundle folder in File Explorer"
                onClick={() =>
                  void api.openPortableFolder()
                    .then((p) => notify(`Opened ${p}`))
                    .catch((e) => notify(String(e)))
                }
              >
                Open folder
              </button>
              <button
                className="btn small"
                disabled={portableLoading || portableWorking !== null}
                onClick={() => void loadPortable()}
              >
                {portableLoading ? 'Scanning…' : 'Refresh'}
              </button>
            </div>
          </div>
          <div className="help" style={{ marginBottom: 10 }}>
            Creates a single folder in the folder below (default <code>%APPDATA%\TabVault\backups\portable</code>) containing
            the database, <code>manifest.json</code> (format/version, encrypted flag, size and BLAKE3
            checksum), <code>key.dpapi</code>, and a passphrase-protected <code>key.passphrase</code>.
            Import validates the manifest and checksum before replacing anything; an encrypted
            bundle's key is re-wrapped for this Windows user, so it works on another user or machine
            with the passphrase. You can also restore it as plaintext.
          </div>
          <div className="form-row">
            <div style={{ minWidth: 0 }}>
              <label className="label" htmlFor="portable-folder">Portable bundle folder</label>
              <div className="help">
                Leave empty for the default. Relative paths resolve from the TabVault data folder, and{' '}
                <code>%VAR%</code> is expanded. In use:{' '}
                <code>{schedule?.folder ?? (settings.portableFolder || '%APPDATA%\\TabVault\\backups\\portable')}</code>
              </div>
            </div>
            <div style={{ display: 'flex', gap: 8, alignItems: 'center', flexWrap: 'wrap', justifyContent: 'flex-end' }}>
              <input
                id="portable-folder"
                type="text"
                value={portableFolder}
                onChange={(e) => setPortableFolder(e.target.value)}
                placeholder="Default folder"
                spellCheck={false}
                style={{ minWidth: 260 }}
              />
              <button className="btn small" title="Pick a folder with the Windows folder picker" onClick={browsePortableFolder}>
                Browse…
              </button>
              <button className="btn small" onClick={() => savePortableFolderValue(portableFolder)}>
                Save folder
              </button>
              <button
                className="btn small"
                disabled={!settings.portableFolder && !portableFolder}
                title="Return to %APPDATA%\TabVault\backups\portable"
                onClick={() => savePortableFolderValue('')}
              >
                Use default
              </button>
            </div>
          </div>
          <div className="form-row">
            <div>
              <label className="label" htmlFor="portable-passphrase">Bundle passphrase</label>
              <div className="help">At least 8 characters. Required to create an encrypted bundle and to import it on another Windows user/machine. Kept in memory only.</div>
            </div>
            <div style={{ display: 'flex', gap: 8, alignItems: 'center' }}>
              <input
                id="portable-passphrase"
                type="password"
                value={portablePassphrase}
                onChange={(e) => setPortablePassphrase(e.target.value)}
                placeholder="Bundle passphrase"
                autoComplete="new-password"
                style={{ minWidth: 230 }}
              />
              <button
                className="btn primary"
                disabled={portableWorking !== null}
                title="Write database + key together into a portable folder"
                onClick={createPortableBundle}
              >
                {portableWorking === 'export' ? 'Creating…' : 'Create portable bundle'}
              </button>
            </div>
          </div>
          <div className="form-row">
            <div>
              <div className="label">Weekly automatic bundle</div>
              <div className="help">
                Once a week TabVault writes a portable bundle into the folder above, keeping the newest {settings.portableKeep} bundles.
                The schedule passphrase is DPAPI-protected in <code>portable-passphrase.dpapi</code> beside the vault — never inside the database.
                {schedule && (
                  <>
                    <br />
                    {schedule.hasPassphrase
                      ? 'Schedule passphrase stored.'
                      : settings.encryptionEnabled
                        ? 'No schedule passphrase stored yet — required for encrypted vaults.'
                        : 'Plaintext vault — no schedule passphrase needed.'}
                    {schedule.lastRunMs > 0 && <> · Last run {fmtDateTime(schedule.lastRunMs)}.</>}
                    {settings.portableScheduleWeekly && (
                      <>
                        {' '}
                        {schedule.nextRunMs > Date.now()
                          ? `Next run ${fmtDateTime(schedule.nextRunMs)}.`
                          : 'Next run: the next hourly maintenance pass.'}
                      </>
                    )}
                    {schedule.lastError && (
                      <>
                        <br />
                        <span style={{ color: 'var(--warn)' }}>{schedule.lastError}</span>
                      </>
                    )}
                    {schedule.lastBundle && (
                      <>
                        <br />
                        Latest bundle: <code>{schedule.lastBundle}</code>
                      </>
                    )}
                  </>
                )}
              </div>
            </div>
            <div style={{ display: 'flex', gap: 8, alignItems: 'center', flexWrap: 'wrap', justifyContent: 'flex-end' }}>
              <select
                value={settings.portableKeep}
                onChange={(e) => update({ portableKeep: Number(e.target.value) })}
                aria-label="Portable bundles to keep"
              >
                {[1, 2, 4, 8, 12, 26].map((n) => (
                  <option key={n} value={n}>{n} bundle{n === 1 ? '' : 's'}</option>
                ))}
              </select>
              <button
                className={`chip ${settings.portableScheduleWeekly ? 'active' : ''}`}
                disabled={scheduleWorking}
                aria-pressed={settings.portableScheduleWeekly}
                title="Write a portable bundle automatically once a week"
                onClick={() => saveSchedule(!settings.portableScheduleWeekly)}
              >
                {settings.portableScheduleWeekly ? 'Weekly — on' : 'Weekly — off'}
              </button>
            </div>
          </div>
          <div className="form-row">
            <div>
              <label className="label" htmlFor="schedule-passphrase">Schedule passphrase</label>
              <div className="help">At least 8 characters. Saved with DPAPI when you press Save; used only by the weekly bundle.</div>
            </div>
            <div style={{ display: 'flex', gap: 8, alignItems: 'center' }}>
              <input
                id="schedule-passphrase"
                type="password"
                value={schedulePassphrase}
                onChange={(e) => setSchedulePassphrase(e.target.value)}
                placeholder="Schedule passphrase"
                autoComplete="new-password"
                style={{ minWidth: 210 }}
              />
              <button
                className="btn small"
                disabled={scheduleWorking || schedulePassphrase.trim().length < 8}
                onClick={saveSchedulePassphrase}
              >
                {scheduleWorking ? 'Saving…' : 'Save passphrase'}
              </button>
              {schedule?.hasPassphrase && (
                <button
                  className="btn small"
                  disabled={scheduleWorking}
                  title="Remove the DPAPI-protected schedule passphrase file"
                  onClick={clearSchedulePassphrase}
                >
                  Forget
                </button>
              )}
            </div>
          </div>
          {portableBundles.length === 0 && !portableLoading ? (
            <div className="empty" style={{ padding: 24 }}>
              <h3>No portable bundles yet</h3>
              <p>Create one above to move a vault to another Windows user or machine, or to keep an encrypted copy with its key together.</p>
            </div>
          ) : (
            <div>
              {portableBundles.map((bundle) => {
                const plainToken = `${bundle.path}:plain`;
                const encToken = `${bundle.path}:encrypted`;
                const busy = portableWorking !== null;
                return (
                  <div key={bundle.path} className="row" style={{ padding: '8px 4px', minHeight: 0, flexWrap: 'wrap' }}>
                    <div className="row-text" style={{ flex: 1, minWidth: 0 }}>
                      <div className="row-title" style={{ fontFamily: 'Consolas, monospace', fontSize: 12 }} title={bundle.path}>
                        {bundle.name}
                      </div>
                      <div className="row-meta">
                        <span>{fmtDateTime(bundle.createdMs)}</span>
                        <span>{fmtBytes(bundle.databaseSize)}</span>
                        {!bundle.valid ? (
                          <span className="badge low">invalid manifest / database</span>
                        ) : bundle.encrypted ? (
                          <span className="badge low">encrypted</span>
                        ) : (
                          <span className="badge source">plaintext</span>
                        )}
                        {bundle.encrypted && bundle.hasPassphraseKey && (
                          <span className="badge source" title="Key wrapped with a passphrase; works on another user or machine">passphrase key</span>
                        )}
                        {bundle.encrypted && bundle.hasDpapiKey && (
                          <span className="badge" title="Key wrapped with DPAPI for the exporting Windows user">DPAPI key</span>
                        )}
                      </div>
                    </div>
                    <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
                      <button
                        className="btn small"
                        disabled={!bundle.valid || busy}
                        title={bundle.valid ? 'Validate, save the current vault, then import this bundle' : 'The manifest or database failed validation'}
                        onClick={() => importPortableBundle(bundle, false)}
                      >
                        {portableWorking === encToken ? 'Importing…' : 'Import'}
                      </button>
                      {bundle.encrypted && (
                        <button
                          className="btn small"
                          disabled={!bundle.valid || busy}
                          title="Import and convert the restored encrypted vault to plaintext"
                          onClick={() => importPortableBundle(bundle, true)}
                        >
                          {portableWorking === plainToken ? 'Converting…' : 'Import as plaintext'}
                        </button>
                      )}
                      <button
                        className="btn small"
                        disabled={busy}
                        title="Re-check the manifest, database size and BLAKE3 checksum"
                        onClick={() => verifyPortableBundle(bundle)}
                      >
                        {portableWorking === `verify:${bundle.path}` ? 'Verifying…' : 'Verify'}
                      </button>
                      <button
                        className="btn small"
                        disabled={busy}
                        title="Delete this bundle folder"
                        onClick={() => deletePortableBundle(bundle)}
                      >
                        {portableWorking === `delete:${bundle.path}` ? 'Deleting…' : 'Delete'}
                      </button>
                    </div>
                  </div>
                );
              })}
            </div>
          )}
        </section>

        <section className="card">
          <div style={{ display: 'flex', alignItems: 'center', gap: 10, marginBottom: 8 }}>
            <h2 style={{ margin: 0 }}>Diagnostics &amp; storage</h2>
            <button
              className="btn small"
              style={{ marginLeft: 'auto' }}
              disabled={diagnosticsLoading}
              onClick={runDiagnostics}
            >
              {diagnosticsLoading ? 'Checking…' : 'Run diagnostics'}
            </button>
            <button
              className="btn small"
              disabled={vacuuming}
              title="Rebuild the vault file to reclaim free pages (VACUUM)"
              onClick={vacuumVault}
            >
              {vacuuming ? 'Optimizing…' : 'Optimize vault'}
            </button>
          </div>
          <div className="help" style={{ marginBottom: 10 }}>
            Integrity check, file stats and row counts, computed locally from the open vault.
            Nothing here is uploaded. Optimize reclaims space after large imports or deletions.
          </div>
          <div className="form-row">
            <div>
              <div className="label">Daily scheduled integrity check</div>
              <div className="help">Runs read-only PRAGMA integrity_check once a day on the hourly maintenance tick; failures appear here as warnings.</div>
            </div>
            <button
              className={`chip ${settings.maintenanceIntegrityDaily ? 'active' : ''}`}
              aria-pressed={settings.maintenanceIntegrityDaily}
              onClick={() => update({ maintenanceIntegrityDaily: !settings.maintenanceIntegrityDaily })}
            >
              {settings.maintenanceIntegrityDaily ? 'Daily — on' : 'Daily — off'}
            </button>
          </div>
          <div className="form-row">
            <div>
              <div className="label">Weekly scheduled optimize (VACUUM)</div>
              <div className="help">Rebuilds the vault once a week on the maintenance tick when the integrity check is not failing.</div>
            </div>
            <button
              className={`chip ${settings.maintenanceVacuumWeekly ? 'active' : ''}`}
              aria-pressed={settings.maintenanceVacuumWeekly}
              onClick={() => update({ maintenanceVacuumWeekly: !settings.maintenanceVacuumWeekly })}
            >
              {settings.maintenanceVacuumWeekly ? 'Weekly — on' : 'Weekly — off'}
            </button>
          </div>
          {!diagnostics ? (
            <div className="muted" style={{ fontSize: 12 }}>
              Run diagnostics to check the vault's integrity and see where its space goes.
            </div>
          ) : (
            <div>
              <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(170px, 1fr))', gap: 8, marginBottom: 10 }}>
                {([
                  ['Integrity', diagnostics.integrityOk ? 'OK' : 'Issues found'],
                  ['Vault size', `${fmtBytes(diagnostics.fileSizeBytes)} file · ${fmtBytes(diagnostics.diskUsageBytes)} pages`],
                  ['Encryption', diagnostics.encrypted ? 'Encrypted' : 'Plaintext'],
                  ['Schema version', String(diagnostics.schemaVersion)],
                  ['Journal mode', diagnostics.journalMode],
                  ['Pages', `${diagnostics.pageCount.toLocaleString()} × ${diagnostics.pageSize} B`],
                  ['Snapshots', diagnostics.snapshots.toLocaleString()],
                  ['Closed tabs', diagnostics.closedTabs.toLocaleString()],
                  ['Closed windows', diagnostics.closedWindows.toLocaleString()],
                  ['Pinned sites', diagnostics.pinnedSites.toLocaleString()],
                  ['Import batches', diagnostics.importBatches.toLocaleString()],
                  ['Last retention', diagnostics.lastRetentionMs ? fmtDateTime(diagnostics.lastRetentionMs) : 'never'],
                  ['Last backup', diagnostics.lastBackupMs ? fmtDateTime(diagnostics.lastBackupMs) : 'never'],
                  ['Last optimize', diagnostics.lastVacuumMs ? fmtDateTime(diagnostics.lastVacuumMs) : 'never'],
                  [
                    'Scheduled integrity',
                    diagnostics.lastMaintenanceIntegrityMs
                      ? `${diagnostics.lastMaintenanceIntegrityOk ? 'OK' : 'Failed'} · ${fmtDateTime(diagnostics.lastMaintenanceIntegrityMs)}`
                      : (diagnostics.maintenanceIntegrityDaily ? 'due next tick' : 'never'),
                  ],
                  [
                    'Scheduled optimize',
                    diagnostics.lastMaintenanceVacuumMs
                      ? `${diagnostics.lastMaintenanceVacuumOk ? 'OK' : 'Failed'} · ${fmtDateTime(diagnostics.lastMaintenanceVacuumMs)}`
                      : (diagnostics.maintenanceVacuumWeekly ? 'due next tick' : 'never'),
                  ],
                ] as [string, string][]).map(([label, value]) => (
                  <div
                    key={label}
                    style={{ padding: '8px 10px', border: '1px solid var(--border)', borderRadius: 8, background: 'var(--panel-2)' }}
                  >
                    <div className="muted" style={{ fontSize: 10.5, textTransform: 'uppercase', letterSpacing: '0.05em' }}>{label}</div>
                    <div style={{ fontSize: 13, fontWeight: 600, wordBreak: 'break-word' }}>{value}</div>
                  </div>
                ))}
              </div>
              <div style={{ display: 'flex', gap: 8, alignItems: 'center' }}>
                <div className="muted" style={{ fontSize: 11, wordBreak: 'break-all', flex: 1 }}>{diagnostics.vaultPath}</div>
                <button
                  className="btn small"
                  title="Copy the vault path to the clipboard"
                  onClick={() =>
                    void copyToClipboard(diagnostics.vaultPath)
                      .then(() => notify('Vault path copied.'))
                      .catch((e) => notify(`Could not copy the path: ${String(e)}`))
                  }
                >
                  Copy path
                </button>
              </div>
              {!diagnostics.integrityOk && diagnostics.integrityMessages.length > 0 && (
                <ul style={{ margin: '8px 0 0', paddingLeft: 18, fontSize: 12, color: 'var(--warn)' }}>
                  {diagnostics.integrityMessages.map((msg, i) => (
                    <li key={i}>{msg}</li>
                  ))}
                </ul>
              )}
              {diagnostics.lastMaintenanceIntegrityMs > 0 && !diagnostics.lastMaintenanceIntegrityOk && (
                <div className="help" style={{ color: 'var(--warn)', marginTop: 8 }}>
                  Scheduled integrity check {fmtDateTime(diagnostics.lastMaintenanceIntegrityMs)}:{' '}
                  {diagnostics.lastMaintenanceIntegrityMessage || 'failed'}
                </div>
              )}
              {diagnostics.lastMaintenanceVacuumMs > 0 && !diagnostics.lastMaintenanceVacuumOk && (
                <div className="help" style={{ color: 'var(--warn)', marginTop: 4 }}>
                  Scheduled optimize {fmtDateTime(diagnostics.lastMaintenanceVacuumMs)}:{' '}
                  {diagnostics.lastMaintenanceVacuumError || 'failed'}
                </div>
              )}
            </div>
          )}
        </section>

        <section className="card">
          <div style={{ display: 'flex', alignItems: 'center', gap: 10, marginBottom: 8 }}>
            <h2 style={{ margin: 0 }}>Restore &amp; undo log</h2>
            <div style={{ marginLeft: 'auto', display: 'flex', gap: 8, flexWrap: 'wrap' }}>
              <button className="btn small" disabled={auditLoading} onClick={() => void loadAudit()}>
                {auditLoading ? 'Loading…' : 'Refresh'}
              </button>
              <button className="btn small" disabled={auditExporting !== null} onClick={() => exportAudit('json')}>
                {auditExporting === 'json' ? 'Exporting…' : 'Export JSON'}
              </button>
              <button className="btn small" disabled={auditExporting !== null} onClick={() => exportAudit('csv')}>
                {auditExporting === 'csv' ? 'Exporting…' : 'Export CSV'}
              </button>
              <button className="btn small" disabled={auditLog.length === 0} onClick={clearAudit}>
                Clear log
              </button>
            </div>
          </div>
          <div className="help" style={{ marginBottom: 10 }}>
            Local history of backup restores, portable imports and undos (newest first, up to 100 entries).
            Stored in the vault settings; nothing leaves this machine.
          </div>
          {auditLog.length > 0 && (
            <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap', alignItems: 'center', marginBottom: 8 }}>
              <input
                type="search"
                placeholder="Filter log by source or message…"
                value={auditQuery}
                onChange={(e) => setAuditQuery(e.target.value)}
                aria-label="Filter audit log"
                spellCheck={false}
                style={{ minWidth: 180 }}
              />
              <select
                value={auditActionFilter}
                onChange={(e) => setAuditActionFilter(e.target.value)}
                aria-label="Audit action filter"
              >
                <option value="all">All actions</option>
                {auditActions.map((action) => (
                  <option key={action} value={action}>{auditActionLabel(action)}</option>
                ))}
              </select>
              <select
                value={auditResultFilter}
                onChange={(e) => setAuditResultFilter(e.target.value as 'all' | 'ok' | 'failed')}
                aria-label="Audit result filter"
              >
                <option value="all">All results</option>
                <option value="ok">Succeeded only</option>
                <option value="failed">Failed only</option>
              </select>
              <button
                className={`chip ${auditEncryptedOnly ? 'active' : ''}`}
                aria-pressed={auditEncryptedOnly}
                onClick={() => setAuditEncryptedOnly((v) => !v)}
              >
                Encrypted only
              </button>
              {(auditQuery.trim() || auditActionFilter !== 'all' || auditResultFilter !== 'all' || auditEncryptedOnly) && (
                <button className="btn small" onClick={resetAuditFilters}>Reset filters</button>
              )}
              <span className="muted" style={{ marginLeft: 'auto', fontSize: 11.5 }}>
                {shownAudit.length} of {auditLog.length}
              </span>
            </div>
          )}
          {auditLog.length === 0 ? (
            <div className="muted" style={{ fontSize: 12 }}>
              {auditLoading ? 'Loading…' : 'No restore or import activity recorded yet.'}
            </div>
          ) : shownAudit.length === 0 ? (
            <div className="empty" style={{ padding: 20 }}>
              <p>No log entries match these filters.</p>
              <button className="btn small" onClick={resetAuditFilters}>Reset filters</button>
            </div>
          ) : (
            <div style={{ maxHeight: 320, overflowY: 'auto' }}>
              {shownAudit.map((entry, index) => (
                <div key={`${entry.atMs}-${index}`} className="row" style={{ padding: '8px 4px', minHeight: 0 }}>
                  <div className="row-text" style={{ flex: 1, minWidth: 0 }}>
                    <div className="row-title" style={{ fontSize: 12.5 }}>
                      {auditActionLabel(entry.action)}
                      {entry.source && (
                        <>
                          {' · '}
                          <span style={{ fontFamily: 'Consolas, monospace', fontSize: 12 }}>
                            {entry.source.split(/[\\/]/).pop()}
                          </span>
                        </>
                      )}
                    </div>
                    <div className="row-meta">
                      <span>{fmtDateTime(entry.atMs)}</span>
                      {entry.ok ? <span className="badge source">ok</span> : <span className="badge low">failed</span>}
                      {entry.encrypted && <span className="badge">encrypted</span>}
                      {entry.safetyBackup && (
                        <span title={entry.safetyBackup}>
                          safety: {entry.safetyBackup.split(/[\\/]/).pop()}
                        </span>
                      )}
                      {entry.message && entry.message !== 'completed' && <span>{entry.message}</span>}
                    </div>
                  </div>
                </div>
              ))}
            </div>
          )}
        </section>

        <section className="card">
          <div style={{ display: 'flex', alignItems: 'center', gap: 10, marginBottom: 8 }}>
            <h2 style={{ margin: 0 }}>Settings export &amp; import</h2>
            <div style={{ marginLeft: 'auto', display: 'flex', gap: 8, flexWrap: 'wrap' }}>
              <button
                className="btn small"
                disabled={settingsExportsLoading}
                onClick={() => void loadSettingsExports()}
              >
                {settingsExportsLoading ? 'Scanning…' : 'Refresh'}
              </button>
              <button
                className="btn small primary"
                disabled={settingsExporting}
                onClick={createSettingsExport}
              >
                {settingsExporting ? 'Exporting…' : 'Export settings'}
              </button>
            </div>
          </div>
          <div className="help" style={{ marginBottom: 10 }}>
            Exports the settings document to a timestamped JSON file in <code>exports/</code>. Importing shows
            exactly which keys change and sanitizes values before saving; the vault database and backups are untouched.
          </div>
          {settingsImportPreview && (
            <div
              className="form-row"
              style={{ alignItems: 'flex-start', background: 'var(--panel-2)', borderRadius: 8, padding: '10px 12px', marginBottom: 10 }}
            >
              <div style={{ minWidth: 0, flex: 1 }}>
                <div className="label">Preview: {settingsImportPreview.name}</div>
                {settingsImportPreview.changed.length === 0 ? (
                  <div className="help">No differences — the current settings already match this file.</div>
                ) : (
                  <div className="help">
                    {settingsImportPreview.changed.length} key{settingsImportPreview.changed.length === 1 ? '' : 's'} would change:
                    <div style={{ marginTop: 6, display: 'flex', flexDirection: 'column', gap: 4 }}>
                      {settingsImportPreview.changed.map((change) => (
                        <div key={change.key} style={{ fontSize: 11.5 }}>
                          <code>{change.key}</code>: {change.before} → {change.after}
                        </div>
                      ))}
                    </div>
                  </div>
                )}
              </div>
              <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap' }}>
                <button
                  className="btn small primary"
                  disabled={settingsApplying || settingsImportPreview.changed.length === 0}
                  onClick={() => applySettingsFile(settingsImportPreview)}
                >
                  {settingsApplying ? 'Applying…' : 'Apply changes'}
                </button>
                <button
                  className="btn small"
                  disabled={settingsApplying}
                  onClick={() => setSettingsImportPreview(null)}
                >
                  Cancel
                </button>
              </div>
            </div>
          )}
          {settingsExports.length === 0 && !settingsExportsLoading ? (
            <div className="muted" style={{ fontSize: 12 }}>
              No settings exports yet. Press “Export settings” to create one.
            </div>
          ) : (
            settingsExports.map((item) => (
              <div key={item.path} className="row" style={{ padding: '8px 4px', minHeight: 0 }}>
                <div className="row-text" style={{ flex: 1, minWidth: 0 }}>
                  <div className="row-title" style={{ fontFamily: 'Consolas, monospace', fontSize: 12 }} title={item.path}>
                    {item.name}
                  </div>
                  <div className="row-meta">
                    <span>{fmtDateTime(item.modifiedMs)}</span>
                    <span>{fmtBytes(item.sizeBytes)}</span>
                  </div>
                </div>
                <button
                  className="btn small"
                  title="Preview which settings keys would change"
                  onClick={() => previewSettingsFile(item)}
                >
                  Preview
                </button>
              </div>
            ))
          )}
        </section>
      </div>
    </div>
  );
}
