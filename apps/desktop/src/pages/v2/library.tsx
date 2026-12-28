import { useEffect, useLayoutEffect, useRef, useState } from 'react';
import type { LibraryCounts, LibraryDetail, ReadingGroup } from '@/lib/contracts';
import { DROP_HINT_LIBRARY } from '@/lib/item-format';
import { confirmLibraryCard, describeInvokeError } from '@/lib/api';
import {
  cardStateOptions, formOptions, hasActiveFilters, isRelevanceSort, libraryEmptyNote, maintenanceOptions,
  toggleTag, toggleForm, toggleMaintenance, toggleReading, toggleScenario, visibleScenarios,
} from '@/lib/library-filters';
import { automationHint } from '@/lib/automation-view';
import type { SolveDraftStore } from '@/lib/solve-draft';
import { useAiAutomation } from '@/hooks/use-ai-automation';
import { useLibraryQuery, type LibraryQueryProps } from '@/hooks/use-library-query';
import { useItemCopy } from '@/hooks/use-item-copy';
import { useRegenerate } from '@/hooks/use-regenerate';
import { ignoreListEvent, useListKeys } from '@/hooks/use-list-keys';
import { Button, EmptyState, Kbd, Segmented, useToast } from '@/components/kit';
import { DetailBack } from '@/components/library/detail-back';
import { AutomationBanner, ItemDetail, ItemRow } from '@/components/library';
import { onTrialSaved } from '@/components/library/trial-record';
import { FilterPanel } from '@/components/library/filter-panel';
import { Icon } from '@/components/ui/icon';
import { cn } from '@/lib/utils';

type LibraryPageProps = LibraryQueryProps & {
  drafts: SolveDraftStore;
  onReturn?: () => void;
  onOpenLocal?: (id:string) => void;
  returnLabel?: string;
  onOpenSolve?: (query: string) => void;
  /** 去工具箱（开启 / 调整 AI 自动整理） */
  onOpenToolbox?: () => void;
  onOpenAiSettings?: () => void;
};

