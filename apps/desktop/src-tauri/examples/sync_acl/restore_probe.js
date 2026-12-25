window.addEventListener('DOMContentLoaded', async () => {
  const invoke = window.__TAURI_INTERNALS__.invoke;
  try {
    const [backup] = await invoke('list_backups');
    await invoke('request_restore_backup', {fileName:backup.fileName});
    const status = await invoke('get_backup_status');
    if (status.restoreState !== 'pending' || status.lastRestore !== null) throw new Error('待恢复状态不匹配');
    if (window.MANUAL) await invoke('plugin:event|emit', {event:'restore-fixture-exit'});
    else await invoke('restart_for_pending_restore');
  } catch (error) {
    await invoke('plugin:event|emit', {event:'restore-fixture-error',payload:String(error)});
  }
});
