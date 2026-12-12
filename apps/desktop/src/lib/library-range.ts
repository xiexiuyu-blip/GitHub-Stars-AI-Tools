import type { LibraryCounts, LibraryItem, LibraryPage as LibraryPageResult } from '@/lib/contracts';
import { listLibraryView } from '@/lib/api';
import { toFilters, type LibraryUiState } from '@/lib/library-filters';

export const LIBRARY_PAGE_SIZE = 80;

/** 后端单次最多 200 条。以 80 的整倍数重读已展开的范围，保留下一页的起点。 */
export async function readRange(
  state: LibraryUiState,
  range: number,
  selected: string | null,
  isCurrent: () => boolean,
  allowExtraPage: boolean,
) {
  const size = LIBRARY_PAGE_SIZE;
  const target = Math.max(size, Math.ceil(range / size) * size);
  const filters = toFilters(state, 0, Math.min(target, size * 2));
  if (selected) filters.selectedId = selected;
  const first = readLibraryPage(await listLibraryView(filters));
  const items = [...first.items];
  while (items.length < first.totalCount) {
    // 在边界处被新增或重新收藏挤到下一页才补一页，不按新增总数遍历全库。
    if (items.length >= target) {
      if (!allowExtraPage || !first.retainedId || items.some((item) => item.id === selected)) break;
      allowExtraPage = false;
    }
    if (!isCurrent()) return null;
    const limit = items.length >= target ? size : Math.min(target - items.length, size * 2);
    const page = await listLibraryView({ ...toFilters(state, 0, limit), offset: items.length });
    if (!page.items.length) break;
    items.push(...page.items);
  }
  return { ...first, items };
}

export function readLibraryPage(page: Partial<LibraryPageResult> | null | undefined): {
  retainedId?: string;
  items: LibraryItem[];
  totalCount: number;
  counts: LibraryCounts | null;
} {
  const items = Array.isArray(page?.items) ? page.items : [];
  const totalCount = typeof page?.totalCount === 'number' && Number.isFinite(page.totalCount)
    ? page.totalCount
    : items.length;
  const counts = page?.counts && typeof page.counts === 'object' ? page.counts : null;
  return { retainedId: page?.retainedId, items, totalCount, counts };
}

/** 用户改选后交还常规选择逻辑。目标失效时只去掉旧标题复核一次。 */
export function exactMatch(
  target: string | undefined,
  selected: string | null,
  keyword: string,
  page: { items: readonly Pick<LibraryItem, 'id'>[]; retainedId?: string },
) {
  if (!target || (selected && selected !== target)) return null;
  if (page.items.some((item) => item.id === target)) return 'visible';
  if (page.retainedId === target) return 'retained';
  return keyword ? 'retry' : 'missing';
}
