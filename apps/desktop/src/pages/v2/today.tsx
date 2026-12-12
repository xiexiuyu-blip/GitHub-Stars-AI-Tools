import { useEffect, useRef, useState } from 'react';
import type { LibraryDetail, LibraryFilters, LibraryItem, ReadingGroup, ScenarioSummary, TodayView } from '@/lib/contracts';
import {
  COPY_FAILED_NOTICE,
  WEEK_NEW_LABEL,
  applyReadingOverrides,
  assembleWeekGroups,
  buildTodayLead,
  codexFallbackText,
  copiedNotice,
  greetingFor,
  itemsForReadingFilter,
  pickReason,
  pickWhyLine,
  readingGroupLabel,
  todayEmptyCopy,
} from '@/lib/item-format';
import {
  confirmLibraryCard,
  copyItemForCodex,
  describeInvokeError,
  getGithubAuthState,
  getTodayView,
  listLibraryView,
  listScenarios,
  setLibraryReading,
} from '@/lib/api';
import { automationHint } from '@/lib/automation-view';
import type { LibraryPreset } from '@/lib/library-filters';
import { useAiAutomation } from '@/hooks/use-ai-automation';
import type { StarsRevision } from '@/hooks/use-stars-workspace';
import { useViewSelection } from '@/hooks/use-view-selection';
import { useRegenerate } from '@/hooks/use-regenerate';
import { useListKeys } from '@/hooks/use-list-keys';
import type { SolveDraftStore } from '@/lib/solve-draft';
import { Button, Card, EmptyState, Kbd, PageHeader, StatCard, useToast } from '@/components/kit';
import { AutomationBanner, ItemDetail, ItemRow, PickCard, scenarioChipsOf } from '@/components/library';
import { cn } from '@/lib/utils';

type TodayPageProps = {
  drafts: SolveDraftStore;
  starsRevision?: StarsRevision | null;
  onOpenLibrary: (preset?: LibraryPreset) => void;
  onOpenCapture: () => void;
  onOpenSolve: () => void;
  /** 去自动整理与备份（开启 / 调整自动整理） */
  onOpenToolbox?: () => void;
  onOpenAiSettings?: () => void;
};

type TodayFilter = 'week' | 'pending' | 'want' | 'in_use';

const FILTER_LABEL: Record<TodayFilter, string> = {
  week: WEEK_NEW_LABEL,
  pending: '待 AI 整理',
  want: '想试',
  in_use: '在用',
};

const FILTER_QUERY: Record<Exclude<TodayFilter, 'week'>, LibraryFilters> = {
  pending: { cardState: 'pending', sort: 'starred', limit: 80 },
  want: { reading: 'want', cardState: 'all' },
  in_use: { reading: 'in_use', cardState: 'all' },
};

function visibleGroups(filter: TodayFilter, today: TodayView | null, filteredItems: LibraryItem[], overrides: Record<string, ReadingGroup>) {
  if (filter === 'week') {
    return assembleWeekGroups(
      applyReadingOverrides(today?.picks ?? [], overrides),
      applyReadingOverrides(today?.weekNew ?? [], overrides),
    );
  }
  const items = applyReadingOverrides(filteredItems, overrides);
  return { picks: [], rest: filter === 'pending' ? items : itemsForReadingFilter(items, filter) };
}

