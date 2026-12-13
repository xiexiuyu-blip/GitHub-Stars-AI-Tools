import { useRef, type RefObject } from 'react';
import { saveLibrarySession, type LibrarySessionSnapshot } from '@/lib/library-session';
import { firstVisible, restoreAnchor } from './use-view-selection';

type Position = Pick<LibrarySessionSnapshot, 'scrollTop' | 'anchor'>;

function visiblePosition(list: HTMLElement): Position {
  return { scrollTop: list.scrollTop, anchor: firstVisible(list) };
}

/** 窄屏详情会隐藏列表。隐藏前保留实际位置，列表重新可见时才消费它。 */
export function useLibraryPosition(listRef: RefObject<HTMLElement | null>, initial: Position) {
  const { scrollTop, anchor } = initial;
  const pending = useRef<Position | null>(scrollTop || anchor ? { scrollTop, anchor } : null);

  function beforeHide() {
    const list = listRef.current;
    if (list?.clientHeight) pending.current = visiblePosition(list);
  }

  function reset() {
    pending.current = null;
    if (listRef.current) listRef.current.scrollTop = 0;
  }

  function track(snapshot: LibrarySessionSnapshot) {
    const list = listRef.current;
    if (!list) return;
    const saved = pending.current;
    if (saved && list.clientHeight) {
      list.scrollTop = saved.scrollTop;
      if (saved.anchor) restoreAnchor(list, saved.anchor);
      pending.current = null;
    }
    const position = () => pending.current ?? visiblePosition(list);
    saveLibrarySession(snapshot, position);
    return () => saveLibrarySession({ ...snapshot, ...position() });
  }

  return { beforeHide, reset, track };
}
