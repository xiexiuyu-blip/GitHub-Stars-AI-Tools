import { useEffect, useLayoutEffect, useRef, useState, type RefObject } from 'react';
import { describeInvokeError, getLibraryDetail } from '@/lib/api';
import type { LibraryDetail, LibraryItem } from '@/lib/contracts';

/** 刷新时先找原项目。它已移除时，优先看原位置上的下一项，末尾则退一项。 */
export function nextSelection(previous: string[], current: string | null, ids: string[]) {
  if (current && ids.includes(current)) return current;
  const index = current ? previous.indexOf(current) : 0;
  return ids[Math.max(0, Math.min(index, ids.length - 1))] ?? null;
}

function firstVisible(list: HTMLElement | null) {
  if (!list || list.scrollTop <= 0) return null;
  const top = list.getBoundingClientRect().top;
  for (const row of list.querySelectorAll<HTMLElement>('[data-repo-id]')) {
    const rect = row.getBoundingClientRect();
    if (row.dataset.repoId && rect.bottom > top) return { id: row.dataset.repoId, offset: rect.top - top };
  }
  return null;
}

/** 今日和资料库共用。切换项目直接读详情，同步时等列表和新详情都读好再替换。 */
export function useViewSelection(items: LibraryItem[], listRef: RefObject<HTMLElement | null>, restoredId?: string | null) {
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const selectedIdRef = useRef<string | null>(null);
  const initialId = useRef(restoredId);
  const [retainedId, setRetainedId] = useState<string | null>(null);
  const [detail, setDetail] = useState<LibraryDetail | null>(null);
  const [detailError, setDetailError] = useState<string | null>(null);
  const sequence = useRef(0);
  const anchor = useRef<ReturnType<typeof firstVisible>>(null);
  const ids = items.map((item) => item.id);
  const orderedKey = ids.join('\u0001');

  function select(id: string | null) {
    if (selectedIdRef.current === id && !detailError) return;
    const request = ++sequence.current;
    selectedIdRef.current = id;
    setSelectedId(id);
    setRetainedId(null);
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
    const next = initialId.current && ids.includes(initialId.current) ? initialId.current : ids[0] ?? null;
    if (next) initialId.current = null;
    if (next !== current) select(next);
  }, [orderedKey, retainedId]);

  useLayoutEffect(() => {
    const saved = anchor.current;
    anchor.current = null;
    const list = listRef.current;
    if (!saved || !list) return;
    const row = list.querySelector<HTMLElement>(`[data-repo-id="${CSS.escape(saved.id)}"]`);
    if (row) list.scrollTop += row.getBoundingClientRect().top - list.getBoundingClientRect().top - saved.offset;
  });

  async function refreshSelection(rows: LibraryItem[], isCurrent: () => boolean, publish: () => void, retained?: string) {
    const nextIds = rows.map((item) => item.id);
    const request = sequence.current;
    const current = selectedIdRef.current;
    const next = retained && retained === current ? retained : nextSelection(ids, current, nextIds);
    // 即使用户切到了其他项目又切回来，后发出的详情读取也优先。
    const changed = () => sequence.current !== request && nextIds.includes(selectedIdRef.current ?? '');
    let fresh: LibraryDetail | null = null;
    try {
      if (next) fresh = await getLibraryDetail(next);
    } catch (error) {
      if (!changed()) throw error;
    }
    if (!isCurrent()) return;
    anchor.current = firstVisible(listRef.current);
    if (!changed()) {
      sequence.current++;
      selectedIdRef.current = next;
      setSelectedId(next);
      setRetainedId(next && next === retained && !nextIds.includes(next) ? next : null);
      setDetail((current) => current && fresh && current.id === fresh.id && current.cardReview === 'confirmed'
        ? { ...fresh, cardReview: 'confirmed' } : fresh);
      setDetailError(null);
    }
    publish();
  }

  const offPage = Boolean(retainedId && !ids.includes(retainedId));
  return { selectedId, selectedIdRef, select, detail, setDetail, detailError, refreshSelection, offPage, setRetainedId };
}
