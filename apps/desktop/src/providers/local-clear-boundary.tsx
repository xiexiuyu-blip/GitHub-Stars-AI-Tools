import { createContext, type ReactNode, useContext, useEffect, useLayoutEffect, useRef, useState } from 'react';
import { CLEAR_LOCAL_DATA_DONE } from '@/lib/automation-view';
import { type ClearStatus, readClearStatus, reopenHint, submitClear } from '@/lib/local-clear';
import { Icon } from '@/components/ui/icon';

type View = ClearStatus | { phase: 'checking' | 'cache' };
type Attempt = (retire: () => void) => Promise<{ reason: unknown; uncertain: boolean } | null>;
const Context = createContext<Attempt | null>(null);

export function useLocalClear() {
  const confirm = useContext(Context);
  if (!confirm) throw new Error('无法读取本机清空状态。');
  return confirm;
}

// 只有已核实可用的进程才挂载设置、账号、自动任务和首次设置。拒绝期间保留整个工作区。
export function LocalClearBoundary({ children }: { children: ReactNode }) {
  const [view, setView] = useState<View>({ phase: 'checking' });
  const active = useRef(false);
  const checkOnly = useRef(false);
  const [busy, setBusy] = useState(false);

  function show(status: ClearStatus) {
    if (status.phase === 'complete') {
      try { localStorage.removeItem('fox-stars-lab-settings'); }
      catch { setView({ phase: 'cache' }); return; }
    }
    setView(status);
  }

  useEffect(() => {
    if (view.phase !== 'checking' && view.phase !== 'running') return;
    let stopped = false;
    let timer: ReturnType<typeof setTimeout>;
    async function check() {
      const status = await readClearStatus();
      if (stopped) return;
      if (status.phase === 'running') timer = setTimeout(check, 200);
      else show(view.phase === 'running' && status.phase === 'ready' ? { phase: 'unknown' } : status);
    }
    void check();
    return () => { stopped = true; clearTimeout(timer); };
  }, [view.phase]);

  const confirm: Attempt = async retire => {
    if (active.current) return null;
    active.current = true;
    try {
      const { status, reason } = checkOnly.current
        ? { status: await readClearStatus(), reason: null }
        : await submitClear();
      checkOnly.current = status.phase === 'unknown';
      if (status.phase === 'ready' || checkOnly.current) return { reason, uncertain: checkOnly.current };
      retire();
      show(status);
      return null;
    } finally { active.current = false; }
  };

  async function retry() {
    if (active.current) return;
    active.current = true;
    setBusy(true);
    try {
      if (view.phase === 'cache') show({phase:'complete'});
      else if (view.phase === 'pending') {
        const { status } = await submitClear();
        show(status.phase === 'ready' ? { phase:'unknown' } : status);
      } else setView({phase:'checking'});
    } finally {
      active.current = false;
      setBusy(false);
    }
  }

  if (view.phase === 'ready') return <Context.Provider value={confirm}>{children}</Context.Provider>;
  if (view.phase === 'checking') return <p role="status" className="p-6 text-on-surface">正在检查本机资料…</p>;
  return <ClearResult view={view} busy={busy} onRetry={() => void retry()} />;
}

function ClearResult({view, busy, onRetry}: {view: View; busy: boolean; onRetry: () => void}) {
  const heading = useRef<HTMLHeadingElement>(null);
  useLayoutEffect(() => { heading.current?.focus(); }, [view]);
  const done = view.phase === 'complete';
  const title = done ? '本机数据已清空' : view.phase === 'running' ? '正在清空本机数据'
    : view.phase === 'unknown' ? '暂时无法确认本机数据状态' : '资料库已清空，还有步骤未完成';
  return (
    <main className="flex h-dvh overflow-y-auto bg-background p-6 text-on-surface">
      <section className="m-auto w-full max-w-lg space-y-4 rounded-xl border border-outline-variant/40 bg-surface p-6 shadow-sm">
        <Icon name={done ? 'check_circle' : 'info'} size={32} className="text-primary" />
        <h1 ref={heading} tabIndex={-1} className="text-xl font-semibold outline-none">{title}</h1>
        {view.phase === 'running' && <p role="status">请等待操作完成。如果系统询问是否允许清除密钥，请先处理授权提示。</p>}
        {view.phase === 'pending' && <>
          {view.completed.length > 0 && <p>已清除的项目有{view.completed.join('、')}。</p>}
          <p role="alert">还需清理{view.remaining.join('、')}。请检查系统授权和本机文件夹的写入权限，再重试。</p>
        </>}
        {view.phase === 'cache' && <p role="alert">凭据和设置文件已清除，设置的临时副本还没清掉。请重试。</p>}
        {view.phase === 'unknown' && <p role="alert">暂时无法使用资料库，请重新核对。仍无法确认时，{reopenHint}</p>}
        {done && <>
          <p className="font-medium">{reopenHint}</p>
          <p className="text-sm leading-relaxed text-on-surface-variant">{CLEAR_LOCAL_DATA_DONE}</p>
        </>}
        {!done && view.phase !== 'running' && <button type="button" disabled={busy} onClick={onRetry}
          className="rounded-lg bg-primary px-4 py-2 text-on-primary disabled:opacity-60">
          {view.phase === 'unknown' ? '重新核对' : '只重试未完成的步骤'}
        </button>}
      </section>
    </main>
  );
}
