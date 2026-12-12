import { useEffect, useLayoutEffect, useRef, useState, type RefObject } from 'react';
import { describeInvokeError, getLibraryDetail, listLibraryView } from '@/lib/api';
import type { LibraryDetail, LibraryFilters, LibraryItem } from '@/lib/contracts';

/** 刷新时先找原项目。它已移除时，优先看原位置上的下一项，末尾则退一项。 */
export function nextSelection(previous: string[], current: string | null, ids: string[]) {
  if (current && ids.includes(current)) return current;
  const index = current ? previous.indexOf(current) : 0;
  return ids[Math.max(0, Math.min(index, ids.length - 1))] ?? null;
}

export function firstVisible(list: HTMLElement | null) {
  if (!list || list.scrollTop <= 0) return null;
  const top = list.getBoundingClientRect().top;
  for (const row of list.querySelectorAll<HTMLElement>('[data-repo-id]')) {
    const rect = row.getBoundingClientRect();
    if (row.dataset.repoId && rect.bottom > top) return { id: row.dataset.repoId, offset: rect.top - top };
  }
  return null;
}

export function restoreAnchor(list: HTMLElement, saved: NonNullable<ReturnType<typeof firstVisible>>) {
  const row = list.querySelector<HTMLElement>(`[data-repo-id="${CSS.escape(saved.id)}"]`);
  if (row) list.scrollTop += row.getBoundingClientRect().top - list.getBoundingClientRect().top - saved.offset;
}

/** 今日和资料库共用。切换项目直接读详情，同步时等列表和新详情都读好再替换。 */
export function useViewSelection(items: LibraryItem[], listRef: RefObject<HTMLElement | null>, autoSelect = true) {
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const selectedIdRef = useRef<string | null>(null);
  const [retainedId, setRetainedId] = useState<string | null>(null);
  const [detail, setDetail] = useState<LibraryDetail | null>(null);
  const [detailError, setDetailError] = useState<string | null>(null);
  const sequence = useRef(0);
  const anchor = useRef<ReturnType<typeof firstVisible>>(null);
  const ids = items.map((item) => item.id);
  const orderedKey = ids.join('\u0001');

  function select(id: string | null) {
    const sameItem = selectedIdRef.current === id;
    if (sameItem && !detailError) return;
    const request = ++sequence.current;
    selectedIdRef.current = id;
    setSelectedId(id);
    // 同一项重试只重读详情，保留列表已核实的页外选择。
    if (!sameItem) setRetainedId(null);
    setDetail(null);
    setDetailError(null);
    if (!id) return;
    void getLibraryDetail(id).then((result) => {
      if (sequence.current === request) setDetail(result);
    }).catch((reason) => {
      if (sequence.current === request) setDetailError(describeInvokeError(reason));
    });
  }

  useEffect(() => {
    const current = selectedIdRef.current;
    if (current && ids.includes(current)) {
      if (retainedId) setRetainedId(null);
      return;
    }
    if (current && current === retainedId) return;
    const next = autoSelect ? ids[0] ?? null : null;
    if (next !== current) select(next);
  }, [orderedKey, retainedId, autoSelect]);

  useLayoutEffect(() => {
    const saved = anchor.current;
    anchor.current = null;
    const list = listRef.current;
    if (!saved || !list) return;
    restoreAnchor(list, saved);
  });

  // 要在发起列表请求之前记录选择，列表和详情等待期间都可能有人改选。
  function snapshotSelection() {
    return { id: selectedIdRef.current, sequence: sequence.current };
  }

  async function refreshSelection(
    rows: LibraryItem[],
    isCurrent: () => boolean,
    publish: () => void,
    start: ReturnType<typeof snapshotSelection>,
    retained?: string,
    remainingFilters?: LibraryFilters,
  ) {
    const nextIds = rows.map((item) => item.id);
    while (isCurrent()) {
      const { id, sequence: request } = snapshotSelection();
      const visible = id !== null && nextIds.includes(id);
      let keep = id !== null && id === retained;
      let next: string | null;
      let useManualDetail: boolean;
      let fresh: LibraryDetail | null = null;
      try {
        // 原列表只核过当时的选项。改选后只按新 ID 和同一筛选复查，不能凭详情可读判定仍在收藏里。
        if (id && id !== start.id && !visible && remainingFilters) {
          const check = await listLibraryView({ ...remainingFilters, selectedId: id, offset: 0, limit: 1 });
          if (!isCurrent()) return;
          if (sequence.current !== request) continue;
          keep = check.retainedId === id || check.items.some((item) => item.id === id);
        }
        next = keep ? id : nextSelection(ids, id, nextIds);
        // 改选时 select 已经读了更新的详情，含切走再切回。只有选择失效才补读相邻项。
        useManualDetail = request !== start.sequence && (visible || keep);
        if (next && !useManualDetail) fresh = await getLibraryDetail(next);
      } catch (error) {
        if (sequence.current !== request) continue;
        throw error;
      }
      if (!isCurrent()) return;
      if (sequence.current !== request) continue;
      anchor.current = firstVisible(listRef.current);
      setRetainedId(keep && !visible ? id : null);
      if (!useManualDetail) {
        sequence.current++;
        selectedIdRef.current = next;
        setSelectedId(next);
        setDetail((current) => current && fresh && current.id === fresh.id && current.cardReview === 'confirmed'
          ? { ...fresh, cardReview: 'confirmed' } : fresh);
        setDetailError(null);
      }
      publish();
      return;
    }
  }

  const offPage = Boolean(retainedId && !ids.includes(retainedId));
  return { selectedId, selectedIdRef, select, detail, setDetail, detailError, snapshotSelection, refreshSelection, offPage, setRetainedId };
}
