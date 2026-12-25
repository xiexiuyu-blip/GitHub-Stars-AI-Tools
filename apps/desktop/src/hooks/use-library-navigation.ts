import { useLayoutEffect, useRef, useState } from 'react';
import { useLibraryReading } from './use-library-reading';
import type { LibraryPreset } from '@/lib/library-filters';
import { saveLibrarySession, captureLibrarySession, inboxLibraryEntry, initialView, loadLibrarySession, searchEntry, type LibraryEntry } from '@/lib/library-session';

/** 同名搜索也是一次新导航。切换连接后，原请求和返回位置都不能带入新会话。 */
export function useLibraryNavigation(revision: number, accountId: number | undefined, active: boolean, show: () => void, showInbox: () => void) {
  // 连接代次变化即清除旧账号的选区、标签和滚动位置，即使此时不在资料库。
  useLayoutEffect(() => () => saveLibrarySession(null), [revision, accountId]);
  const reading = useLibraryReading(revision, accountId);
  const [request, setRequest] = useState<{ sequence: number; entry?: LibraryEntry }>({ sequence: 0 });
  const view = request.entry?.view;
  const entry = view?.revision === revision && view.accountId === accountId ? request.entry : undefined;
  const saved = () => loadLibrarySession(false, accountId, revision);
  const fresh = () => initialView(accountId, revision);

  const trigger = useRef<{ node: HTMLElement | null; itemId?: string; returning: boolean } | null>(null);
  useLayoutEffect(() => {
    if (active) return;
    const previous = trigger.current;
    if (entry?.fromInbox && previous?.returning) {
      const id = previous.itemId && CSS.escape(previous.itemId);
      const control = previous.node?.isConnected ? previous.node : id
        ? document.querySelector<HTMLElement>(`[data-inbox-detail-id="${id}"]`) ?? document.querySelector<HTMLElement>(`[data-inbox-item-id="${id}"]`)
        : null;
      control?.focus({ preventScroll: true });
      control?.scrollIntoView({ block: 'nearest', inline: 'nearest' });
    }
    trigger.current = null;
    if (request.entry) setRequest({ sequence: request.sequence });
  }, [active, request, entry]);

  function open(next: LibraryEntry) {
    setRequest((last) => ({ sequence: last.sequence + 1, entry: next }));
    show();
  }

  const snapshot = saved();
  const origin = entry ? entry.origin : snapshot?.origin;
  return {
    reading,
    key: `${revision}-${accountId}-${request.sequence}`,
    entry: entry ?? { view: snapshot ?? fresh(), targetId: snapshot?.targetId, origin },
    search(keyword: string, id?: string) {
      const current = active || id ? captureLibrarySession(accountId, revision) ?? fresh() : fresh();
      open(searchEntry(current, keyword, id, origin ?? current.origin));
    },
    viewingInbox: active && Boolean(entry?.fromInbox),
    openInboxRepository(repositoryId: string, itemId?: string) {
      if (accountId == null || !repositoryId) return;
      const focused = document.activeElement;
      const node = focused instanceof HTMLElement && focused.hasAttribute('data-inbox-detail-id') ? focused : null;
      trigger.current = { node, itemId: itemId ?? node?.dataset.inboxDetailId, returning: false };
      open(inboxLibraryEntry(accountId, revision, repositoryId));
    },
    returnToInbox: entry?.fromInbox ? () => {
      if (trigger.current) trigger.current.returning = true;
      showInbox();
    } : undefined,
    openPreset(preset?: LibraryPreset) {
      const view = preset ? initialView(accountId, revision, preset) : saved() ?? fresh();
      open({ view, targetId: view.targetId, origin: view.origin });
    },
    returnToList: origin ? () => open({ view: origin }) : undefined,
  };
}
