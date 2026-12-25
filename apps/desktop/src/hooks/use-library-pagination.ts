import { useCallback, useRef, useState } from 'react';
import { listLibraryView } from '@/lib/api';
import type { LibraryCounts, LibraryDetail, LibraryItem, ReadingGroup } from '@/lib/contracts';
import { applyOptimisticReading, nextPageOffset, toFilters, type LibraryUiState } from '@/lib/library-filters';
import { LIBRARY_PAGE_SIZE, readLibraryPage } from '@/lib/library-range';

type Page = {
  owner: string | null;
  items: LibraryItem[];
  loaded: number;
  total: number | null;
  counts: LibraryCounts | null;
  noMore: boolean;
  loadingMore: boolean;
  phase: 'loading' | 'idle' | 'error';
  listError: string | null;
  refreshError: string | null;
};

const initial: Page = {
  owner: null, items: [], loaded: 0, total: null, counts: null, noMore: false,
  loadingMore: false, phase: 'loading', listError: null, refreshError: null,
};

/** 一份分页快照同时持有行、服务端游标、分面计数和末页。旧回执连 loading 状态也不能改。 */
export function useLibraryPagination(ui: LibraryUiState, key: string, initialRange: number) {
  const [page, setPage] = useState(initial);
  const latest = useRef(page);
  const expanded = useRef(initialRange);
  const generation = useRef(0);
  const emptyAppends = useRef(0);
  const [revision, bump] = useState(0);
  const progressVersion = useRef(0);
  // 连续 IPC 回执可能早于下一次渲染；读写的是同一个不可变快照，不从 DOM 行数推算 offset。
  const update = useCallback((next: Page) => {
    latest.current = next;
    setPage(next);
  }, []);
  const invalidate = useCallback(() => { generation.current++; }, []);
  const reload = useCallback(() => {
    invalidate();
    update({ ...latest.current, phase: 'loading', loadingMore: false, refreshError: null });
    bump(value => value + 1);
  }, [invalidate, update]);

  function begin(reset: boolean) {
    const ticket = ++generation.current;
    if (reset) expanded.current = 0;
    emptyAppends.current = 0;
    const base = reset ? { ...initial, counts: latest.current.counts } : latest.current;
    update({ ...base, phase: 'loading', loadingMore: false, listError: null, refreshError: null });
    return () => ticket === generation.current;
  }

  function publish(read: ReturnType<typeof readLibraryPage>, range: number) {
    const loaded = read.items.length;
    expanded.current = Math.max(range, loaded);
    update({
      ...latest.current, owner: key, items: read.items, loaded, total: read.totalCount,
      counts: read.counts ?? latest.current.counts, phase: 'idle', listError: null, refreshError: null,
      noMore: loaded >= read.totalCount || loaded % LIBRARY_PAGE_SIZE !== 0,
    });
  }

  const fail = useCallback((message: string, retain: boolean) => {
    update({ ...latest.current, phase: retain ? 'idle' : 'error', loadingMore: false,
      listError: retain ? null : message, refreshError: retain ? message : null });
  }, [update]);

  async function append(onError: (reason: unknown) => void) {
    const p = latest.current;
    if (p.owner !== key || p.loadingMore || p.noMore || p.phase !== 'idle' || p.refreshError) return;
    const offset = nextPageOffset(p.loaded, p.total ?? 0, LIBRARY_PAGE_SIZE);
    if (offset === null) return;
    const ticket = generation.current;
    const progressAtStart = progressVersion.current;
    update({ ...p, loadingMore: true });
    try {
      const read = readLibraryPage(await listLibraryView({ ...toFilters(ui, 0, LIBRARY_PAGE_SIZE), offset }));
      if (ticket !== generation.current) return;
      // AI 筛选的总数变了，旧 offset 不再属于这一页。保留已显示的快照，直到整段重读成功。
      if ((ui.cardState !== 'all' || ui.tag) && read.totalCount !== p.total) {
        expanded.current = Math.max(expanded.current, offset + LIBRARY_PAGE_SIZE);
        reload();
        return;
      }
      const current = latest.current;
      const loaded = current.loaded + read.items.length;
      const seen = new Set(current.items.map(item => item.id));
      const extra = read.items.filter(item => {
        if (seen.has(item.id)) return false;
        seen.add(item.id);
        return true;
      });
      emptyAppends.current = extra.length ? 0 : emptyAppends.current + 1;
      expanded.current = loaded;
      update({ ...current, loaded, loadingMore: false, total: read.totalCount,
        items: extra.length ? [...current.items, ...extra] : current.items,
        counts: progressAtStart === progressVersion.current ? read.counts ?? current.counts : current.counts,
        noMore: read.items.length < LIBRARY_PAGE_SIZE || loaded >= read.totalCount || emptyAppends.current >= 2 });
    } catch (reason) {
      if (ticket !== generation.current) return;
      update({ ...latest.current, loadingMore: false });
      onError(reason);
    }
  }

  function markReading(id: string, group: ReadingGroup) {
    const current = latest.current;
    update({ ...current, items: applyOptimisticReading(current.items, id, group) });
  }

  function patchDetail(fresh: LibraryDetail) {
    const current = latest.current;
    if (current.owner !== key) return;
    const row = current.items.find(item => item.id === fresh.id);
    if (!row) return;
    const delta = Number(fresh.hasCard) - Number(row.hasCard);
    const counts = current.counts;
    if (delta) progressVersion.current++;
    update({ ...current,
      counts: delta && counts ? { ...counts, cardState: {
        done: Math.max(0, counts.cardState.done + delta), pending: Math.max(0, counts.cardState.pending - delta),
      } } : counts,
      items: current.items.map(item => item === row ? { ...item, ...fresh, readingGroup: item.readingGroup } : item),
    });
  }

  const hasMore = !page.noMore && nextPageOffset(page.loaded, page.total ?? 0, LIBRARY_PAGE_SIZE) !== null;
  return { page, latest, expanded, generation, revision, hasMore, begin, publish, fail, invalidate, reload, append, markReading, patchDetail };
}

export type LibraryPagination = ReturnType<typeof useLibraryPagination>;
