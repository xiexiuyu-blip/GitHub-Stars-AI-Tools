import { useLayoutEffect, useRef, useState } from 'react';
import { CLEAR_LOCAL_DATA_WARNING } from '@/lib/automation-view';
import { refusal, reopenHint } from '@/lib/local-clear';
import { useLocalClear } from '@/providers/local-clear-boundary';
import { useAppSettings } from '@/providers/settings-provider';
import { useWorkspace } from '@/providers/workspace-provider';

export function ClearLocalDialog({ navigate }: { navigate: (tab: 'backup' | 'organize') => void }) {
  const confirm = useLocalClear();
  const workspace = useWorkspace();
  const settings = useAppSettings();
  const dialog = useRef<HTMLDialogElement>(null);
  const cancel = useRef<HTMLButtonElement>(null);
  const action = useRef<HTMLButtonElement>(null);
  const locked = useRef(false);
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<ReturnType<typeof refusal> | null>(null);
  const [uncertain, setUncertain] = useState(false);
  const tab = failure?.tab;

  useLayoutEffect(() => {
    const modal = dialog.current!;
    modal.showModal();
    cancel.current?.focus();
    return () => modal.close();
  }, []);
  useLayoutEffect(() => {
    if (!busy && failure) action.current?.focus();
  }, [busy, failure]);

  function close() {
    if (!locked.current && !uncertain) workspace.setClearDialogOpen(false);
  }

  async function submit() {
    if (locked.current) return;
    locked.current = true;
    setBusy(true);
    const result = await confirm(() => {
      settings.stopSettingsWrites();
      workspace.discardClearedSession();
    });
    if (!result) return;
    const problem = result.uncertain
      ? { tab: null, message: '暂时无法确认清空进度。请先重新核对，不会重复清空。' } as const
      : refusal(result.reason);
    setUncertain(result.uncertain);
    setFailure(problem);
    if (!result.uncertain) workspace.recordClearRefusal(problem.message);
    locked.current = false;
    setBusy(false);
  }

  return (
    <dialog ref={dialog} aria-labelledby="clear-local-data-title" aria-describedby="clear-local-data-message"
      onCancel={event => { event.preventDefault(); close(); }}
      onKeyDown={event => event.stopPropagation()}
      className="m-auto max-h-[90dvh] w-[min(30rem,92vw)] overflow-y-auto rounded-xl border border-error/25 bg-surface p-5 text-on-surface shadow-xl backdrop:bg-black/45">
      <h2 id="clear-local-data-title" className="text-lg font-semibold">确认清空本机数据</h2>
      <div className="mt-3 space-y-2 text-sm leading-relaxed text-on-surface-variant" id="clear-local-data-message">
        <p>{CLEAR_LOCAL_DATA_WARNING}</p>
        <p>完成后，{reopenHint}</p>
        {failure && <p role="alert" className="rounded-lg bg-error/10 p-3 text-error">{failure.message}</p>}
      </div>
      <div className="mt-5 flex flex-wrap justify-end gap-2 text-sm font-medium">
        <button ref={cancel} type="button" onClick={close} disabled={busy || uncertain}
          className="rounded-lg border border-outline-variant/50 px-4 py-2 disabled:opacity-60">取消</button>
        {tab && <button ref={action} type="button" onClick={() => { close(); navigate(tab); }} disabled={busy}
          className="rounded-lg bg-primary px-4 py-2 text-on-primary">{tab === 'backup' ? '查看备份、恢复与导出' : '查看额度与自动整理'}</button>}
        <button ref={tab ? undefined : action} type="button" onClick={() => void submit()} disabled={busy}
          className={tab && failure
            ? 'rounded-lg border border-error/40 bg-card px-4 py-2 text-error disabled:opacity-60'
            : 'rounded-lg bg-error px-4 py-2 text-on-error disabled:opacity-60'}>
          {busy ? '正在核对' : uncertain ? '重新核对' : failure ? '重试清空' : '确认清空'}
        </button>
      </div>
    </dialog>
  );
}
