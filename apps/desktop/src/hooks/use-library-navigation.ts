import { useEffect, useState } from 'react';
import { useLibraryReading } from './use-library-reading';
import type { LibraryPreset } from '@/lib/library-filters';
import { captureLibrarySession, initialView, loadLibrarySession, searchEntry, type LibraryEntry } from '@/lib/library-session';

/** 同名搜索也是一次新导航。切换连接后，原请求和返回位置都不能带入新会话。 */
export function useLibraryNavigation(revision: number, accountId: number | undefined, active: boolean, show: () => void) {
  const reading = useLibraryReading(revision, accountId);
  const [request, setRequest] = useState<{ sequence: number; entry?: LibraryEntry }>({ sequence: 0 });
  const view = request.entry?.view;
  const entry = view?.revision === revision && view.accountId === accountId ? request.entry : undefined;
  const saved = () => loadLibrarySession(false, accountId, revision);
  const fresh = () => initialView(accountId, revision);

  useEffect(() => {
    if (!active && request.entry) setRequest({ sequence: request.sequence });
  }, [active, request]);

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
    openPreset(preset?: LibraryPreset) {
      const view = preset ? initialView(accountId, revision, preset) : saved() ?? fresh();
      open({ view, targetId: view.targetId, origin: view.origin });
    },
    returnToList: origin ? () => open({ view: origin }) : undefined,
  };
}
