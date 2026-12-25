import { useCallback, useEffect, useRef, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { desktop } from '@/lib/desktop-platform';

type RestoreState = 'none' | 'pending' | 'unknown' | 'completed' | 'failed';
type BackupStatus = { restoreState: RestoreState; lastAutoAt: string | null; nextAutoAt: string };
export const RESTORE_WAITING = '已安排恢复，重新启动后才会生效。现在新增或修改的内容可能被备份覆盖。';
export const RESTORE_UNKNOWN = '无法确认恢复状态，请先检查备份。';
const NONE = '没有等待恢复的备份。';

export function useBackupStatus() {
  const [status, setStatus] = useState<BackupStatus | null>(null);
  const [state, setState] = useState<RestoreState | 'loading'>('loading');
  const [feedback, setFeedback] = useState('');
  const [busy, setBusy] = useState(false);
  const locked = useRef(false);
  const revision = useRef(0);
  const mounted = useRef(false);
  const refresh = useCallback(async (): Promise<RestoreState> => {
    const read = ++revision.current;
    try {
      const current = await invoke<BackupStatus>('get_backup_status');
      const next = ['none', 'pending', 'completed', 'failed'].includes(current?.restoreState)
        ? current.restoreState : 'unknown';
      if (mounted.current && read === revision.current) {
        setStatus(current);
        setState(next);
      }
      return next;
    } catch {
      if (mounted.current && read === revision.current) {
        setStatus(null);
        setState('unknown');
      }
      return 'unknown';
    }
  }, []);
  useEffect(() => {
    mounted.current = true;
    void refresh();
    const observe = () => { if (!document.hidden && !locked.current) void refresh(); };
    window.addEventListener('focus', observe);
    document.addEventListener('visibilitychange', observe);
    return () => {
      mounted.current = false;
      revision.current++;
      window.removeEventListener('focus', observe);
      document.removeEventListener('visibilitychange', observe);
    };
  }, [refresh]);

  async function restart() {
    if (locked.current || state !== 'pending') return;
    locked.current = true;
    revision.current++;
    setBusy(true);
    setFeedback('');
    try {
      await invoke('restart_for_pending_restore');
      // 收到的是重启提交回执；只有新进程可显示恢复成功。
    } catch (error) {
      const current = await refresh();
      if (!mounted.current) return;
      const reason = error instanceof Error ? error.message : String(error);
      if (reason === RESTORE_UNKNOWN) setState('unknown');
      else if (current === 'pending') {
        setFeedback('未能自动重启，恢复仍在等待。' + (desktop.platform === 'macos'
          ? '请按 ⌘Q 完全退出后重新打开。' : '请退出应用后重新打开。'));
      } else if (current === 'none') setFeedback(NONE);
      locked.current = false;
      setBusy(false);
    }
  }
  return { status, state, feedback, busy, restart, refresh,
    later: () => setFeedback(desktop.platform === 'macos' ? '请按 ⌘Q 完全退出后重新打开。' : '请退出应用后重新打开。'),
  };
}
