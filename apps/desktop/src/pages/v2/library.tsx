import { useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import type { LibraryCounts, LibraryDetail, LibraryItem, LibraryPage as LibraryPageResult, ReadingGroup, ScenarioSummary } from '@/lib/contracts';
import { DROP_HINT_LIBRARY, readingGroupLabel } from '@/lib/item-format';
import {
  confirmLibraryCard,
  describeInvokeError,
  listLibraryView,
  listScenarios,
  setLibraryReading,
} from '@/lib/api';
import {
  applyOptimisticReading,
  cardStateOptions,
  clearFilters,
  formOptions,
  hasActiveFilters,
  isRelevanceSort,
  libraryEmptyNote,
  maintenanceOptions,
  nextPageOffset,
  removeIfFilteredOut,
  shouldFallbackToAll,
  toFilters,
  toggleForm,
  toggleMaintenance,
  toggleReading,
  toggleScenario,
  visibleScenarios,
  type LibraryUiState,
} from '@/lib/library-filters';
import { automationHint } from '@/lib/automation-view';
import { saveLibrarySession, type LibraryEntry } from '@/lib/library-session';
import type { SolveDraftStore } from '@/lib/solve-draft';
import { useAiAutomation } from '@/hooks/use-ai-automation';
import type { StarsRevision } from '@/hooks/use-stars-workspace';
import { useItemCopy } from '@/hooks/use-item-copy';
import { firstVisible, restoreAnchor, useViewSelection } from '@/hooks/use-view-selection';
import { useRegenerate } from '@/hooks/use-regenerate';
import { shouldIgnoreKey, useListKeys } from '@/hooks/use-list-keys';
import { Button, Card, EmptyState, Kbd, PageHeader, Segmented, useToast } from '@/components/kit';
import { AutomationBanner, ItemDetail, ItemRow } from '@/components/library';
import { FilterPanel } from '@/components/library/filter-panel';
import { Icon } from '@/components/ui/icon';
import { cn } from '@/lib/utils';

const LIBRARY_PAGE_SIZE = 80;
const KEYWORD_DEBOUNCE_MS = 200;

type LibraryPageProps = {
  drafts: SolveDraftStore;
  entry: LibraryEntry;
  onReturn?: () => void;
  starsRevision: StarsRevision | null;
  onOpenSolve?: (query: string) => void;
  /** 去工具箱（开启 / 调整 AI 自动整理） */
  onOpenToolbox?: () => void;
  onOpenAiSettings?: () => void;
};

type ScenarioStatus = 'loading' | 'ready' | 'error';
type ListPhase = 'loading' | 'idle' | 'error';

export function LibraryPage(props: LibraryPageProps) {
  const toast = useToast();
  const { status: automation } = useAiAutomation();
  const regenerateCard = useRegenerate(props.onOpenToolbox);
  const listScrollRef = useRef<HTMLDivElement | null>(null);
  const [{ view, targetId, origin }] = useState(props.entry);
  const [ui, setUi] = useState(view.ui);
  const [keywordDraft, setKeywordDraft] = useState(view.keywordDraft);
  const [missingTarget, setMissingTarget] = useState(false);
  const opening = useRef(true);
  const exact = useRef(targetId);
  const [scenarios, setScenarios] = useState<ScenarioSummary[]>([]);
  const [scenarioStatus, setScenarioStatus] = useState<ScenarioStatus>('loading');
  const [scenarioError, setScenarioError] = useState<string | null>(null);
  const [scenarioReloadKey, setScenarioReloadKey] = useState(0);
  const [serverItems, setServerItems] = useState<LibraryItem[]>([]);
  const [serverLoaded, setServerLoaded] = useState(0);
  const [resultCount, setResultCount] = useState<number | null>(null);
  const [counts, setCounts] = useState<LibraryCounts | null>(null);
  const [listPhase, setListPhase] = useState<ListPhase>('loading');
  const [listError, setListError] = useState<string | null>(null);
  const [listReloadKey, setListReloadKey] = useState(0);
  const [noMore, setNoMore] = useState(false);
  const [loadingMore, setLoadingMore] = useState(false);
  const appliedRevision = useRef(props.starsRevision);
  const [syncFailed, setSyncFailed] = useState(false);
  const [overrides, setOverrides] = useState<Record<string, ReadingGroup>>({});
  const [cardStateTouched, setCardStateTouched] = useState(view.cardStateTouched);
  const [fallbackHint, setFallbackHint] = useState(false);
  const [filterOpen, setFilterOpen] = useState(false);
  const [detailOpen, setDetailOpen] = useState(false);

  const searchRef = useRef<HTMLInputElement>(null);
  const filterRootRef = useRef<HTMLDivElement>(null);
  const uiRef = useRef(ui);
  const overridesRef = useRef(overrides);
  const serverItemsRef = useRef(serverItems);
  const serverLoadedRef = useRef(serverLoaded);
  const emptyAppendPagesRef = useRef(0);
  const detailRef = useRef<LibraryDetail | null>(null);
  const resultCountRef = useRef(resultCount);
  const touchedRef = useRef(cardStateTouched);
  const noMoreRef = useRef(noMore);
  const readingSeqRef = useRef<Record<string, number>>({});
  const readingChainRef = useRef<Record<string, Promise<void>>>({});
  const pendingScroll = useRef(view.scrollTop);
  const expanded = useRef(view.range);
  const loadingMoreRef = useRef(false);
  const listGeneration = useRef(0);
  const syncPending = useRef(false);
  const fallbackChecked = useRef(false);
  const changeReadingRef = useRef<(id: string, group: ReadingGroup) => void>(() => {});
  uiRef.current = ui;
  overridesRef.current = overrides;
  serverItemsRef.current = serverItems;
  serverLoadedRef.current = serverLoaded;
  resultCountRef.current = resultCount;
  touchedRef.current = cardStateTouched;
  noMoreRef.current = noMore;

  const belowFilter = useMaxWidth(1099);
  const narrow = useMaxWidth(899);
  const layout = narrow ? 'narrow' : belowFilter ? 'medium' : 'wide';
  const queryKey = uiKey(ui);
  const items = useMemo(() => projectItems(serverItems, overrides, ui.reading), [serverItems, overrides, ui.reading]);
  const { selectedId, selectedIdRef, select, detail, setDetail, detailError, snapshotSelection, refreshSelection, offPage, setRetainedId } =
    useViewSelection(items, listScrollRef, !missingTarget);
  detailRef.current = detail;
  const previousQueryKey = useRef(queryKey);
  // 先恢复整段列表，再写回浏览位置。首读中途离页时保留上次可用快照。
  useLayoutEffect(() => {
    if (opening.current || previousQueryKey.current !== queryKey) return;
    const list = listScrollRef.current;
    if (!list) return;
    if (pendingScroll.current && !detailOpen) {
      list.scrollTop = pendingScroll.current;
      if (view.anchor) restoreAnchor(list, view.anchor);
      pendingScroll.current = 0;
    }
    if (selectedId && selectedId !== exact.current) exact.current = undefined;
    const snapshot = {
      ...view, ui, keywordDraft, selectedId, cardStateTouched, detailOpen, origin, targetId: exact.current,
      range: expanded.current, anchor: pendingScroll.current ? view.anchor : null,
    };
    function save() {
      saveLibrarySession({
        ...snapshot,
        scrollTop: pendingScroll.current || list?.scrollTop || 0,
      });
    }
    save();
    list.addEventListener('scroll', save);
    return () => {
      list.removeEventListener('scroll', save);
      if (list.clientHeight && list.scrollTop) {
        saveLibrarySession({ ...snapshot, scrollTop: list.scrollTop, anchor: firstVisible(list) });
      }
    };
  }, [ui, keywordDraft, selectedId, cardStateTouched, detailOpen, listPhase, serverLoaded, view, origin, queryKey]);

  useEffect(() => {
    const handle = window.setTimeout(() => {
      setUi((current) => (current.keyword === keywordDraft ? current : { ...current, keyword: keywordDraft }));
    }, KEYWORD_DEBOUNCE_MS);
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

  useEffect(() => {
    const generation = ++listGeneration.current;
    loadingMoreRef.current = false;
    setLoadingMore(false);
    emptyAppendPagesRef.current = 0;
    const filterChanged = previousQueryKey.current !== queryKey;
    previousQueryKey.current = queryKey;
    if (filterChanged) {
      exact.current = undefined;
      opening.current = false;
      expanded.current = 0;
      pendingScroll.current = 0;
      setMissingTarget(false);
      if (listScrollRef.current) listScrollRef.current.scrollTop = 0;
      setRetainedId(null);
      setServerItems([]);
      serverLoadedRef.current = 0;
      setServerLoaded(0);
      setResultCount(null);
    }
    const revision = props.starsRevision;
    const refreshing = revision != null && revision !== appliedRevision.current;
    syncPending.current = refreshing;
    const state = uiRef.current;
    setSyncFailed(false);
    setListPhase('loading');
    setListError(null);
    let cancelled = false;
    const isCurrent = () => !cancelled && generation === listGeneration.current;

    void (async () => {
      const initial = opening.current;
      const loaded = initial || refreshing ? expanded.current : 0;
      const start = snapshotSelection();
      const [read, summaries] = await Promise.all([
        readRange(state, loaded, initial ? targetId ?? view.selectedId : start.id, isCurrent, !initial && !offPage),
        // “偏少”由后端按全场景判断，不能拿当前筛选的局部计数推算。
        refreshing ? listScenarios() : null,
      ]);
      if (!read || !isCurrent()) return;
      if (!fallbackChecked.current && read.counts) {
        fallbackChecked.current = true;
        if (shouldFallbackToAll(read.counts, state, touchedRef.current) && state.cardState === 'done') {
          setFallbackHint(true);
          setUi((current) => (current.cardState === 'done' ? { ...current, cardState: 'all' } : current));
          return;
        }
      }
      const publish = () => {
        const length = read.items.length;
        expanded.current = Math.max(loaded, length);
        setServerItems(read.items);
        serverLoadedRef.current = length;
        setServerLoaded(length);
        noMoreRef.current = length >= read.totalCount || length % LIBRARY_PAGE_SIZE !== 0;
        setNoMore(noMoreRef.current);
        resultCountRef.current = read.totalCount;
        setResultCount(read.totalCount);
        if (read.counts) setCounts(read.counts);
        if (summaries) {
          setScenarios(summaries);
          setScenarioStatus('ready');
          setScenarioError(null);
        }
        setListPhase('idle');
        syncPending.current = false;
        // 首轮查询可能被归类后的查询取代，按实际展示过的请求去重提示。
        const firstDisplay = refreshing && revision.requestId !== appliedRevision.current?.requestId;
        appliedRevision.current = revision;
        if (firstDisplay && revision.createdCount && hasActiveFilters(state) && read.totalCount < (read.counts?.total ?? 0)) {
          toast.show({ title: `新增 ${revision.createdCount} 个收藏，当前筛选会隐藏不符合条件的新增项目。`, sub: '清除筛选可查看全部收藏。' });
        }
      };
      if (initial) {
        const id = targetId ?? view.selectedId;
        const visible = id && read.items.some((item) => item.id === id);
        if (targetId && state.keyword && !visible && read.retainedId !== id) {
          // 候选出现后项目可能改名。去掉旧名称再按同一 ID 核对一次，仍属于本次定位。
          const neutral = { ...state, keyword: '' };
          previousQueryKey.current = uiKey(neutral);
          setKeywordDraft('');
          setUi(neutral);
          return;
        }
        opening.current = false;
        if (id && (visible || read.retainedId === id)) {
          select(id);
          if (!visible) setRetainedId(id);
          setDetailOpen(narrow && (Boolean(targetId) || view.detailOpen));
        } else if (targetId) {
          setMissingTarget(true);
        }
        publish();
      } else if (exact.current && (!selectedIdRef.current || selectedIdRef.current === exact.current)
        && !read.items.some((item) => item.id === exact.current) && read.retainedId !== exact.current) {
        select(null);
        setMissingTarget(true);
        setDetailOpen(false);
        publish();
      } else if (refreshing) {
        const remaining = read.totalCount > read.items.length ? toFilters(state, 0, 1) : undefined;
        await refreshSelection(projectItems(read.items, overridesRef.current, state.reading), isCurrent, publish, start, read.retainedId, remaining);
      } else {
        publish();
      }
    })().catch((reason) => {
      if (!isCurrent()) return;
      if (refreshing) {
        syncPending.current = false;
        setSyncFailed(true);
        setListPhase('idle');
      } else {
        setListPhase('error');
        setListError(describeInvokeError(reason));
      }
    });
    return () => {
      cancelled = true;
    };
  }, [queryKey, listReloadKey, props.starsRevision]);

  useEffect(() => {
    if (narrow) setDetailOpen(false);
  }, [queryKey, narrow]);

  useEffect(() => {
    if (layout === 'wide') setFilterOpen(false);
  }, [layout]);

  useEffect(() => {
    if (!filterOpen) return undefined;
    function onPointer(event: MouseEvent) {
      const target = event.target;
      if (!(target instanceof Node)) return;
      if (filterRootRef.current?.contains(target)) return;
      setFilterOpen(false);
    }
    document.addEventListener('mousedown', onPointer);
    return () => document.removeEventListener('mousedown', onPointer);
  }, [filterOpen]);

  useEffect(() => {
    // use-list-keys 只处理 J/K、T、X、C。`/` 和 U 在这里补上。
    function onKeyDown(event: KeyboardEvent) {
      if (event.isComposing) return;
      const element = event.target instanceof Element ? event.target : null;
      const typing = shouldIgnoreKey({
        tagName: element?.tagName,
        isContentEditable: element instanceof HTMLElement ? element.isContentEditable : false,
        metaKey: event.metaKey,
        ctrlKey: event.ctrlKey,
        altKey: event.altKey,
      });
      if (event.key === '/') {
        if (typing) return;
        event.preventDefault();
        searchRef.current?.focus();
        return;
      }
      if (event.key.toLowerCase() !== 'u' || typing) return;
      const id = selectedIdRef.current;
      if (!id) return;
      event.preventDefault();
      changeReadingRef.current(id, 'in_use');
    }
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, []);

  const hideDetail = layout === 'narrow' && !detailOpen;
  const itemCopy = useItemCopy({ id: selectedId, detail, labelOf, hidden: hideDetail });

  useListKeys({
    ids: items.map((item) => item.id),
    currentId: selectedId,
    onMove: (id) => select(id),
    onStatus: (group) => {
      if (selectedId) void changeReading(selectedId, group);
    },
    onCopy: itemCopy.onCopyCodex,
  });

  function displayedGroup(id: string): ReadingGroup | null {
    if (overridesRef.current[id]) return overridesRef.current[id];
    const raw = serverItemsRef.current.find((item) => item.id === id);
    if (raw) return raw.readingGroup;
    if (detailRef.current?.id === id) return detailRef.current.readingGroup;
    return null;
  }

  function serverGroup(id: string): ReadingGroup | null {
    const raw = serverItemsRef.current.find((item) => item.id === id);
    if (raw) return raw.readingGroup;
    if (detailRef.current?.id === id) return detailRef.current.readingGroup;
    return null;
  }

  function labelOf(id: string): string {
    const raw = serverItemsRef.current.find((item) => item.id === id);
    if (raw) return raw.fullName;
    if (detailRef.current?.id === id) return detailRef.current.fullName;
    return '';
  }

  function writeOverride(id: string, group: ReadingGroup | null) {
    const next = { ...overridesRef.current };
    if (group) next[id] = group;
    else delete next[id];
    overridesRef.current = next;
    setOverrides(next);
  }

  function paintDetail(id: string, group: ReadingGroup) {
    if (detailRef.current?.id !== id) return;
    const next = { ...detailRef.current, readingGroup: group };
    detailRef.current = next;
    setDetail(next);
  }

  async function refreshCounts() {
    // 新标记已写入。若同步的旧列表还在等详情，就按最新标记重读，不能拿旧计数覆盖它。
    if (syncPending.current) {
      listGeneration.current++;
      setListReloadKey((key) => key + 1);
      return;
    }
    const generation = listGeneration.current;
    const page = await listLibraryView(toFilters(uiRef.current, 0, LIBRARY_PAGE_SIZE));
    if (generation !== listGeneration.current) return;
    const read = readLibraryPage(page);
    if (read.counts) setCounts(read.counts);
    resultCountRef.current = read.totalCount;
    setResultCount(read.totalCount);
  }

  function enqueueReading(id: string, task: (opSeq: number) => Promise<void>): Promise<void> {
    const opSeq = (readingSeqRef.current[id] ?? 0) + 1;
    readingSeqRef.current[id] = opSeq;
    const prev = readingChainRef.current[id] ?? Promise.resolve();
    const next = prev.catch(() => undefined).then(() => task(opSeq));
    readingChainRef.current[id] = next;
    return next;
  }

  async function changeReading(id: string, group: ReadingGroup) {
    const previous = displayedGroup(id);
    const server = serverGroup(id);
    if (!previous || previous === group) return;
    const projectName = labelOf(id);
    if (offPage && ui.reading && ui.reading !== group) setRetainedId(null);
    writeOverride(id, group);
    paintDetail(id, group);
    await enqueueReading(id, async (opSeq) => {
      try {
        await setLibraryReading([id], group);
        toast.show({
          title: `已标为「${readingGroupLabel(group)}」`,
          sub: projectName || undefined,
          actions: [{ label: '撤销', onClick: () => { void undoReading(id, previous, group); } }],
        });
        try {
          await refreshCounts();
        } catch (reason) {
          toast.show({ title: describeInvokeError(reason), sub: '状态已经改了，数字可能还没刷新' });
        }
      } catch (reason) {
        if (readingSeqRef.current[id] === opSeq && overridesRef.current[id] === group) {
          writeOverride(id, server && previous === server ? null : previous);
          paintDetail(id, previous);
        }
        toast.show({ title: describeInvokeError(reason) });
      }
    });
  }

  async function undoReading(id: string, previous: ReadingGroup, written: ReadingGroup) {
    writeOverride(id, previous);
    paintDetail(id, previous);
    await enqueueReading(id, async (opSeq) => {
      try {
        await setLibraryReading([id], previous);
        try {
          await refreshCounts();
        } catch (reason) {
          toast.show({ title: describeInvokeError(reason), sub: '已撤销，数字可能还没刷新' });
        }
      } catch (reason) {
        if (readingSeqRef.current[id] === opSeq && overridesRef.current[id] === previous) {
          writeOverride(id, written);
          paintDetail(id, written);
        }
        toast.show({ title: describeInvokeError(reason) });
      }
    });
  }

  async function confirmCard(id: string) {
    try {
      await confirmLibraryCard(id);
      if (detailRef.current?.id === id) {
        const next = { ...detailRef.current, cardReview: 'confirmed' as const };
        detailRef.current = next;
        setDetail(next);
      }
    } catch (reason) {
      toast.show({ title: describeInvokeError(reason) });
    }
  }


  changeReadingRef.current = (id, group) => { void changeReading(id, group); };

  async function loadMore() {
    if (loadingMoreRef.current || noMoreRef.current || listPhase === 'loading' || syncFailed) return;
    const offset = nextPageOffset(serverLoadedRef.current, resultCountRef.current ?? 0, LIBRARY_PAGE_SIZE);
    if (offset == null) return;
    const generation = listGeneration.current;
    const pageIndex = offset / LIBRARY_PAGE_SIZE;
    loadingMoreRef.current = true;
    setLoadingMore(true);
    try {
      const page = await listLibraryView(toFilters(uiRef.current, pageIndex, LIBRARY_PAGE_SIZE));
      if (generation !== listGeneration.current) return;
      const read = readLibraryPage(page);
      const nextLoaded = serverLoadedRef.current + read.items.length;
      expanded.current = nextLoaded;
      serverLoadedRef.current = nextLoaded;
      setServerLoaded(nextLoaded);
      const seen = new Set(serverItemsRef.current.map((item) => item.id));
      const extra = read.items.filter((item) => !seen.has(item.id));
      if (extra.length > 0) {
        emptyAppendPagesRef.current = 0;
        setServerItems((current) => {
          const latest = new Set(current.map((item) => item.id));
          return [...current, ...extra.filter((item) => !latest.has(item.id))];
        });
      } else {
        emptyAppendPagesRef.current += 1;
      }
      if (
        read.items.length < LIBRARY_PAGE_SIZE
        || nextLoaded >= read.totalCount
        || (extra.length === 0 && emptyAppendPagesRef.current >= 2)
      ) {
        noMoreRef.current = true;
        setNoMore(true);
      }
      resultCountRef.current = read.totalCount;
      setResultCount(read.totalCount);
      if (read.counts) setCounts(read.counts);
    } catch (reason) {
      if (generation !== listGeneration.current) return;
      toast.show({ title: describeInvokeError(reason) });
    } finally {
      if (generation === listGeneration.current) {
        loadingMoreRef.current = false;
        setLoadingMore(false);
      }
    }
  }

  function chooseCardState(value: LibraryUiState['cardState']) {
    touchedRef.current = true;
    setCardStateTouched(true);
    setFallbackHint(false);
    setUi((current) => (current.cardState === value ? current : { ...current, cardState: value }));
  }

  function editKeyword(value: string) {
    // 首次定位还在读取时，手动改词应立即取代它，不能让旧结果清空新的输入。
    if (opening.current && targetId && value !== ui.keyword) {
      listGeneration.current++;
      setUi({ ...ui, keyword: value });
    }
    setKeywordDraft(value);
  }

  function clearAll() {
    setKeywordDraft('');
    setUi((current) => clearFilters(current));
  }

  function pickRow(id: string) {
    select(id);
    if (narrow) setDetailOpen(true);
  }

  function addCurrentToSolve(target: LibraryDetail) {
    const { mode } = props.drafts.addDetailToSolveDraft(target);
    toast.show({
      title: mode === 'already' ? '已在当前方案里' : mode === 'appended' ? '已加入当前方案' : '已新建方案并加入',
      sub: target.fullName,
      actions: props.onOpenSolve ? [{ label: '去「找方案」', onClick: () => props.onOpenSolve?.('') }] : undefined,
    });
  }

  const scenarioRows = visibleScenarios(scenarios, counts);
  const formRows = formOptions(counts?.forms);
  const maintenanceRows = maintenanceOptions(counts?.maintenance);
  const readingCounts = readingCountsOf(counts);
  const cardOptions = counts
    ? cardStateOptions(counts.cardState)
    : [
      { value: 'all' as const, label: '全部 …' },
      { value: 'done' as const, label: 'AI 已整理 …' },
      { value: 'pending' as const, label: '待 AI 整理 …' },
    ];
  const totalText = counts && typeof counts.total === 'number' && Number.isFinite(counts.total)
    ? String(counts.total)
    : '…';
  const subtitle = `你收藏的 ${totalText} 个工具，按你能拿它做什么来找。整理好的有中文说明，其余先显示 GitHub 上的原文。`;
  const showFallbackHint = fallbackHint && !cardStateTouched && ui.cardState === 'all';
  const filtersActive = hasActiveFilters(ui);
  // 提示说的是整个资料库还有多少没整理；已经按场景 / 关键词筛窄了，数字对不上，就不提示
  const narrowedDown = Boolean(ui.scenario || ui.reading || ui.form || ui.maintenance || ui.keyword.trim());
  const hint = narrowedDown ? null : automationHint(automation, counts?.cardState?.pending ?? 0);
  const moreOffset = nextPageOffset(serverLoaded, resultCount ?? 0, LIBRARY_PAGE_SIZE);
  const hasMore = moreOffset != null && !noMore;
  const matchedDetail = detail && detail.id === selectedId ? detail : null;
  const shownDetail = matchedDetail
    ? { ...matchedDetail, readingGroup: overrides[matchedDetail.id] ?? matchedDetail.readingGroup }
    : null;
  const detailLoading = Boolean(selectedId) && !shownDetail && !detailError;
  const hideList = layout === 'narrow' && detailOpen;
  // 详情栏要比列表宽或一样宽：封面、标签页、项目说明都在这里，太窄会被裁
  const gridClass = layout === 'wide'
    ? 'grid-cols-[200px_minmax(320px,1fr)_minmax(440px,560px)]'
    : layout === 'medium'
      ? 'grid-cols-[minmax(300px,1fr)_minmax(420px,520px)]'
      : 'grid-cols-1';

  return (
    <section className="flex h-full min-h-0 flex-col gap-3 overflow-auto px-5 pt-4 pb-5 max-[899px]:px-4 max-[899px]:pt-3 max-[899px]:pb-4">
      <PageHeader title="资料库" subtitle={subtitle} />
      <p className="-mt-1 text-xs text-on-surface-variant">场景是自动猜的，可能不准</p>
      <div className="relative z-20 flex shrink-0 flex-wrap items-center gap-3">
        <div className="relative w-full min-[900px]:min-w-[240px] min-[900px]:flex-1">
          <Icon name="search" size={16} className="pointer-events-none absolute top-1/2 left-3 -translate-y-1/2 text-on-surface-variant" />
          <input
            ref={searchRef}
            id="library-search"
            type="text"
            value={keywordDraft}
            onChange={(event) => editKeyword(event.target.value)}
            placeholder="搜工具、说明、关键词"
            aria-label="搜索资料库"
            autoComplete="off"
            className="h-9 w-full rounded-md border border-input bg-card pr-9 pl-9 text-sm text-foreground outline-none placeholder:text-on-surface-variant focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-1 focus-visible:outline-primary"
          />
          {keywordDraft ? (
            <button
              type="button"
              className="absolute top-1/2 right-1.5 grid size-7 -translate-y-1/2 place-items-center rounded-md text-on-surface-variant hover:bg-surface-container-low hover:text-foreground"
              aria-label="清除搜索词"
              title="清除"
              onClick={() => {
                editKeyword('');
                searchRef.current?.focus();
              }}
            >
              <Icon name="close" size={16} />
            </button>
          ) : null}
        </div>
        {layout !== 'wide' ? (
          <div ref={filterRootRef} className="relative">
            <Button
              variant="default"
              aria-expanded={filterOpen}
              aria-controls="library-filters"
              className={cn((ui.scenario || ui.reading || ui.form || ui.maintenance) && 'text-accent-foreground')}
              onClick={() => setFilterOpen((open) => !open)}
            >
              <Icon name="filter_list" size={16} />
              筛选
            </Button>
            {filterOpen ? (
              <div id="library-filters" className="absolute top-full left-0 z-30 mt-2 w-[240px]">
                <Card className="flex max-h-[70vh] flex-col overflow-hidden shadow-lg">
                  {renderFilters()}
                </Card>
              </div>
            ) : null}
          </div>
        ) : null}
        {props.onReturn && <Button variant="default" onClick={props.onReturn}>返回原列表</Button>}
        <Segmented ariaLabel="整理状态" options={cardOptions} value={ui.cardState} onChange={chooseCardState} />
        {filtersActive ? <Button variant="text" onClick={clearAll}>清除筛选</Button> : null}
        <span className="ml-auto text-xs font-medium text-on-surface-variant">{isRelevanceSort(ui) ? '按相关度排序 · ' : null}{resultCount == null ? '…' : resultCount} 个</span>
      </div>
      {missingTarget && !selectedId && <p role="status" className="text-sm text-on-surface-variant">这个项目已不在资料库中，请重新搜索。</p>}
      {syncFailed && (
        <div role="alert" className="flex items-center gap-2 text-sm text-destructive">
          收藏已同步，列表刷新失败。请重试。
          <Button variant="text" onClick={() => setListReloadKey((key) => key + 1)}>重试刷新</Button>
        </div>
      )}
      <AutomationBanner hint={hint} onAction={props.onOpenToolbox} onOpenAiSettings={props.onOpenAiSettings} />
      <div className={cn('grid min-h-[420px] flex-1 gap-3', gridClass)}>
        {layout === 'wide' ? (
          <Card className="flex min-h-0 flex-col overflow-hidden">
            {renderFilters()}
          </Card>
        ) : null}
        <Card className={cn('flex min-h-0 flex-col overflow-hidden', hideList && 'hidden')}>
          {showFallbackHint ? (
            <p className="shrink-0 border-b border-muted px-4 py-2 text-xs text-on-surface-variant">
              还没有 AI 整理好的中文说明，先显示全部收藏。
            </p>
          ) : null}
          <div
            ref={listScrollRef}
            className="min-h-0 flex-1 overflow-auto"
          >
            {renderListBody()}
            {hasMore ? (
              <div className="flex justify-center px-4 py-3">
                <Button variant="default" loading={loadingMore} disabled={listPhase === 'loading' || syncFailed} onClick={() => { void loadMore(); }}>加载更多</Button>
              </div>
            ) : null}
          </div>
          <div className="flex shrink-0 flex-wrap gap-2.5 border-t border-muted px-4 py-2.5 text-xs text-on-surface-variant">
            <span className="inline-flex items-center gap-1"><Kbd>/</Kbd> 搜索</span>
            <span className="inline-flex items-center gap-1"><Kbd>↑</Kbd> / <Kbd>↓</Kbd> 或 <Kbd>J</Kbd> / <Kbd>K</Kbd> 切换</span>
            <span className="inline-flex items-center gap-1"><Kbd>T</Kbd> 想试</span>
            <span className="inline-flex items-center gap-1"><Kbd>U</Kbd> 在用</span>
            <span className="inline-flex items-center gap-1"><Kbd>X</Kbd> 不要了</span>
            <span className="inline-flex items-center gap-1"><Kbd>C</Kbd> 复制给 AI 助手</span>
          </div>
        </Card>
        <Card className={cn('flex min-h-0 flex-col overflow-hidden', hideDetail && 'hidden')}>
          {offPage && <p className="px-4 pt-2 text-xs text-on-surface-variant">当前项目已移到后面的页面，仍为你保留详情。</p>}
          <ItemDetail
            detail={shownDetail}
            loading={detailLoading}
            error={detailError}
            scenarios={scenarios}
            onBack={layout === 'narrow' ? () => setDetailOpen(false) : undefined}
            onRetry={() => select(selectedId)}
            onReadingChange={(group) => { if (selectedId) void changeReading(selectedId, group); }}
            onConfirm={() => { if (selectedId) void confirmCard(selectedId); }}
            onRegenerate={() => { if (selectedId) void regenerateCard(selectedId); }}
            onOpenToolbox={props.onOpenToolbox}
            onOpenAiSettings={props.onOpenAiSettings}
            {...itemCopy}
            onAddToSolve={shownDetail ? () => addCurrentToSolve(shownDetail) : undefined}
          />
        </Card>
      </div>
    </section>
  );

  function renderFilters() {
    return (
      <FilterPanel
        scenarios={scenarioRows}
        scenarioStatus={scenarioStatus}
        scenarioError={scenarioError}
        onRetryScenarios={() => syncFailed ? setListReloadKey((key) => key + 1) : setScenarioReloadKey((key) => key + 1)}
        readingCounts={readingCounts}
        forms={formRows}
        maintenance={maintenanceRows}
        countsKnown={counts != null}
        scenario={ui.scenario}
        reading={ui.reading}
        form={ui.form}
        maintenanceTier={ui.maintenance}
        onScenario={(id) => setUi((current) => toggleScenario(current, id))}
        onReading={(group) => setUi((current) => toggleReading(current, group))}
        onForm={(id) => setUi((current) => toggleForm(current, id))}
        onMaintenance={(tier) => setUi((current) => toggleMaintenance(current, tier))}
      />
    );
  }

  function renderListBody() {
    if (listPhase === 'loading' && serverItems.length === 0) return <ListSkeleton />;
    if (listPhase === 'error' && serverItems.length === 0) {
      return <ListMessage message={listError ?? '资料库没有读出来。'} onRetry={() => setListReloadKey((key) => key + 1)} />;
    }
    if (items.length === 0) {
      // 搜了关键词没搜到，和「点了某个筛选、这一类还没有」不是一回事：后者别说成「没有找到，换个说法试试」
      const empty = libraryEmptyNote(ui);
      return (
        <div className="flex h-full items-center justify-center">
          <EmptyState
            icon={empty.offerSolve ? 'search_off' : 'inbox'}
            title={empty.title}
            description={empty.description ?? undefined}
            action={empty.offerSolve ? (
              <Button variant="default" onClick={() => props.onOpenSolve?.(ui.keyword.trim())}>
                去找方案
              </Button>
            ) : undefined}
          />
        </div>
      );
    }
    return (
      <>
        {listPhase === 'error' && listError ? (
          <ListMessage message={listError} onRetry={() => setListReloadKey((key) => key + 1)} />
        ) : null}
        {items.map((item) => (
          <ItemRow
            key={item.id}
            item={item}
            selected={item.id === selectedId}
            scenarios={scenarios}
            dropHint={DROP_HINT_LIBRARY}
            onSelect={() => pickRow(item.id)}
            onWant={() => void changeReading(item.id, 'want')}
            onDrop={() => void changeReading(item.id, 'dropped')}
          />
        ))}
      </>
    );
  }
}

/** 列表上看到的条目：先套上还没落库的状态，再按当前状态筛选拿掉对不上的。 */
function projectItems(
  items: readonly LibraryItem[],
  overrides: Readonly<Record<string, ReadingGroup>>,
  reading: ReadingGroup | null,
): LibraryItem[] {
  let next = items.slice();
  for (const id of Object.keys(overrides)) {
    const group = overrides[id];
    if (group) next = applyOptimisticReading(next, id, group);
  }
  if (!reading) return next;
  for (const item of [...next]) {
    next = removeIfFilteredOut(next, item.id, reading);
  }
  return next;
}

/** 后端单次最多 200 条。以 80 的整倍数重读已展开的范围，保留下一页的起点。 */
async function readRange(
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

function readLibraryPage(page: Partial<LibraryPageResult> | null | undefined): {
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

function readingCountsOf(counts: LibraryCounts | null): Record<ReadingGroup, number> {
  return {
    unseen: countOf(counts?.reading?.unseen),
    want: countOf(counts?.reading?.want),
    tried: countOf(counts?.reading?.tried),
    in_use: countOf(counts?.reading?.in_use),
    dropped: countOf(counts?.reading?.dropped),
  };
}

function countOf(value: unknown): number {
  return typeof value === 'number' && Number.isFinite(value) ? value : 0;
}

function uiKey(state: LibraryUiState): string {
  return [
    state.scenario ?? '',
    state.reading ?? '',
    state.form ?? '',
    state.maintenance ?? '',
    state.cardState,
    state.keyword,
    state.sort,
  ].join('\u0001');
}

function useMaxWidth(px: number): boolean {
  const query = `(max-width: ${px}px)`;
  const [matches, setMatches] = useState(() => (
    typeof window !== 'undefined' && typeof window.matchMedia === 'function' && window.matchMedia(query).matches
  ));
  useEffect(() => {
    if (typeof window.matchMedia !== 'function') return undefined;
    const media = window.matchMedia(query);
    const apply = () => setMatches(media.matches);
    apply();
    media.addEventListener('change', apply);
    return () => media.removeEventListener('change', apply);
  }, [query]);
  return matches;
}

function ListSkeleton() {
  return (
    <div className="flex flex-col gap-3 px-4 py-4" aria-hidden="true">
      {Array.from({ length: 4 }, (_, index) => (
        <div key={index} className="h-12 animate-pulse rounded-md bg-muted" />
      ))}
    </div>
  );
}

function ListMessage(props: { message: string; onRetry: () => void }) {
  return (
    <div className="flex items-center gap-2 px-4 py-3 text-sm text-destructive">
      <span className="min-w-0 flex-1">{props.message}</span>
      <Button variant="text" onClick={props.onRetry}>重试</Button>
    </div>
  );
}
