import { useCallback, useLayoutEffect, useRef, useState, useSyncExternalStore, type RefObject } from 'react';
import { describeInvokeError, listInbox } from '@/lib/api';
import type { InboxItem, InboxPage } from '@/lib/contracts';
import {
  appendInboxItems, fetchInboxWindow, hasUnfetched, removeInboxItem, type InboxFilter,
} from '@/lib/capture-view';
import type { InboxReceipt, InboxStatusSession } from '@/lib/inbox-status-session';
import { repositoryError, repositoryView, type RepositoryOperation, type RepositoryReceipt } from '@/lib/inbox-repository-action';
import { useToast } from '@/components/kit';
import { inboxFeedback, isInboxFeedbackVisible } from '@/lib/inbox-feedback';

const INBOX_PAGE_SIZE = 100;

export function useInboxWindow(
  runFetchRef: RefObject<() => Promise<void>>, session: InboxStatusSession, viewportRef: RefObject<HTMLElement | null>,
  onOpenRepository?: (repositoryId: string, itemId: string) => void,
) {
  const toast = useToast();
  const { writes } = session;
  const mountedRef = useRef(true);
  const loadingMoreRef = useRef(false);
  const dismissFeedback = useRef<(() => void) | undefined>(undefined);
  const [filter, renderFilter] = useState<InboxFilter>('pending');
  const receipts = useSyncExternalStore(session.watchReceipts, session.getReceipts, session.getReceipts);
  const listOwner = useRef(session);
  const [repositoryReadError, setRepositoryReadError] = useState(false);
  const [inbox, renderInbox] = useState<InboxPage | null>(null);
  const [inboxPhase, setInboxPhase] = useState<'loading' | 'ready' | 'error'>('loading');
  const [inboxError, setInboxError] = useState<string | null>(null);
  const [loadingMore, setLoadingMore] = useState(false);
  const [reloadKey, setReloadKey] = useState(0);
  const [busyId, setBusyId] = useState<string | null>(null);
  const inboxGen = useRef(0);
  const retryGen = useRef<number | null>(null);
  const firstPending = useRef(true);
  const countsGen = useRef(0);
  // 撤销读回前页面还少一行。期间再次归档，按待恢复的窗口减一。
  const restoreSize = useRef(0);
  const busyRef = useRef<string | null>(null);
  const filterRef = useRef(filter);
  const openRepositoryRef = useRef(onOpenRepository);
  openRepositoryRef.current = onOpenRepository;
  function clearRepositoryFeedback() {
    dismissFeedback.current?.();
    dismissFeedback.current = undefined;
  }
  function setFilter(next: InboxFilter) {
    // 回执入口只在发起操作的页签有效。归档撤销由会话独立保留。
    if (next !== filterRef.current) clearRepositoryFeedback();
    filterRef.current = next;
    renderFilter(next);
  }
  const inboxRef = useRef(inbox);
  // 状态回执可能在下一帧前唤醒排队的翻页，先同步更新可读快照。
  function setInbox(next: InboxPage | ((page: InboxPage | null) => InboxPage | null)) {
    const page = typeof next === 'function' ? next(inboxRef.current) : next;
    inboxRef.current = page;
    renderInbox(page);
  }

  useLayoutEffect(() => {
    mountedRef.current = true;
    const unsubscribe = session.subscribe(receive);
    return () => {
      mountedRef.current = false;
      clearRepositoryFeedback();
      unsubscribe();
    };
  }, [session]);

  useLayoutEffect(() => {
    inboxGen.current++;
    firstPending.current = true;
    restoreSize.current = 0;
    setInboxPhase('loading');
    setInboxError(null);
    setLoadingMore(false);
    loadingMoreRef.current = false;
    setRepositoryReadError(false);
    const sameOwner = listOwner.current === session;
    listOwner.current = session;
    setInbox((current) => (sameOwner && current ? { ...current, items: [], totalCount: 0 } : null));
    // 首屏和撤销后的回读可能发生在同一页签，必须共用读取序号和完成加载的逻辑。
    if (session.accountId) void refreshSilently();
  }, [filter, reloadKey, session]);

  /** 不清空列表地按当前已加载范围分段重读，保留翻页位置且不因单次 200 条上限截断。 */
  async function refreshSilently(minCount = 0, recoverFirst = false): Promise<'applied' | 'stale' | 'error'> {
    const status = filterRef.current;
    const gen = inboxGen.current;
    const ticket = ++countsGen.current;
    const size = Math.max(INBOX_PAGE_SIZE, minCount, restoreSize.current, inboxRef.current?.items.length ?? 0);
    let retryFirst = recoverFirst && firstPending.current;
    // 写回执接管首屏后，自动补读和手动重试都只对账，不再启动首屏的原文抓取。
    if (retryFirst) firstPending.current = false;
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
        const first = firstPending.current && !session.repositoryWindowDirty;
        session.observeRows(page.items);
        setInbox(page);
        setRepositoryReadError(false);
        firstPending.current = false;
        setInboxError(null);
        setInboxPhase('ready');
        if (first && hasUnfetched(page.items)) void runFetchRef.current();
        return 'applied';
      } catch (reason: unknown) {
        if (!valid()) continue;
        // 撤销接管尚未完成的首屏时，保留一次自动补读；失败后重试同一窗口，不再写入。
        if (retryFirst) { retryFirst = false; continue; }
        if (firstPending.current || minCount || restoreSize.current) {
          restoreSize.current = size;
          setInboxPhase('error');
          const repositoryRetry = session.repositoryWindowDirty;
          setRepositoryReadError(repositoryRetry);
          setInboxError(repositoryRetry
            ? (session.lastRepositoryOutcome?.view.state === 'imported' ? '已进资料库，收集箱还没刷新。' : '收集箱还没刷新。') +
              repositoryError(reason, '没有读到本机记录，请重试刷新。')
            : describeInvokeError(reason));
        }
        return 'error';
      }
    }
    return 'stale';
  }

  async function retryRead() {
    const gen = inboxGen.current;
    if (retryGen.current === gen) return;
    retryGen.current = gen;
    setInboxPhase('loading');
    try {
      await refreshSilently();
    } finally {
      if (retryGen.current === gen) retryGen.current = null;
    }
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
    const before = session.repositoryRevision;
    const current = () => mountedRef.current && gen === inboxGen.current && status === filterRef.current;
    loadingMoreRef.current = true;
    setLoadingMore(true);
    try {
      await writes.settled();
      const first = inboxRef.current;
      if (!current() || !first || before !== session.repositoryRevision || session.repositoryWindowDirty || first.items.length >= first.totalCount) return;
      const offset = first.items.length;
      const revision = writes.revision;
      const ticket = countsGen.current;
      const page = await listInbox(status, INBOX_PAGE_SIZE, offset);
      await writes.settled();
      // 单仓回执已接管当前窗口。旧追加页不能抹掉失败提示，也不能替用户发起重试。
      if (!current() || before !== session.repositoryRevision) return;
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
          session.observeRows(page.items);
          setInbox(merged);
          return;
        }
      }

      // 起点、写入版本或刷新范围已变化。丢弃整页（含计数），按现在的窗口补齐一次。
      const target = latest.items.length + INBOX_PAGE_SIZE;
      while (current()) {
        await writes.settled();
        if (!current() || await refreshSilently(target) !== 'stale') return;
      }
    } catch (reason: unknown) {
      if (current() && before === session.repositoryRevision) toast.show({ tone: 'error', title: describeInvokeError(reason) });
    } finally {
      if (current()) {
        loadingMoreRef.current = false;
        setLoadingMore(false);
      }
    }
  }

  // 以回执时的窗口为准。先收回不再属于本列表的行及按钮，再放行异步重读。
  function receive(receipt: InboxReceipt) {
    const page = inboxRef.current;
    const size = Math.max(restoreSize.current, page?.items.length ?? 0);
    if ('repository' in receipt) {
      const result = receipt.repository;
      if (result.filter === filterRef.current && !isInboxFeedbackVisible(viewportRef.current, result)) {
        clearRepositoryFeedback();
        const { title, repositoryId } = inboxFeedback(result);
        dismissFeedback.current = toast.show({ title, sub: result.view.fullName,
          tone: repositoryId ? 'success' : result.rejected || result.view.state === 'failed' ? 'error' : 'warning',
          actions: repositoryId && openRepositoryRef.current
            ? [{ label: '查看资料库', onClick: () => openRepositoryInFilter(repositoryId, result.id, result.filter) }] : undefined });
      }
      firstPending.current = false;
      restoreSize.current = Math.max(INBOX_PAGE_SIZE, size);
      void refreshSilently(restoreSize.current);
      return;
    }
    const { id, status, undo } = receipt;
    const row = page?.items.find(entry => entry.id === id);
    const removed = row && row.status !== status;
    if (page && removed) setInbox(removeInboxItem(page, id, row.status, status));
    if (removed && !undo && !firstPending.current && !restoreSize.current) {
      void refreshCountsSilently();
    } else {
      restoreSize.current = Math.max(INBOX_PAGE_SIZE, size + (removed ? -1 : undo ? 1 : 0));
      void refreshSilently(restoreSize.current, true);
    }
  }

  async function archive(item: InboxItem, onSaved: () => void) {
    if (!mountedRef.current || busyRef.current || writes.isWriting(item.id)) return;
    if (filter !== filterRef.current || !inboxRef.current?.items.includes(item)) return;
    const gen = inboxGen.current;
    busyRef.current = item.id;
    setBusyId(item.id);
    try {
      const saved = await session.change(item);
      if (saved && mountedRef.current && gen === inboxGen.current) onSaved();
    } finally {
      busyRef.current = null;
      if (mountedRef.current) setBusyId(null);
    }
  }

  const performRepository = useCallback((item: InboxItem, operation: RepositoryOperation, expected?: RepositoryReceipt) => {
    if (!mountedRef.current || filter !== filterRef.current || !inboxRef.current?.items.includes(item) ||
        expected !== session.getReceipts().get(item.id)) return;
    void session.repository(item, operation, filter, expected);
  }, [session, filter]);

  function openRepositoryInFilter(repositoryId: string, itemId: string, filter: InboxFilter) {
    if (!mountedRef.current || !session.connected || !session.accountId || filter !== filterRef.current) return;
    const row = inboxRef.current?.items.find(item => item.id === itemId);
    const receipt = session.getReceipts().get(itemId);
    const view = row ? repositoryView(row, receipt) : receipt?.filter === filter ? receipt.view : null;
    if (repositoryId && repositoryId === view?.repositoryId) openRepositoryRef.current?.(repositoryId, itemId);
  }

  const openRepository = useCallback((repositoryId: string, itemId: string) =>
    openRepositoryInFilter(repositoryId, itemId, filter), [session, filter]);

  function retryRepositoryRead() {
    firstPending.current = false;
    restoreSize.current = Math.max(INBOX_PAGE_SIZE, restoreSize.current, inboxRef.current?.items.length ?? 0);
    void retryRead();
  }

  return {
    receipts, performRepository, openRepository, repositoryReadError, retryRepositoryRead,
    filter, setFilter, inbox, inboxPhase, inboxError, setInbox, setReloadKey,
    loadingMore, busyId, loadMore, archive, refreshSilently, retryRead,
  };
}
