import { useLayoutEffect, useRef, useState } from 'react';
import { listen } from '@tauri-apps/api/event';
import { getItemProgress, getLibraryDetail, retryItemStep } from '@/lib/api';
import type { LibraryDetail } from '@/lib/contracts';
import { active, progressError, type ItemProgress, type ItemStep } from '@/lib/item-progress';
import { invalidateRepoReadmes } from './use-repo-readme';
import type { TaskProgressEvent } from '@/types';
import type { StarsRevision } from './use-stars-workspace';

type State = { data: ItemProgress | null; busy: ItemStep | null; message: string };
const initial: State = { data: null, busy: null, message: '' };

type QueryScope = { queryKey: string; onOtherItem?: (id: string) => void };

/** 只为可见详情读进度。其他 ID 仅交给当前查询按需核对成员，不把通知当作状态。 */
export function useItemProgress(account: string | null, detail: LibraryDetail | null, revision: StarsRevision | null,
  apply: (value: LibraryDetail) => void, scope?: QueryScope) {
  const id = detail?.id;
  const onOtherItem = scope?.onOtherItem;
  const readmes = useRef(new Map<string, string | null>());
  const latest = useRef({ detail, apply });
  const [state, set] = useState<State>(initial);
  const actions = useRef<{ refresh: () => void; retry: (p: ItemProgress, key: ItemStep) => void } | null>(null);
  useLayoutEffect(() => { latest.current = { detail, apply }; });

  useLayoutEffect(() => {
    set(initial);
    if (!account) return;
    let disposed = false;
    if (!id) {
      if (!onOtherItem) return;
      const unlisten = listen<string>('item-progress-changed', ({ payload }) => {
        if (!disposed) onOtherItem(payload);
      }).catch(() => undefined);
      return () => {
        disposed = true;
        void unlisten.then(stop => stop?.()).catch(() => {});
      };
    }
    let hinted = 0;
    let handled = 0;
    let seq = 0;
    let busy: ItemStep | null = null;
    let snapshot: ItemProgress | null = null;
    let seen: ItemProgress | null = null;
    let pendingDetail = false;
    let timer: number | undefined;
    const current = (ticket: number) => !disposed && ticket === seq;
    const refresh = async (message = '') => {
      if (disposed) return;
      const ticket = ++seq;
      const covers = hinted;
      try {
        const p = await getItemProgress(account, id);
        if (!current(ticket)) return;
        if (p.accountId !== account || p.repoId !== id) throw Error('账号已切换');
        const prev = snapshot;
        snapshot = seen = p;
        set({ data: p, busy, message });
        if (readmes.current.has(id) && readmes.current.get(id) !== p.readmeHash) invalidateRepoReadmes(id);
        readmes.current.set(id, p.readmeHash);
        pendingDetail ||= p.hasCard !== latest.current.detail?.hasCard || !!prev && (
          p.classify.state !== prev.classify.state || p.cardStamp !== prev.cardStamp || p.readmeHash !== prev.readmeHash);
        if (pendingDetail) {
          const fresh = await getLibraryDetail(id);
          if (!current(ticket) || fresh.id !== id) return;
          pendingDetail = false;
          latest.current.apply(fresh);
        }
        handled = covers;
      } catch (error) {
        if (!current(ticket)) return;
        seen = null;
        set({ data: null, busy, message: progressError(error) });
      }
    };
    const retry = async (p: ItemProgress, key: ItemStep) => {
      if (disposed || busy || p !== seen || !p[key].retryable) return;
      busy = key;
      set({data:p, busy, message:''});
      let message = '';
      try {
        await retryItemStep(account, id, key, p.version);
        if (disposed && key === 'readme') invalidateRepoReadmes(id);
      } catch (error) { message = progressError(error); }
      seen = null;
      busy = null;
      if (!disposed) void refresh(message);
    };
    actions.current = { refresh, retry };
    const schedule = () => {
      if (disposed || document.hidden) return;
      window.clearTimeout(timer);
      timer = window.setTimeout(() => void refresh(), 60);
    };
    const unlisten = listen<string>('item-progress-changed', event => {
      if (disposed) return;
      if (event.payload !== id) { onOtherItem?.(event.payload); return; }
      hinted++;
      schedule();
    }).catch(() => undefined);
    const finish = listen<TaskProgressEvent>('task-progress', ({payload}) => {
      if (['sync-stars', 'readme-follow', 'fetch-readmes', 'fetch-repository-readme'].includes(payload.taskId)
        && ['succeeded', 'partial', 'failed'].includes(payload.status)) schedule();
    }).catch(() => undefined);
    window.addEventListener('focus', schedule);
    document.addEventListener('visibilitychange', schedule);
    void refresh();
    // 只在进入详情后补读两次，处理订阅建立前已提交或事件漏到的任务。
    const checks = [1500, 7000].map(ms => window.setTimeout(() => {
      if (!document.hidden && seen && active(seen)) void refresh();
    }, ms));
    return () => {
      disposed = true;
      actions.current = null;
      // 同筛选改选时，尚未核实的通知仍属于这份列表。切号/换筛选则原观察器已作废。
      if (hinted !== handled) onOtherItem?.(id);
      window.clearTimeout(timer);
      checks.forEach(window.clearTimeout);
      void finish.then(stop => stop?.()).catch(() => {});
      void unlisten.then(stop => stop?.()).catch(() => {});
      window.removeEventListener('focus', schedule);
      document.removeEventListener('visibilitychange', schedule);
    };
  }, [account, id, scope?.queryKey, onOtherItem]);
  const previous = useRef(revision);
  useLayoutEffect(() => {
    if (previous.current !== revision) actions.current?.refresh();
    previous.current = revision;
  }, [revision]);

  if (!id) return undefined;
  if (!account) return { ...initial, message: '请连接 GitHub 账号后查看进度', refresh: undefined, retry: () => {} };
  return { ...state, refresh: () => actions.current?.refresh(), retry: (key: ItemStep) => {
    if (state.data) actions.current?.retry(state.data, key);
  } };
}
export type ItemProgressView = NonNullable<ReturnType<typeof useItemProgress>>;