export function LibraryPage(props: LibraryPageProps) {
  const toast = useToast();
  const { status: automation } = useAiAutomation();
  const regenerateCard = useRegenerate(props.onOpenToolbox);
  const listScrollRef = useRef<HTMLDivElement | null>(null);
  const [filterOpen, setFilterOpen] = useState(false);
  const [shortcutsOpen, setShortcutsOpen] = useState(false);
  const [editingSearch, setEditingSearch] = useState(false);
  const searchRef = useRef<HTMLInputElement>(null);
  const filterRootRef = useRef<HTMLDivElement>(null);
  const belowFilter = useMedia('(max-width: 1099px)');
  const narrow = useMedia('(max-width: 899px)');
  const layout = narrow ? 'narrow' : belowFilter ? 'medium' : 'wide';
  const {
    ui, setUi, keywordDraft, editKeyword, clearAll, chooseCardState, showFallbackHint,
    scenarios, scenarioStatus, scenarioError, retryScenarios, page, hasMore, reload, loadMore, items, missingTarget, detailOpen, setDetailOpen,
    selectManually, pickRow, selectedId, selectedIdRef, select, detail, setDetail, detailRef, detailError,
    offPage, shownDetail, progress, findItem,
  } = useLibraryQuery(props, listScrollRef, narrow);
  const { items: serverItems, counts, total: resultCount, phase: listPhase, listError, refreshError, loadingMore } = page;

  useEffect(() => onTrialSaved(({ accountId, connected }, tagsChanged) => {
    if (tagsChanged && (connected ? accountId : null) === props.accountId) reload();
  }), [props.accountId, reload]);

  useEffect(() => {
    if (layout === 'wide') setFilterOpen(false);
  }, [layout]);

  useLayoutEffect(() => {
    const root = filterRootRef.current;
    const panel = root?.querySelector<HTMLElement>('#library-filters');
    const section = root?.closest('section');
    if (!filterOpen || !root || !panel || !section) return;
    function fit() {
      if (!panel || !section || !root) return;
      // 可用高度受更新提示、信息栏、底部导航和缩放影响，取工作区的实际下边界。
      const area = section.getBoundingClientRect();
      const rect = root.getBoundingClientRect();
      panel.style.maxHeight = Math.max(0, area.bottom - rect.bottom - 16) + 'px';
      panel.style.left = Math.min(0, area.right - rect.left - panel.offsetWidth - 8) + 'px';
    }
    function onPointer(event: MouseEvent) {
      if (event.target instanceof Node && !root?.contains(event.target)) setFilterOpen(false);
    }
    function onEscape(event: KeyboardEvent) {
      if (event.key !== 'Escape' || event.defaultPrevented || event.isComposing || event.keyCode === 229 ||
          document.querySelector('dialog[open], [role="dialog"], [aria-modal="true"]')) return;
      event.preventDefault();
      setFilterOpen(false);
      root?.querySelector<HTMLButtonElement>('[aria-controls="library-filters"]')?.focus();
    }
    fit();
    const observer = new ResizeObserver(fit);
    observer.observe(section);
    if (root.parentElement) observer.observe(root.parentElement);
    document.addEventListener('pointerdown', onPointer);
    document.addEventListener('keydown', onEscape);
    return () => {
      observer.disconnect();
      document.removeEventListener('pointerdown', onPointer);
      document.removeEventListener('keydown', onEscape);
    };
  }, [filterOpen]);

  useEffect(() => {
    function onKeyDown(event: KeyboardEvent) {
      if (event.key !== '/' || event.repeat || ignoreListEvent(event)) return;
      event.preventDefault();
      searchRef.current?.focus();
    }
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, []);

  const hideDetail = layout === 'narrow' && !detailOpen;
  const itemCopy = useItemCopy({ id: selectedId, detail, labelOf, hidden: hideDetail });

  useListKeys({
    list: listScrollRef,
    ids: items.map((item) => item.id),
    currentId: selectedId,
    onMove: selectManually,
    onStatus: (group) => {
      if (selectedId) void changeReading(selectedId, group);
    },
    onCopy: itemCopy.onCopyCodex,
  });

  function labelOf(id: string) {
    return findItem(id)?.fullName ?? '';
  }

  function changeReading(id: string, group: ReadingGroup) {
    const item = findItem(id);
    if (item) props.reading.write(id, item.fullName, item.readingGroup, group);
  }

  async function confirmCard(id: string) {
    try {
      await confirmLibraryCard(id);
      if (detailRef.current?.id === id) {
        const next = { ...detailRef.current, cardReview: 'confirmed' as const };
        detailRef.current = next;
        setDetail(next);
        progress?.refresh?.();
      }
    } catch (reason) {
      toast.show({ tone: 'error', title: describeInvokeError(reason) });
    }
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
  const filtersActive = hasActiveFilters(ui);
  // 提示说的是整个资料库还有多少没整理；已经按场景 / 关键词筛窄了，数字对不上，就不提示
  const narrowedDown = Boolean(ui.tag || ui.scenario || ui.reading || ui.form || ui.maintenance || ui.keyword.trim());
  const hint = narrowedDown ? null : automationHint(automation, counts?.cardState?.pending ?? 0);
  const detailLoading = Boolean(selectedId) && !shownDetail && !detailError;
  const hideList = layout === 'narrow' && detailOpen;
  const emptyWorkspace = listPhase !== 'loading' && items.length === 0 && !selectedId && !detailLoading && !shownDetail;
  // 详情栏要比列表宽或一样宽：封面、标签页、项目说明都在这里，太窄会被裁
  const gridClass = emptyWorkspace
    ? layout === 'wide'
      ? 'grid-cols-[208px_minmax(0,1fr)]'
      : 'grid-cols-1'
    : layout === 'wide'
      ? 'grid-cols-[208px_minmax(320px,1fr)_minmax(440px,560px)]'
      : layout === 'medium'
        ? 'grid-cols-[minmax(300px,1fr)_minmax(420px,520px)]'
        : 'grid-cols-1';

  const compact = useMedia('(max-height: 490px)');
  const automationHintPanel = hint ? (
    <div className="shrink-0 border-b border-border px-3 py-2">
      <AutomationBanner hint={hint} onAction={props.onOpenToolbox} onOpenAiSettings={props.onOpenAiSettings} />
    </div>
  ) : null;
  const keyboard = !emptyWorkspace ? (
    <div className="shrink-0 border-t border-border bg-surface-container-lowest px-3 py-1.5 text-xs text-on-surface-variant">
      <button
        type="button"
        aria-expanded={shortcutsOpen}
        className="inline-flex h-7 items-center gap-1 rounded px-1.5 text-xs text-on-surface-variant hover:bg-muted hover:text-foreground"
        onClick={() => setShortcutsOpen((open) => !open)}
      >
        <Icon name="keyboard" size={14} />
        <span>快捷键</span>
        <Icon name={shortcutsOpen ? 'expand_less' : 'expand_more'} size={14} />
      </button>
      {shortcutsOpen ? (
        <div className="mt-1 flex flex-wrap gap-2.5 px-1 pb-1">
          <span className="inline-flex items-center gap-1"><Kbd>/</Kbd> 搜索</span>
          <span className="inline-flex items-center gap-1"><Kbd>↑</Kbd> / <Kbd>↓</Kbd> 或 <Kbd>J</Kbd> / <Kbd>K</Kbd> 切换</span>
          <span className="inline-flex items-center gap-1"><Kbd>T</Kbd> 想试</span>
          <span className="inline-flex items-center gap-1"><Kbd>U</Kbd> 标记为在用</span>
          <span className="inline-flex items-center gap-1"><Kbd>X</Kbd> 不要了</span>
          <span className="inline-flex items-center gap-1"><Kbd>C</Kbd> 复制给 AI 助手</span>
        </div>
      ) : null}
    </div>
  ) : null;

  return (
    <section className={cn('grid h-full min-h-0 overflow-hidden bg-background', gridClass)}>
      {layout === 'wide' ? (
        <aside className="flex min-h-0 flex-col overflow-hidden border-r border-border bg-surface-container-lowest">
          {renderFilters()}
        </aside>
      ) : null}
      <div className={cn('flex min-h-0 flex-col overflow-hidden bg-background', !emptyWorkspace && layout !== 'narrow' && 'border-r border-border', hideList && 'hidden')}>
        <header className={cn('sticky top-0 z-20 flex shrink-0 flex-col border-b border-border bg-background/95 px-4 backdrop-blur-sm', compact?'gap-1 py-1':'gap-2 py-2.5')}>
          <div className="flex min-h-7 flex-wrap items-center gap-2">
            <h1 className="text-[15px] font-semibold tracking-tight text-foreground">资料库</h1>
            <span className="text-xs text-on-surface-variant tabular-nums">{totalText} 个收藏</span>
            {props.onReturn ? (
              <Button variant="default" size="sm" onClick={props.onReturn}>
                {props.returnLabel && <span aria-hidden="true">← </span>}
                {props.returnLabel ?? '返回原列表'}
              </Button>
            ) : null}
            <span className="ml-auto text-xs font-medium text-on-surface-variant tabular-nums">
              {isRelevanceSort(ui) ? '按相关度排序 · ' : null}
              {resultCount == null ? '…' : resultCount} 个
            </span>
          </div>
          <div className="flex flex-wrap items-center gap-2">
            <div className="relative min-w-[180px] flex-1">
              <Icon name="search" size={16} className="pointer-events-none absolute top-1/2 left-2.5 -translate-y-1/2 text-on-surface-variant" />
              <input
                ref={searchRef}
                id="library-search"
                type="text"
                value={keywordDraft}
                data-palette-enabled={!editingSearch}
                onBlur={() => setEditingSearch(false)}
                onChange={(event) => {
                  setEditingSearch(true);
                  editKeyword(event.target.value);
                }}
                placeholder="搜工具、说明、关键词"
                aria-label="搜索资料库"
                autoComplete="off"
                className="h-8 w-full rounded-md border border-input bg-card pr-8 pl-8 text-[13px] text-foreground outline-none placeholder:text-on-surface-variant focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-1 focus-visible:outline-primary"
              />
              {keywordDraft ? (
                <button
                  type="button"
                  className="absolute top-1/2 right-1 grid size-6 -translate-y-1/2 place-items-center rounded text-on-surface-variant hover:bg-surface-container-low hover:text-foreground"
                  aria-label="清除搜索词"
                  title="清除"
                  onClick={() => {
                    editKeyword('');
                    searchRef.current?.focus();
                  }}
                >
                  <Icon name="close" size={15} />
                </button>
              ) : null}
            </div>
            {layout !== 'wide' ? (
              <div ref={filterRootRef} className="relative">
                <Button
                  variant="default"
                  size="sm"
                  aria-expanded={filterOpen}
                  aria-controls="library-filters"
                  className={cn((ui.tag || ui.scenario || ui.reading || ui.form || ui.maintenance) && 'text-accent-foreground')}
                  onClick={() => setFilterOpen((open) => !open)}
                >
                  <Icon name="filter_list" size={15} />
                  筛选
                </Button>
                {filterOpen ? (
                  <div id="library-filters" className="absolute top-full left-0 z-30 mt-2 flex w-[240px] flex-col overflow-hidden rounded-lg border border-border bg-card shadow-lg">
                    {renderFilters()}
                  </div>
                ) : null}
              </div>
            ) : null}
            <label className="flex shrink-0 items-center gap-1 text-xs text-on-surface-variant">
              排序
              <select
                className="h-8 rounded-md border border-input bg-card px-2 text-xs text-foreground outline-none focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-1 focus-visible:outline-primary"
                aria-label="排序"
                value={ui.sort}
                onChange={(event) => {
                  const value = event.currentTarget.value;
                  if (value === 'auto' || value === 'stars' || value === 'starred' || value === 'updated')
                    setUi((prev) => ({ ...prev, sort: value }));
                }}
              >
                <option value="auto">{ui.keyword.trim() ? '相关度' : '自动（最新收藏）'}</option>
                <option value="starred">最新收藏</option>
                <option value="stars">星标最多</option>
                <option value="updated">最近更新</option>
              </select>
            </label>
          </div>
          <div className="flex flex-wrap items-center gap-2">
            <Segmented ariaLabel="整理状态" options={cardOptions} value={ui.cardState} onChange={chooseCardState} />
            {filtersActive ? <Button variant="text" size="sm" className="h-7 px-2 text-xs" onClick={clearAll}>清空筛选</Button> : null}
          </div>
        </header>
        {missingTarget && !selectedId && (
          <p role="status" className="shrink-0 border-b border-border bg-muted/40 px-4 py-2 text-[13px] text-on-surface-variant">
            这个项目已不在资料库中，请重新搜索。
          </p>
        )}
        {refreshError && (
          <div role="alert" className="flex shrink-0 items-center gap-2 border-b border-border bg-destructive/5 px-4 py-2 text-[13px] text-destructive">
            {refreshError}
            <Button variant="text" size="sm" onClick={reload}>重试刷新</Button>
          </div>
        )}
        {!compact && automationHintPanel}
        {showFallbackHint ? (
          <p className="shrink-0 border-b border-muted px-4 py-2 text-xs text-on-surface-variant">
            还没有 AI 整理好的中文说明，先显示全部收藏。
          </p>
        ) : null}
        <div
          ref={listScrollRef}
          tabIndex={-1}
          className="min-h-0 flex-1 overflow-auto"
        >
          {renderListBody()}
          {compact && automationHintPanel}
          {compact && keyboard}
          {hasMore ? (
            <div className="flex justify-center px-4 py-3">
              <Button variant="default" loading={loadingMore} disabled={listPhase === 'loading' || Boolean(refreshError)} onClick={() => { void loadMore(); }}>加载更多</Button>
            </div>
          ) : null}
        </div>
        {!compact && keyboard}
      </div>
      {!emptyWorkspace ? (
        <div className={cn('flex min-h-0 flex-col overflow-hidden bg-card', hideDetail && 'hidden')}>
          {hideList ? (
            <div className="sticky top-0 z-30 flex items-center gap-2 border-b border-border bg-card">
              <div className="min-w-0 flex-1">
                <DetailBack onBack={() => setDetailOpen(false)} list={listScrollRef} title={shownDetail?.fullName} />
              </div>
              {props.onReturn ? (
                <Button variant="default" size="sm" className="mr-3 shrink-0" onClick={props.onReturn}>
                  {props.returnLabel && <span aria-hidden="true">← </span>}
                  {props.returnLabel ?? '返回原列表'}
                </Button>
              ) : null}
            </div>
          ) : null}
          {offPage && <p className="shrink-0 border-b border-border px-4 py-2 text-xs text-on-surface-variant">当前项目已移到后面的页面，仍为你保留详情。</p>}
          <ItemDetail
            onOpenLocal={props.onOpenLocal}
            detail={shownDetail}
            progress={progress}
            loading={detailLoading}
            error={detailError}
            scenarios={scenarios}
            onRetry={() => select(selectedId)}
            onReadingChange={(group) => { if (selectedId) void changeReading(selectedId, group); }}
            onConfirm={() => { if (selectedId) void confirmCard(selectedId); }}
            onRegenerate={() => { if (selectedId) void regenerateCard(selectedId); }}
            onOpenToolbox={props.onOpenToolbox}
            onOpenAiSettings={props.onOpenAiSettings}
            {...itemCopy}
            onAddToSolve={shownDetail ? () => addCurrentToSolve(shownDetail) : undefined}
          />
        </div>
      ) : null}
    </section>
  );

  function renderFilters() {
    return (
      <FilterPanel
        tags={counts?.tags ?? []}
        tag={ui.tag}
        onTag={id=>setUi(current=>toggleTag(current,id))}
        scenarios={scenarioRows}
        scenarioStatus={scenarioStatus}
        scenarioError={scenarioError}
        onRetryScenarios={retryScenarios}
        readingCounts={readingCounts}
        forms={formRows}
        maintenance={maintenanceRows}
        totalCount={counts?.total}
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
      return <ListMessage message={listError ?? '资料库没有读出来。'} onRetry={reload} />;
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
          <ListMessage message={listError} onRetry={reload} />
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

function useMedia(query: string): boolean {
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
