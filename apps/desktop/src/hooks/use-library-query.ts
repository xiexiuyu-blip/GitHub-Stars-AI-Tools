import { useEffect, useLayoutEffect, useMemo, useRef, useState, type RefObject } from 'react';
import { describeInvokeError, listScenarios } from '@/lib/api';
import type { LibraryDetail, ScenarioSummary } from '@/lib/contracts';
import { clearFilters, hasActiveFilters, shouldFallbackToAll, toFilters, type LibraryUiState } from '@/lib/library-filters';
import { exactMatch, readRange } from '@/lib/library-range';
import type { LibraryEntry } from '@/lib/library-session';
import { useToast } from '@/components/kit';
import { useItemProgress } from './use-item-progress';
import { useLibraryMembership } from './use-library-membership';
import { useLibraryPagination } from './use-library-pagination';
import { useLibraryPosition } from './use-library-position';
import type { LibraryReading } from './use-library-reading';
import type { StarsRevision } from './use-stars-workspace';
import { useViewSelection } from './use-view-selection';

export type LibraryQueryProps = {
  accountId: string | null;
  entry: LibraryEntry;
  reading: LibraryReading;
  starsRevision: StarsRevision | null;
};

type ScenarioStatus = 'loading' | 'ready' | 'error';

/** 当前筛选的一次读取同时交付列表、选择和位置。分页重试与进度通知都不重做业务写入。 */
export function useLibraryQuery(props: LibraryQueryProps, listScrollRef: RefObject<HTMLDivElement | null>, narrow: boolean) {
  const toast = useToast();
  const [{ view, targetId, origin, fromInbox }] = useState(props.entry);
  const [ui, setUi] = useState(view.ui);
  const [keywordDraft, setKeywordDraft] = useState(view.keywordDraft);
  const [missingTarget, setMissingTarget] = useState(false);
  const opening = useRef(true);
  const exact = useRef(targetId);
  const [scenarios, setScenarios] = useState<ScenarioSummary[]>([]);
  const [scenarioStatus, setScenarioStatus] = useState<ScenarioStatus>('loading');
  const [scenarioError, setScenarioError] = useState<string | null>(null);
  const [scenarioReloadKey, setScenarioReloadKey] = useState(0);
  const appliedRevision = useRef(props.starsRevision);
  const [cardStateTouched, setCardStateTouched] = useState(view.cardStateTouched);
  const [fallbackHint, setFallbackHint] = useState(false);
  const [detailOpen, setDetailOpen] = useState(false);
  const queryKey = uiKey(props.accountId, ui);
  const pages = useLibraryPagination(ui, queryKey, view.range);
  const { expanded, page: { items: serverItems, phase: listPhase, loaded: serverLoaded } } = pages;
  const membership = useLibraryMembership(ui, queryKey, pages);
  const detailRef = useRef<LibraryDetail | null>(null);
  const touchedRef = useRef(cardStateTouched);
  const position = useLibraryPosition(listScrollRef, view);
  const fallbackChecked = useRef(false);
  touchedRef.current = cardStateTouched;
  const items = useMemo(() => ui.reading ? serverItems.filter((item) => item.readingGroup === ui.reading) : serverItems,
    [serverItems, ui.reading]);
  const { selectedId, selectedIdRef, select, detail, setDetail, detailError, snapshotSelection, refreshSelection, offPage, setRetainedId } =
    useViewSelection(items, listScrollRef, !missingTarget);
  detailRef.current = detail;
  const previousQueryKey = useRef(queryKey);
  // 先恢复整段列表，再写回浏览位置。首读中途离页时保留上次可用快照。
  useLayoutEffect(() => {
    if (fromInbox || opening.current || previousQueryKey.current !== queryKey) return;
    if (selectedId && selectedId !== exact.current) exact.current = undefined;
    return position.track({
      ...view, ui, keywordDraft, selectedId, cardStateTouched, detailOpen, origin, targetId: exact.current,
      range: expanded.current,
    });
  }, [ui, keywordDraft, selectedId, cardStateTouched, detailOpen, listPhase, serverLoaded, view, origin, queryKey, narrow, fromInbox]);

  useEffect(() => {
    const handle = window.setTimeout(() => {
      setUi((current) => (current.keyword === keywordDraft ? current : { ...current, keyword: keywordDraft }));
    }, 200);
    return () => window.clearTimeout(handle);
  }, [keywordDraft]);

  useEffect(() => {
    // 首次进入和手动重试单读场景。同步时取消旧读取，改由下方和列表一起更新。
    if (props.starsRevision !== appliedRevision.current) return;
    let cancelled = false;
    setScenarioStatus('loading');
    setScenarioError(null);
    void listScenarios().then((list) => {
      if (cancelled) return;
      setScenarios(Array.isArray(list) ? list : []);
      setScenarioStatus('ready');
    }).catch((reason) => {
      if (cancelled) return;
      setScenarios([]);
      setScenarioStatus('error');
      setScenarioError(describeInvokeError(reason));
    });
    return () => {
      cancelled = true;
    };
  }, [scenarioReloadKey, props.starsRevision]);

  useLayoutEffect(() => {
    const filterChanged = previousQueryKey.current !== queryKey;
    const isCurrent = pages.begin(filterChanged);
    previousQueryKey.current = queryKey;
    if (filterChanged) {
      exact.current = undefined;
      opening.current = false;
      position.reset();
      setMissingTarget(false);
      setRetainedId(null);
    }
    const revision = props.starsRevision;
    const refreshing = revision != null && revision !== appliedRevision.current;
    const state = ui;
    void (async () => {
      const initial = opening.current;
      const loaded = expanded.current;
      const start = snapshotSelection();
      const target = exact.current;
      const lookup = target ?? (initial ? view.selectedId : filterChanged ? null : start.id);
      const [read, summaries] = await Promise.all([
        readRange(state, loaded, lookup, isCurrent, refreshing && !target && !filterChanged && !offPage),
        // “偏少”由后端按全场景判断，不能拿当前筛选的局部计数推算。
        refreshing ? listScenarios() : null,
      ]);
      if (!read || !isCurrent()) return;
      // 仍有效但交集为零的选择由服务端保留。没有这行说明最后一条关联已经移除。
      if (state.tag && read.counts && !(read.counts.tags ?? []).some(t => t.id === state.tag)) {
        setUi(current => current.tag === state.tag ? {...current, tag:null} : current);
        return;
      }
      if (!fallbackChecked.current && read.counts) {
        fallbackChecked.current = true;
        if (shouldFallbackToAll(read.counts, state, touchedRef.current) && state.cardState === 'done') {
          setFallbackHint(true);
          setUi((current) => (current.cardState === 'done' ? { ...current, cardState: 'all' } : current));
          return;
        }
      }
      const publish = () => {
        pages.publish(read, loaded);
        if (summaries) {
          setScenarios(summaries);
          setScenarioStatus('ready');
          setScenarioError(null);
        }
        // 首轮查询可能被归类后的查询取代，按实际展示过的请求去重提示。
        const firstDisplay = refreshing && revision.requestId !== appliedRevision.current?.requestId;
        appliedRevision.current = revision;
        if (firstDisplay && revision.createdCount && hasActiveFilters(state) && read.totalCount < (read.counts?.total ?? 0)) {
          toast.show({ tone: 'info', title: `新增 ${revision.createdCount} 个收藏，当前筛选会隐藏不符合条件的新增项目。`, sub: '清空筛选可查看全部收藏。' });
        }
      };
      const match = exactMatch(exact.current, selectedIdRef.current, state.keyword, read);
      if (match === 'retry') {
        const neutral = { ...state, keyword: '' };
        previousQueryKey.current = uiKey(props.accountId, neutral);
        setKeywordDraft('');
        setUi(neutral);
        return;
      }
      opening.current = false;
      if (match === 'missing') {
        select(null);
        setMissingTarget(true);
        setDetailOpen(false);
        publish();
      } else if (initial || (match && !selectedIdRef.current)) {
        // 首开或失效的目标重新出现，不能让常规选择逻辑改选首行。
        const visible = read.items.some((item) => item.id === lookup);
        if (lookup && (visible || read.retainedId === lookup)) {
          select(lookup);
          if (!visible) setRetainedId(lookup);
          setMissingTarget(false);
          setDetailOpen(narrow && (Boolean(match) || view.detailOpen));
        }
        publish();
      } else if (refreshing || loaded) {
        const remaining = read.totalCount > read.items.length ? toFilters(state, 0, 1) : undefined;
        await refreshSelection(read.items, isCurrent, publish, start, read.retainedId, remaining);
      } else {
        publish();
      }
    })().catch((reason) => {
      if (!isCurrent()) return;
      if (refreshing) setScenarioStatus(status => status === 'loading' ? 'ready' : status);
      const retain = refreshing || pages.latest.current.owner === queryKey;
      const message = refreshing ? '收藏已同步，列表刷新失败。请重试。' : '列表刷新失败，请重试。';
      pages.fail(retain ? message : describeInvokeError(reason), retain);
    });
    return pages.invalidate;
  }, [queryKey, pages.revision, props.starsRevision]);

  useEffect(() => {
    if (narrow && !exact.current) setDetailOpen(false);
  }, [queryKey, narrow]);

  useEffect(() => {
    if (!selectedId) setDetailOpen(false);
  }, [selectedId]);

  useLayoutEffect(() => props.reading.subscribe((id, group) => {
    pages.reload();
    if (group) {
      pages.markReading(id, group);
      setDetail(current => current?.id === id ? { ...current, readingGroup: group } : current);
      if (selectedIdRef.current === id && ui.reading && ui.reading !== group) setRetainedId(null);
    }
  }), [props.reading, ui.reading]);

  function chooseCardState(value: LibraryUiState['cardState']) {
    touchedRef.current = true;
    setCardStateTouched(true);
    setFallbackHint(false);
    setUi((current) => (current.cardState === value ? current : { ...current, cardState: value }));
  }

  function editKeyword(value: string) {
    // 定位和同步重查期间，手动改词都立即取代旧目标。
    if (exact.current && value !== ui.keyword) {
      exact.current = undefined;
      pages.invalidate();
      setUi({ ...ui, keyword: value });
    }
    setKeywordDraft(value);
  }

  function clearAll() {
    setKeywordDraft('');
    setUi((current) => clearFilters(current));
  }

  function selectManually(id: string) {
    if (exact.current && id !== exact.current) {
      exact.current = undefined;
      setMissingTarget(false);
    }
    select(id);
  }

  function pickRow(id: string) {
    selectManually(id);
    if (narrow) {
      position.beforeHide();
      setDetailOpen(true);
    }
  }

  function findItem(id: string) {
    return pages.latest.current.items.find(item => item.id === id)
      ?? (detailRef.current?.id === id ? detailRef.current : null);
  }

  // 详情可能比写回和列表重读更晚返回，行内已确定的状态优先。
  const shownDetail = detail && detail.id === selectedId
    ? { ...detail, readingGroup: findItem(detail.id)?.readingGroup ?? detail.readingGroup }
    : null;
  const visibleDetail = pages.page.owner === queryKey && !(narrow && !detailOpen) ? shownDetail : null;
  const progress = useItemProgress(props.accountId, visibleDetail, props.starsRevision, fresh => {
    if (selectedIdRef.current !== fresh.id) return;
    if (detailRef.current?.cardReview === 'confirmed' && fresh.cardReview !== 'confirmed') return;
    membership.apply(fresh, detailRef.current);
    setDetail(current => current?.id === fresh.id ? { ...fresh, readingGroup: current.readingGroup } : current);
  }, { queryKey, onOtherItem: membership.onOtherItem });

  return {
    ui, setUi, keywordDraft, editKeyword, clearAll, chooseCardState,
    showFallbackHint: fallbackHint && !cardStateTouched && ui.cardState === 'all',
    scenarios, scenarioStatus, scenarioError,
    retryScenarios: () => pages.page.refreshError ? pages.reload() : setScenarioReloadKey(key => key + 1),
    page: pages.page, hasMore: pages.hasMore, reload: pages.reload,
    loadMore: () => pages.append(reason => toast.show({ tone: 'error', title: describeInvokeError(reason) })),
    items, missingTarget, detailOpen, setDetailOpen, selectManually, pickRow,
    selectedId, selectedIdRef, select, detail, setDetail, detailRef, detailError, offPage, shownDetail, progress, findItem,
  };
}

// 键使用用户选择的排序。空词时 auto 和 starred 的本次请求相同，重输关键词后不同。
function uiKey(account: string | null, state: LibraryUiState): string {
  return JSON.stringify([account, state.scenario, state.reading, state.form, state.maintenance,
    state.cardState, state.keyword, state.sort, state.tag]);
}
