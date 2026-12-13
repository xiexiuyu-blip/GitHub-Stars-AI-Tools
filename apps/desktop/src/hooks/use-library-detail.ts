import { useCallback, useEffect, useRef, useState } from 'react';
import type { LibraryDetail, ReadingGroup } from '@/lib/contracts';
import { describeInvokeError, getLibraryDetail } from '@/lib/api';

export type DetailState = {
  detail: LibraryDetail | null;
  loading: boolean;
  error: string | null;
};

/** 读一个仓库的详情。id 为空时什么都不读。可以就地改状态（想试 / 在用……）而不重新读。 */
export function useLibraryDetail(id: string | null): DetailState & { retry: () => void; paintReading: (group: ReadingGroup) => void } {
  const [state, setState] = useState<DetailState>({ detail: null, loading: false, error: null });
  const written = useRef<{ id: string; group: ReadingGroup } | null>(null);
  const [reloadKey, setReloadKey] = useState(0);
  useEffect(() => {
    if (!id) {
      setState({ detail: null, loading: false, error: null });
      return;
    }
    let cancelled = false;
    setState({ detail: null, loading: true, error: null });
    getLibraryDetail(id)
      .then((detail) => {
        if (cancelled) return;
        // 抽屉首读挂起期间也能撤销。较早的详情不能把已确认的状态改回去。
        const saved = written.current;
        const current = saved?.id === detail.id ? { ...detail, readingGroup: saved.group } : detail;
        setState({ detail: current, loading: false, error: null });
      })
      .catch((reason: unknown) => {
        if (!cancelled) setState({ detail: null, loading: false, error: describeInvokeError(reason) });
      });
    return () => {
      cancelled = true;
    };
  }, [id, reloadKey]);
  const retry = useCallback(() => setReloadKey((key) => key + 1), []);
  const paintReading = useCallback((group: ReadingGroup) => {
    if (!id) return;
    written.current = { id, group };
    setState((current) => (current.detail?.id === id ? { ...current, detail: { ...current.detail, readingGroup: group } } : current));
  }, [id]);
  return { ...state, retry, paintReading };
}
