import { expect, it, vi } from 'vitest';
import { listLibraryView } from '@/lib/api';
import type { LibraryItem, LibraryPage } from '@/lib/contracts';
import { createLibraryUiState } from '@/lib/library-filters';
import { useLibraryPagination } from './use-library-pagination';

// 只观察 IPC 回执发布给同步调用者的快照。React 渲染、选中和滚动由 162/163 实测。
vi.mock('react', async () => ({
  ...await vi.importActual('react'),
  useState: (initial: unknown) => [initial, vi.fn()],
  useRef: (current: unknown) => ({ current }),
  useCallback: (fn: unknown) => fn,
}));
vi.mock('@/lib/api', () => ({ listLibraryView: vi.fn() }));

function rows(first: number, last: number) {
  return Array.from({ length: last - first + 1 }, (_, i) => ({ id: 'paged:' + (first + i) } as LibraryItem));
}

function firstPage() {
  const state = createLibraryUiState();
  state.cardState = 'pending';
  const pages = useLibraryPagination(state, 'pending', 80);
  pages.begin(true);
  pages.publish({ items: rows(1, 80), totalCount: 82, counts: null }, 80);
  return pages;
}

it('追加页总数变化时只作废旧偏移；重读前不发表拼接的行、末页或计数', async () => {
  const pages = firstPage();
  const before = pages.latest.current;
  const ticket = pages.generation.current;
  vi.mocked(listLibraryView).mockResolvedValueOnce({ items: rows(82, 82), totalCount: 81 } as LibraryPage);
  const onError = vi.fn();
  await pages.append(onError);
  expect(listLibraryView).toHaveBeenLastCalledWith({ cardState: 'pending', sort: 'starred', offset: 80, limit: 80 });
  expect(pages.latest.current).toEqual({ ...before, phase: 'loading' });
  expect(pages.latest.current.items).toBe(before.items);
  expect(pages.expanded.current).toBe(160);
  expect(pages.generation.current).toBeGreaterThan(ticket);
  expect(onError).not.toHaveBeenCalled();
});

it('筛选成员稳定时直接接上 81、82，不触发范围重读', async () => {
  const pages = firstPage();
  const ticket = pages.generation.current;
  vi.mocked(listLibraryView).mockResolvedValueOnce({ items: rows(81, 82), totalCount: 82 } as LibraryPage);
  await pages.append(vi.fn());
  expect(pages.latest.current.items).toEqual(rows(1, 82));
  expect(pages.latest.current).toMatchObject({ phase: 'idle', loaded: 82, total: 82, noMore: true, loadingMore: false });
  expect(pages.generation.current).toBe(ticket);
});