export function TodayPage(props: TodayPageProps) {
  const toast = useToast();
  const { status: automation } = useAiAutomation();
  const regenerateCard = useRegenerate(props.onOpenToolbox);
  const listScrollRef = useRef<HTMLDivElement | null>(null);
  const [name, setName] = useState('');
  const [phase, setPhase] = useState<'loading' | 'ready' | 'error'>('loading');
  const [loadError, setLoadError] = useState<string | null>(null);
  const [today, setToday] = useState<TodayView | null>(null);
  const [readingCounts, setReadingCounts] = useState<{ want: number; inUse: number } | null>(null);
  const [scenarios, setScenarios] = useState<ScenarioSummary[]>([]);
  const [filter, setFilter] = useState<TodayFilter>('week');
  const [filteredItems, setFilteredItems] = useState<LibraryItem[]>([]);
  const [listPhase, setListPhase] = useState<'idle' | 'loading' | 'error'>('idle');
  const [listError, setListError] = useState<string | null>(null);
  const [syncFailed, setSyncFailed] = useState(false);
  const appliedRevision = useRef(props.starsRevision);
  const lastRevision = useRef(props.starsRevision);
  const [overrides, setOverrides] = useState<Record<string, ReadingGroup>>({});
  const [narrow, setNarrow] = useState(false);
  const [detailOpen, setDetailOpen] = useState(false);
  const [listReloadKey, setListReloadKey] = useState(0);
  const overridesRef = useRef(overrides);
  overridesRef.current = overrides;
  const filterRef = useRef(filter);
  const { picks, rest } = visibleGroups(filter, today, filteredItems, overrides);
  const ordered = [...picks, ...rest];
  const { selectedId, select, detail, setDetail, detailError, snapshotSelection, refreshSelection, offPage, setRetainedId } = useViewSelection(ordered, listScrollRef);

  useEffect(() => {
    const media = window.matchMedia('(max-width: 899px)');
    const apply = () => setNarrow(media.matches);
    apply();
    media.addEventListener('change', apply);
    return () => media.removeEventListener('change', apply);
  }, []);

  useEffect(() => {
    let cancelled = false;
    void listScenarios().then((items) => {
      if (!cancelled) setScenarios(items);
    }).catch(() => {
      if (!cancelled) setScenarios([]);
    });
    void getGithubAuthState().then((state) => {
      if (cancelled) return;
      const display = state.user?.name?.trim() || state.user?.login?.trim() || '';
      setName(display);
    }).catch(() => {
      if (!cancelled) setName('');
    });
    return () => {
      cancelled = true;
    };
  }, []);

  useEffect(() => {
    const revision = props.starsRevision;
    const refreshing = revision != null && revision !== appliedRevision.current;
    const newCommit = revision != null && revision !== lastRevision.current;
    lastRevision.current = revision;
    const filterChanged = filterRef.current !== filter;
    filterRef.current = filter;
    if (filterChanged) {
      setRetainedId(null);
      setFilteredItems([]);
    }
    let cancelled = false;
    setSyncFailed(false);
    setListError(null);
    setListPhase(filter === 'week' ? 'idle' : 'loading');
    const reloadToday = !today || !filterChanged || refreshing;
    if (reloadToday) {
      setPhase('loading');
      setLoadError(null);
    }
    void (async () => {
      const start = snapshotSelection();
      const selectedId = refreshing && !filterChanged ? start.id ?? undefined : undefined;
      const filtered = filter === 'week' ? null : listLibraryView({ ...FILTER_QUERY[filter], selectedId });
      // 阅读状态统计会忽略自身的筛选。待整理列表有额外的卡片条件，仍需单读全库统计。
      const counts = !reloadToday ? null : filter === 'want' || filter === 'in_use'
        ? filtered : listLibraryView({ cardState: 'all', limit: 1 });
      const [view, page, countsPage] = await Promise.all([
        newCommit ? revision.today : reloadToday ? getTodayView() : today,
        filtered,
        counts,
      ]);
      if (cancelled) return;
      const rows = page?.items ?? [];
      const publish = () => {
        if (countsPage) {
          setToday(view);
          setReadingCounts({
            want: countsPage.counts?.reading?.want ?? 0,
            inUse: countsPage.counts?.reading?.in_use ?? 0,
          });
          setPhase('ready');
        }
        setFilteredItems(rows);
        setListPhase('idle');
        // 首轮查询可能被归类后的查询取代，按实际展示过的请求去重提示。
        const firstDisplay = refreshing && revision.requestId !== appliedRevision.current?.requestId;
        appliedRevision.current = revision;
        if (firstDisplay && revision.createdCount && filter !== 'week') {
          toast.show({ title: `新增 ${revision.createdCount} 个收藏，当前筛选只显示「${FILTER_LABEL[filter]}」。` });
        }
      };
      if (refreshing) {
        const groups = visibleGroups(filter, view, rows, overridesRef.current);
        const remaining = filter !== 'week' && page && page.totalCount > rows.length ? FILTER_QUERY[filter] : undefined;
        await refreshSelection([...groups.picks, ...groups.rest], () => !cancelled, publish, start, page?.retainedId, remaining);
      } else {
        publish();
      }
    })().catch((reason) => {
      if (cancelled) return;
      if (refreshing) {
        setPhase('ready');
        setListPhase('idle');
        setSyncFailed(true);
      } else if (filter === 'week' && today) {
        setPhase('ready');
        toast.show({ title: describeInvokeError(reason), sub: '状态已经改了，数字可能还没刷新' });
      } else if (filter === 'week') {
        setPhase('error');
        setLoadError(describeInvokeError(reason));
      } else {
        setListPhase('error');
        setListError(describeInvokeError(reason));
      }
    });
    return () => { cancelled = true; };
  }, [filter, listReloadKey, props.starsRevision]);

  function findRaw(id: string): LibraryItem | null {
    const pools = [...(today?.picks ?? []), ...(today?.weekNew ?? []), ...filteredItems];
    return pools.find((item) => item.id === id) ?? null;
  }

  function displayedGroup(id: string): ReadingGroup | null {
    if (overrides[id]) return overrides[id];
    const raw = findRaw(id);
    if (raw) return raw.readingGroup;
    if (detail?.id === id) return detail.readingGroup;
    return null;
  }

  function labelOf(id: string): string {
    const raw = findRaw(id);
    if (raw) return raw.fullName;
    if (detail?.id === id) return detail.fullName;
    return '';
  }

  const readingSeqRef = useRef<Record<string, number>>({});
  const readingChainRef = useRef<Record<string, Promise<void>>>({});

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
    const server = findRaw(id)?.readingGroup ?? (detail?.id === id ? detail.readingGroup : null);
    if (!previous || previous === group) return;
    const projectName = labelOf(id);
    setOverrides((current) => ({ ...current, [id]: group }));
    setDetail((current) => (current && current.id === id ? { ...current, readingGroup: group } : current));
    await enqueueReading(id, async (opSeq) => {
      try {
        await setLibraryReading([id], group);
        toast.show({
          title: `已标为「${readingGroupLabel(group)}」`,
          sub: projectName || undefined,
          actions: [{ label: '撤销', onClick: () => { void undoReading(id, previous, group); } }],
        });
        setRetainedId(null);
        setListReloadKey((key) => key + 1);
      } catch (reason) {
        if (readingSeqRef.current[id] === opSeq) {
          setOverrides((current) => {
            if (current[id] !== group) return current;
            const next = { ...current };
            if (server && previous === server) delete next[id];
            else next[id] = previous;
            return next;
          });
          setDetail((current) => (current && current.id === id ? { ...current, readingGroup: previous } : current));
        }
        toast.show({ title: describeInvokeError(reason) });
      }
    });
  }

  async function undoReading(id: string, previous: ReadingGroup, written: ReadingGroup) {
    setOverrides((current) => ({ ...current, [id]: previous }));
    setDetail((current) => (current && current.id === id ? { ...current, readingGroup: previous } : current));
    await enqueueReading(id, async (opSeq) => {
      try {
        await setLibraryReading([id], previous);
        setRetainedId(null);
        setListReloadKey((key) => key + 1);
      } catch (reason) {
        if (readingSeqRef.current[id] === opSeq) {
          setOverrides((current) => (current[id] === previous ? { ...current, [id]: written } : current));
          setDetail((current) => (current && current.id === id ? { ...current, readingGroup: written } : current));
        }
        toast.show({ title: describeInvokeError(reason) });
      }
    });
  }

  async function writeClipboard(text: string): Promise<boolean> {
    try {
      if (!navigator.clipboard?.writeText) throw new Error('clipboard');
      await navigator.clipboard.writeText(text);
      return true;
    } catch {
      toast.show({ title: COPY_FAILED_NOTICE });
      return false;
    }
  }

  async function copyForCodex(id: string) {
    const projectName = labelOf(id);
    let text = '';
    try {
      text = await copyItemForCodex(id);
    } catch (reason) {
      const message = describeInvokeError(reason);
      if (message.includes('这个功能还没接上') && detail?.id === id) {
        text = codexFallbackText(detail);
      } else {
        toast.show({ title: message });
        return;
      }
    }
    const copied = await writeClipboard(text);
    if (copied) toast.show({ title: copiedNotice('install'), sub: projectName || undefined });
  }

  async function confirmCard(id: string) {
    try {
      await confirmLibraryCard(id);
      setDetail((current) => (current && current.id === id ? { ...current, cardReview: 'confirmed' } : current));
    } catch (reason) {
      toast.show({ title: describeInvokeError(reason) });
    }
  }


  useListKeys({
    ids: ordered.map((item) => item.id),
    currentId: selectedId,
    onMove: (id) => select(id),
    onStatus: (group) => {
      if (selectedId) void changeReading(selectedId, group);
    },
    onCopy: () => {
      if (selectedId) void copyForCodex(selectedId);
    },
  });

  function choose(next: TodayFilter) {
    setFilter(next);
    if (listScrollRef.current) listScrollRef.current.scrollTop = 0;
    if (narrow) setDetailOpen(false);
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
      actions: [{ label: '去「找方案」', onClick: props.onOpenSolve }],
    });
  }

  const subtitle = !today && phase === 'loading'
    ? '正在整理今天的清单…'
    : !today && phase === 'error'
      ? '今天的清单没有读出来。'
      : today
        ? buildTodayLead(today.counts?.weekNew ?? 0, filter === 'week' ? picks.length : visibleGroups('week', today, [], overrides).picks.length)
        : '正在整理今天的清单…';
  const matchedDetail = detail && detail.id === selectedId ? detail : null;
  const shownDetail = matchedDetail
    ? { ...matchedDetail, readingGroup: overrides[matchedDetail.id] ?? matchedDetail.readingGroup }
    : null;
  const detailLoading = Boolean(selectedId) && !shownDetail && !detailError;
  const hideList = narrow && detailOpen;
  const hideDetail = narrow && !detailOpen;
  const empty = todayEmptyCopy(filter);
  const hint = automationHint(automation, today?.counts?.cardsPending ?? 0);
  // 统计卡上写的是全部，列表最多列一屏：差多少就老实说，并给一个去资料库看全部的入口
  const listedTotal = filter === 'pending'
    ? today?.counts?.cardsPending ?? 0
    : filter === 'want'
      ? readingCounts?.want ?? 0
      : filter === 'in_use'
        ? readingCounts?.inUse ?? 0
        : 0;
  const viewAllPreset: LibraryPreset | null = filter === 'pending'
    ? { cardState: 'pending' }
    : filter === 'want'
      ? { reading: 'want' }
      : filter === 'in_use'
        ? { reading: 'in_use' }
        : null;
  const hiddenCount = viewAllPreset ? Math.max(0, listedTotal - ordered.length) : 0;

  const greeting = greetingFor(new Date().getHours());

  return (
    <section className="flex h-full min-h-0 flex-col gap-3 overflow-auto px-5 pt-4 pb-5 max-[899px]:px-4 max-[899px]:pt-3 max-[899px]:pb-4">
      <PageHeader title={name ? `${greeting}，${name}` : greeting} subtitle={subtitle} />
      <div className="grid shrink-0 grid-cols-2 gap-3 min-[900px]:grid-cols-4">
        <StatCard label={WEEK_NEW_LABEL} value={today ? (today.counts?.weekNew ?? 0) : '…'} icon="auto_awesome" tone="blue" active={filter === 'week'} onClick={() => choose('week')} />
        <StatCard label="待 AI 整理" hint="还没有中文说明的收藏" value={today ? (today.counts?.cardsPending ?? 0) : '…'} icon="hourglass_top" tone="amber" active={filter === 'pending'} onClick={() => choose('pending')} />
        <StatCard label="想试" hint="你标的" value={readingCounts ? readingCounts.want : '…'} icon="bookmark" tone="violet" active={filter === 'want'} onClick={() => choose('want')} />
        <StatCard label="在用" hint="你标的" value={readingCounts ? readingCounts.inUse : '…'} icon="task_alt" tone="green" active={filter === 'in_use'} onClick={() => choose('in_use')} />
      </div>
      {syncFailed && (
        <div role="alert" className="flex items-center gap-2 text-sm text-destructive">
          收藏已同步，列表刷新失败。请重试。
          <Button variant="text" onClick={() => setListReloadKey((key) => key + 1)}>重试刷新</Button>
        </div>
      )}
      <AutomationBanner hint={hint} onAction={props.onOpenToolbox} onOpenAiSettings={props.onOpenAiSettings} />
      {/* 窗口矮的时候整页滚动，不要把列表和详情压成一条缝：下面这一块至少 420px 高 */}
      <div className="grid min-h-[420px] flex-1 grid-cols-1 gap-3 min-[900px]:grid-cols-[minmax(340px,460px)_minmax(0,1fr)]">
        <Card className={cn('flex min-h-0 flex-col overflow-hidden', hideList && 'hidden')}>
          <div ref={listScrollRef} className="min-h-0 flex-1 overflow-auto py-1">
            {renderListBody()}
          </div>
          <div className="flex shrink-0 flex-wrap gap-2.5 border-t border-muted px-4 py-2.5 text-xs text-on-surface-variant">
            <span className="inline-flex items-center gap-1"><Kbd>↑</Kbd> / <Kbd>↓</Kbd> 或 <Kbd>J</Kbd> / <Kbd>K</Kbd> 切换</span>
            <span className="inline-flex items-center gap-1"><Kbd>T</Kbd> 想试</span>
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
            onBack={narrow ? () => setDetailOpen(false) : undefined}
            onRetry={() => select(selectedId)}
            onReadingChange={(group) => { if (selectedId) void changeReading(selectedId, group); }}
            onConfirm={() => { if (selectedId) void confirmCard(selectedId); }}
            onRegenerate={() => { if (selectedId) void regenerateCard(selectedId); }}
            onOpenToolbox={props.onOpenToolbox}
            onOpenAiSettings={props.onOpenAiSettings}
            onCopyCodex={() => { if (selectedId) void copyForCodex(selectedId); }}
            onAddToSolve={shownDetail ? () => addCurrentToSolve(shownDetail) : undefined}
            onCopyHow={(text) => {
              void writeClipboard(text).then((copied) => {
                if (copied) toast.show({ title: '已复制' });
              });
            }}
            onCopyPrompt={(text, kind) => {
              void writeClipboard(text).then((copied) => {
                if (copied) toast.show({ title: copiedNotice(kind) });
              });
            }}
          />
        </Card>
      </div>
    </section>
  );

  function renderListBody() {
    if (filter === 'week' && !today && phase === 'loading') return <ListSkeleton />;
    if (filter === 'week' && !today && phase === 'error') {
      return <ListMessage message={loadError ?? '今天的清单没有读出来。'} onRetry={() => setListReloadKey((key) => key + 1)} />;
    }
    if (filter !== 'week' && listPhase === 'loading' && filteredItems.length === 0) return <ListSkeleton />;
    if (filter !== 'week' && listPhase === 'error' && ordered.length === 0) {
      return <ListMessage message={listError ?? '这个列表没有读出来。'} onRetry={() => setListReloadKey((key) => key + 1)} />;
    }
    if (ordered.length === 0) {
      return (
        <div className="flex h-full items-center justify-center">
          <EmptyState icon="inbox" title={empty.title} description={empty.description} />
        </div>
      );
    }
    return (
      <>
        {filter !== 'week' && listPhase === 'error' && listError ? (
          <ListMessage message={listError} onRetry={() => setListReloadKey((key) => key + 1)} />
        ) : null}
        {picks.length > 0 ? (
          <>
            <GroupHeader title="今天值得先看" count={picks.length} hint="还没看过的收藏里，优先挑和小红书、公众号、抖音等场景有关的" />
            {picks.map((item) => (
              <PickCard
                key={item.id}
                item={item}
                selected={item.id === selectedId}
                why={pickWhyLine(item)}
                reason={pickReason(scenarioChipsOf(item, scenarios).map((scenario) => scenario.nameZh))}
                scenarios={scenarios}
                onSelect={() => pickRow(item.id)}
                onWant={() => void changeReading(item.id, 'want')}
                onDrop={() => void changeReading(item.id, 'dropped')}
              />
            ))}
          </>
        ) : null}
        {rest.length > 0 ? (
          <>
            <GroupHeader title={FILTER_LABEL[filter]} count={rest.length} />
            {rest.map((item) => (
              <ItemRow
                key={item.id}
                item={item}
                selected={item.id === selectedId}
                scenarios={scenarios}
                onSelect={() => pickRow(item.id)}
                onWant={() => void changeReading(item.id, 'want')}
                onDrop={() => void changeReading(item.id, 'dropped')}
              />
            ))}
          </>
        ) : null}
        {hiddenCount > 0 && viewAllPreset ? (
          <button
            type="button"
            className="mx-3 my-2.5 flex w-[calc(100%-24px)] items-center justify-between rounded-lg border border-dashed border-border px-3.5 py-2.5 text-left text-sm text-on-surface-variant hover:bg-surface-container-low"
            onClick={() => props.onOpenLibrary(viewAllPreset)}
          >
            <span>这里只列了前 {ordered.length} 个，还有 {hiddenCount} 个</span>
            <span className="shrink-0 text-accent-foreground">去资料库看全部 →</span>
          </button>
        ) : null}
      </>
    );
  }
}

function GroupHeader(props: { title: string; count: number; hint?: string }) {
  return (
    <div className="flex flex-wrap items-baseline gap-x-2 gap-y-0.5 px-4 pt-3.5 pb-1.5">
      <span className="text-[15px] font-semibold text-foreground">{props.title}</span>
      <span className="text-xs font-medium text-on-surface-variant">{props.count}</span>
      {props.hint ? <span className="text-xs text-subtle">{props.hint}</span> : null}
    </div>
  );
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
