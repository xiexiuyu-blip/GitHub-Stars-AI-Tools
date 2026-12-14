import { useEffect, useRef, useState, type RefObject } from 'react';
import { describeInvokeError, listInbox, setInboxStatus } from '@/lib/api';
import type { InboxItem, InboxPage } from '@/lib/contracts';
import {
  appendInboxItems, archiveAction, fetchInboxWindow, hasUnfetched,
  inboxHeading, removeInboxItem, undoTarget, type InboxFilter,
} from '@/lib/capture-view';
import { InboxWrites } from '@/lib/inbox-window';
import { useToast } from '@/components/kit';

const INBOX_PAGE_SIZE = 100;

export function useInboxWindow(runFetchRef: RefObject<() => Promise<void>>) {
  const toast = useToast();
  const [writes] = useState(() => new InboxWrites());
  const mountedRef = useRef(true);
  const loadingMoreRef = useRef(false);
  const [filter, setFilter] = useState<InboxFilter>('pending');
  const [inbox, renderInbox] = useState<InboxPage | null>(null);
  const [inboxPhase, setInboxPhase] = useState<'loading' | 'ready' | 'error'>('loading');
  const [inboxError, setInboxError] = useState<string | null>(null);
  const [loadingMore, setLoadingMore] = useState(false);
  const [reloadKey, setReloadKey] = useState(0);
  const [busyId, setBusyId] = useState<string | null>(null);
  const inboxGen = useRef(0);
  const firstPending = useRef(true);
  const countsGen = useRef(0);
  // 撤销读回前页面还少一行。期间再次归档，按待恢复的窗口减一。
  const restoreSize = useRef(0);
  const busyRef = useRef<string | null>(null);
  const filterRef = useRef(filter);
  filterRef.current = filter;
  const inboxRef = useRef(inbox);
  // 状态回执可能在下一帧前唤醒排队的翻页，先同步更新可读快照。
  function setInbox(next: InboxPage | ((page: InboxPage | null) => InboxPage | null)) {
    const page = typeof next === 'function' ? next(inboxRef.current) : next;
    inboxRef.current = page;
    renderInbox(page);
  }

  useEffect(() => {
    mountedRef.current = true;
    return () => { mountedRef.current = false; };
  }, []);
  useEffect(() => {
    inboxGen.current++;
    firstPending.current = true;
    restoreSize.current = 0;
    setInboxPhase('loading');
    setInboxError(null);
    setLoadingMore(false);
    loadingMoreRef.current = false;
    setInbox((current) => (current ? { ...current, items: [], totalCount: 0 } : current));
    // 首屏和撤销后的回读可能发生在同一页签，必须共用读取序号和完成加载的逻辑。
    void refreshSilently();
  }, [filter, reloadKey]);

  /** 不清空列表地按当前已加载范围分段重读，保留翻页位置且不因单次 200 条上限截断。 */
  async function refreshSilently(minCount = 0): Promise<'applied' | 'stale' | 'error'> {
    const status = filterRef.current;
    const gen = inboxGen.current;
    const ticket = ++countsGen.current;
    const size = Math.max(INBOX_PAGE_SIZE, minCount, restoreSize.current, inboxRef.current?.items.length ?? 0);
    const isCurrent = () =>
      mountedRef.current
      && gen === inboxGen.current
      && ticket === countsGen.current
      && status === filterRef.current;
    while (isCurrent()) {
      await writes.settled();
      if (!isCurrent()) break;
      const revision = writes.revision;
      const valid = () => isCurrent() && revision === writes.revision;
      try {
        const page = await fetchInboxWindow((limit, offset) => listInbox(status, limit, offset), size, valid);
        // 成功的写入将发起新读取。写入失败时无人接手，仍由本次请求补读。
        if (!page || !valid()) continue;
        restoreSize.current = 0;
        setInbox(page);
        const first = firstPending.current;
        firstPending.current = false;
        setInboxError(null);
        setInboxPhase('ready');
        if (first && hasUnfetched(page.items)) void runFetchRef.current();
        return 'applied';
      } catch (reason: unknown) {
        if (!valid()) continue;
        if (firstPending.current) {
          firstPending.current = false;
          setInboxPhase('error');
          setInboxError(describeInvokeError(reason));
        }
        return 'error';
      }
    }
    return 'stale';
  }

  /** 仅同步后端计数与总数，按序号丢弃过期响应，不替换已加载的列表页。 */
  async function refreshCountsSilently() {
    const status = filterRef.current;
    const gen = inboxGen.current;
    const ticket = ++countsGen.current;
    try {
      const page = await listInbox(status, 1, 0);
      if (
        !mountedRef.current
        || gen !== inboxGen.current
        || ticket !== countsGen.current
        || status !== filterRef.current
      ) return;
      setInbox((current) => (current ? { ...current, totalCount: page.totalCount, counts: page.counts } : current));
    } catch {
      // 静默对账失败不打扰；本地乐观计数已按复合口径更新
    }
  }

  async function loadMore() {
    if (loadingMoreRef.current) return;
    const gen = inboxGen.current;
    const status = filterRef.current;
    const current = () => mountedRef.current && gen === inboxGen.current && status === filterRef.current;
    loadingMoreRef.current = true;
    setLoadingMore(true);
    try {
      await writes.settled();
      const first = inboxRef.current;
      if (!current() || !first || first.items.length >= first.totalCount) return;
      const offset = first.items.length;
      const revision = writes.revision;
      const ticket = countsGen.current;
      const page = await listInbox(status, INBOX_PAGE_SIZE, offset);
      await writes.settled();
      if (!current()) return;
      const latest = inboxRef.current;
      if (!latest) return;
      if (ticket === countsGen.current && writes.canAppend(
        revision, offset, latest.items.length, restoreSize.current > 0,
      )) {
        const merged = appendInboxItems(latest, page);
        // 返回的是完整下一段才允许追加。重复页或空洞不能沿用原起点。
        if (merged.items.length === offset + page.items.length &&
            merged.items.length === Math.min(offset + INBOX_PAGE_SIZE, page.totalCount)) {
          countsGen.current++;
          setInbox(merged);
          return;
        }
      }

      // 起点、写入版本或刷新范围已变化。丢弃整页（含计数），按现在的窗口补齐一次。
      // 若重读中又有更新，只跟随更新后的窗口，不叠加第二次翻页。
      const target = latest.items.length + INBOX_PAGE_SIZE;
      while (current()) {
        await writes.settled();
        if (!current()) return;
        const result = await refreshSilently(target);
        if (result === 'applied') return;
        if (result === 'error') {
          if (current()) setReloadKey(key => key + 1);
          return;
        }
      }
    } catch (reason: unknown) {
      if (current()) toast.show({ title: describeInvokeError(reason) });
    } finally {
      if (current()) {
        loadingMoreRef.current = false;
        setLoadingMore(false);
      }
    }
  }

  async function archive(item: InboxItem, onSaved: () => void) {
    if (busyRef.current || writes.isWriting(item.id)) return;
    if (!inboxRef.current?.items.some(row => row.id === item.id && row.status === item.status)) return;
    const action = archiveAction(item.status);
    const gen = inboxGen.current;
    const finish = writes.begin(item.id);
    const itemName = inboxHeading(item.title, item.normalizedUrl);
    busyRef.current = item.id;
    setBusyId(item.id);
    try {
      await setInboxStatus(item.id, action.target);
      if (!mountedRef.current || gen !== inboxGen.current) return;
      setInbox((current) => (current ? removeInboxItem(current, item.id, item.status, action.target) : current));
      if (restoreSize.current) {
        restoreSize.current--;
        void refreshSilently(restoreSize.current);
      } else {
        void refreshCountsSilently();
      }
      onSaved();
      const back = undoTarget(item.status);
      if (action.target === 'archived' && back) {
        toast.show({
          title: '已归档',
          sub: itemName,
          actions: [{ label: '撤销', onClick: () => { void undoStatus(item.id, back); } }],
        });
      } else if (action.target === 'archived') {
        toast.show({ title: '已归档', sub: itemName });
      } else {
        toast.show({
          title: '已恢复',
          sub: itemName,
          actions: [{ label: '撤销', onClick: () => { void undoStatus(item.id, 'archived'); } }],
        });
      }
    } catch (reason: unknown) {
      toast.show({ title: describeInvokeError(reason) });
    } finally {
      finish();
      busyRef.current = null;
      setBusyId(null);
    }
  }

  async function undoStatus(id: string, status: 'pending' | 'ready' | 'archived') {
    const targetCount = Math.max(INBOX_PAGE_SIZE, Math.max(restoreSize.current, inboxRef.current?.items.length ?? 0) + 1);
    const gen = inboxGen.current;
    const activeFilter = filterRef.current;
    const finish = writes.begin(id);
    try {
      try {
        await setInboxStatus(id, status);
      } finally {
        finish();
      }
      if (!mountedRef.current || gen !== inboxGen.current || activeFilter !== filterRef.current) return;
      // 跨页签时，撤销可能让当前行退出列表。不要等慢查询回来后才移除失效的操作。
      const row = inboxRef.current?.items.find(item => item.id === id);
      if (row && row.status !== status) {
        setInbox(current => current ? removeInboxItem(current, id, row.status, status) : null);
      }
      restoreSize.current = targetCount;
      const outcome = await refreshSilently(targetCount);
      if (outcome === 'error' && mountedRef.current && gen === inboxGen.current && activeFilter === filterRef.current) {
        restoreSize.current = 0;
        setReloadKey((key) => key + 1);
      }
    } catch (reason: unknown) {
      toast.show({ title: describeInvokeError(reason) });
    }
  }

  return {
    filter, setFilter, inbox, inboxPhase, inboxError, setInbox, setReloadKey,
    loadingMore, busyId, loadMore, archive, refreshSilently,
  };
}
