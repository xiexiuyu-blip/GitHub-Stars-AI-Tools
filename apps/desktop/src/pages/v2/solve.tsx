import { FormEvent, Suspense, lazy, useCallback, useEffect, useEffectEvent, useMemo, useRef, useState } from 'react';
import type { LocalCapabilityInput, PackFormat } from '@/lib/api';
import { buildReferencePack, describeInvokeError, listScenarios, scanLocalCapabilities, solveRerankV2, solveV2 } from '@/lib/api';
import type { RerankFit, RerankResult, ScenarioSummary, SolveHit, SolveResult } from '@/lib/contracts';
import {
  initialPicks,
  applyRerank,
  promotedHits,
  buildPackRequest,
  COPY_FOR_CODEX_TOAST,
  crossNote,
  emptyResultHint,
  formatOptions,
  gapNote,
  makeMain,
  missingToolsNote,
  noIntentNote,
  pickListNote,
  pickLocalCapabilities,
  orderedPicks,
  packEmptyNote,
  packPlaceholder,
  packSizeText,
  pendingNote,
  previewDisplayText,
  rerankCandidateIds,
  rerankPicks,
  rerankStatusText,
  todayLocalDate,
  togglePick,
} from '@/lib/solve-view';
import { readSolveResult } from '@/lib/solve-result';
import { reconcileSelection, rememberSelection, type ManualSelection } from '@/lib/solve-selection';
import { refreshFeedback } from '@/lib/solve-feedback';
import { draftSelection, type SolveDraft, type SolveDraftStore, type SolveRerankPhase } from '@/lib/solve-draft';
import { currentSolvePack, generateSolvePack, solvePackInput, type SolvePackState } from '@/lib/solve-pack-state';
import { useSolveAiAccess } from '@/hooks/use-solve-ai-access';
import { readSolveAiPreference, saveSolveAiPreference } from '@/lib/solve-ai';
import { SolveAiControls } from '@/components/solve/solve-ai-controls';
import { useCopy } from '@/hooks/use-copy';
import { Button, Card, CardHeader, EmptyState, Spinner } from '@/components/kit';
import { Icon } from '@/components/ui/icon';
import { cn } from '@/lib/utils';
import { FormatPicker } from '@/components/solve/format-picker';
import type { LibraryReading } from '@/hooks/use-library-reading';
import { HitDrawer } from '@/components/solve/hit-drawer';
import { SolveHitRow } from '@/components/solve/solve-hit-row';

// README 渲染器比较大，只有用到交接单预览时才加载
const ReadmeRenderer = lazy(() => import('@/components/readme-renderer').then((module) => ({ default: module.ReadmeRenderer })));

const EXAMPLES = ['把一段录音转成带时间轴的字幕', '批量压缩图片，保留原图'];
function failedRerank(): RerankResult {
  return {
    status: 'failed',
    items: [],
    noneFit: false,
    note: null,
    message: 'AI 精选没成功，这次按本地排序',
    tokens: null,
  };
}

function readRerank(value: RerankResult | null | undefined): RerankResult {
  if (!value || !Array.isArray(value.items) || typeof value.status !== 'string') return failedRerank();
  return value;
}

function restoredRerank(draft: SolveDraft | null): { rerank: RerankResult | null; phase: SolveRerankPhase } {
  if (!draft || draft.rerankPhase === 'loading' || draft.rerankPhase !== 'done') {
    return { rerank: null, phase: 'idle' };
  }
  return { rerank: draft.rerank ?? null, phase: 'done' };
}

function isFit(value: string): value is RerankFit {
  return value === 'best' || value === 'good' || value === 'maybe' || value === 'poor';
}

const PREVIEW_CLASS = 'm-0 min-h-[180px] flex-1 overflow-auto bg-background px-4 py-3.5 font-mono text-xs leading-[1.7] break-words whitespace-pre-wrap text-foreground [overflow-wrap:anywhere] max-[899px]:max-h-[70vh] min-[900px]:max-h-none';

export function SolvePage(props: {
  reading: LibraryReading;
  drafts: SolveDraftStore;
  providerConfigured: boolean;
  initialQuestion?: string;
  /** 接收一次后由父页面清空带入问题；之后切回来才是恢复草稿。 */
  onInitialQuestionConsumed?: () => void;
  onOpenDiscover?: (scenarioId: string | null) => void;
  /** 去工具箱（开启 / 调整 AI 自动整理） */
  onOpenToolbox?: () => void;
  onOpenAiSettings?: () => void;
}) {
  const { loadSolveDraft, saveSolveDraft } = props.drafts;
  const copy = useCopy();
  const searchSeq = useRef(0);
  const rerankSeq = useRef(0);
  const openingQuery = props.initialQuestion?.trim() ?? '';
  // 切到别的页面再回来：接着上次的问题、结果和勾选，不要白做一遍
  const [draft] = useState(() => loadSolveDraft(openingQuery));
  const restored = restoredRerank(draft);
  // 即使重查尚未完成或失败，人工选择仍属于上次提交的题目。精选回调也读这一份。
  const restoredSelection = draftSelection(draft);
  const manualRef = useRef(restoredSelection);
  const [picksEdited, setPicksEdited] = useState(restoredSelection !== null);
  const [selectionNotice, setSelectionNotice] = useState(draft?.selectionNotice ?? null);
  const [aiEnabled, setAiEnabled] = useState(() => readSolveAiPreference());
  const aiEnabledRef = useRef(aiEnabled);
  const [preferenceError, setPreferenceError] = useState<string | null>(null);
  const { notice, checkAccess, resetAccess } = useSolveAiAccess(props.providerConfigured);
  const rerankUsefulRef = useRef(restored.phase === 'done' && (restored.rerank?.status === 'ok' || restored.rerank?.status === 'cached'));
  const [query, setQuery] = useState(props.initialQuestion || draft?.query || '');
  const [activeQuery, setActiveQuery] = useState(draft?.activeQuery ?? '');
  const [phase, setPhase] = useState<'idle' | 'loading' | 'error' | 'ready'>(openingQuery ? 'loading' : draft?.result ? 'ready' : 'idle');
  const [error, setError] = useState<string | null>(null);
  const [searchResult, setResult] = useState<SolveResult | null>(draft?.result ?? null);
  // 新任务可能从命令面板带入。在消费它的 effect 之前就收起上一个任务。
  const result = !openingQuery && phase === 'ready' && query.trim() === activeQuery ? searchResult : null;
  const [picked, setPicked] = useState<string[]>(draft?.picked ?? []);
  const [direct, setDirect] = useState(draft?.direct ?? false);
  const [rerank, setRerank] = useState<RerankResult | null>(restored.rerank);
  const [rerankPhase, setRerankPhase] = useState<SolveRerankPhase>(restored.phase);
  const [scenarios, setScenarios] = useState<ScenarioSummary[]>([]);
  const [format, setFormat] = useState<PackFormat>(draft?.format ?? 'markdown');
  const [openedId, setOpenedId] = useState<string | null>(null);
  const [localCapabilities, setLocalCapabilities] = useState<LocalCapabilityInput[]>([]);
  const [showRaw, setShowRaw] = useState(false);
  const [searchVersion, setSearchVersion] = useState(0);
  const [packState, setPackState] = useState<SolvePackState | null>(null);
  const [packAttempt, setPackAttempt] = useState(0);
  const [copiedKey, setCopiedKey] = useState<string | null>(null);

  const requestRerank = useCallback((ready: SolveResult, text: string, searchToken: number) => {
    if (!aiEnabledRef.current || ready.hits.length < 2) return;
    const token = ++rerankSeq.current;
    const current = () => aiEnabledRef.current && searchToken === searchSeq.current && token === rerankSeq.current;
    const apply = (next: RerankResult) => {
        if (!current()) return;
        const parsed = readRerank(next);
        rerankUsefulRef.current = parsed.status === 'ok' || parsed.status === 'cached';
        // AI 从后备候选（本地 9–16 名）里点名的，拿出来放进列表
        const extras = promotedHits(ready, parsed);
        if (extras.length > 0) {
          setResult((current) => (current && current.query === ready.query ? { ...current, hits: [...current.hits, ...extras] } : current));
        }
        setRerank(parsed);
        if (parsed.status === 'refused' || parsed.status === 'skipped') void checkAccess(current);
        setRerankPhase('done');
        if (!manualRef.current) {
          const picks = rerankPicks(parsed, [...ready.hits, ...extras]);
          if (picks !== null) setPicked(picks);
        }
    };
    if (ready.cachedRerank?.status === 'cached') {
      apply(ready.cachedRerank);
      void checkAccess(current);
      return;
    }
    void checkAccess(current, () => {
      rerankUsefulRef.current = false;
      setRerank(null);
      setRerankPhase('loading');
      void solveRerankV2({query:ready.query.trim() ? ready.query : text,candidateIds:rerankCandidateIds(ready)}).then(apply).catch(() => {
        if (!current()) return;
        rerankUsefulRef.current = false;
        setRerank(failedRerank());
        setRerankPhase('done');
      });
    });
  }, [checkAccess]);

  const runSearch = useCallback((raw: string, manual: ManualSelection | null = null) => {
    const text = raw.trim();
    if (!text) return;
    const seq = ++searchSeq.current;
    setSearchVersion(seq);
    setOpenedId(null);
    setPackState(null);
    setCopiedKey(null);
    // 搜索中只保留本题输入和人工选择，旧结果不能再交接。
    saveSolveDraft(null);
    const aiAtSubmit = aiEnabledRef.current;
    const submittedRerank = ++rerankSeq.current;
    manualRef.current = manual;
    if (!manual) setPicksEdited(false);
    setSelectionNotice(null);
    rerankUsefulRef.current = false;
    setActiveQuery(text);
    setPhase('loading');
    setError(null);
    setResult(null);
    setDirect(false);
    setPicked([]);
    setRerank(null);
    setRerankPhase('idle');
    void solveV2(text).then((next) => {
      if (seq !== searchSeq.current) return;
      const { result, picked, direct, notice } = reconcileSelection(readSolveResult(next, text), manual);
      if (manual) manualRef.current = rememberSelection(result.hits, picked, direct);
      setResult(result);
      setPicked(picked);
      setDirect(direct);
      setSelectionNotice(notice);
      setPhase('ready');
      if (aiAtSubmit && submittedRerank === rerankSeq.current) requestRerank(result, text, seq);
    }).catch((reason) => {
      if (seq !== searchSeq.current) return;
      setError(describeInvokeError(reason));
      setPhase('error');
    });
  }, [requestRerank, saveSolveDraft]);

  // 即使是已保存的“开”，重开页面也只刷新提示，不对草稿或已有结果重新发精选。
  useEffect(() => {
    let live = true;
    if (aiEnabledRef.current) void checkAccess(() => live && aiEnabledRef.current);
    return () => { live = false; };
  }, [checkAccess]);

  useEffect(() => {
    return () => {
      searchSeq.current += 1;
    };
  }, []);

  const acknowledgeInitialQuestion = useEffectEvent(() => props.onInitialQuestionConsumed?.());
  useEffect(() => {
    const text = props.initialQuestion?.trim() ?? '';
    if (!text) return;
    setQuery(text);
    runSearch(text);
    acknowledgeInitialQuestion();
  }, [props.initialQuestion, runSearch]);

  useEffect(() => {
    let cancelled = false;
    void listScenarios().then((items) => {
      if (!cancelled) setScenarios(Array.isArray(items) ? items : []);
    }).catch(() => {
      if (!cancelled) setScenarios([]);
    });
    return () => {
      cancelled = true;
    };
  }, []);

  // 从草稿回来、关闭详情或精选返回时只重读本机状态。迟到的回执不得替换用户手选。
  const recheck = useEffectEvent((active:()=>boolean) => {
    if (!result || !result.hits.some(h => h.readingGroup)) return;
    const current = searchSeq.current;
    void refreshFeedback(result).then(latest => {
      if (!active() || current !== searchSeq.current) return;
      setResult(latest);
      if (!manualRef.current) setPicked(rerankPicks(rerank,latest.hits) ?? initialPicks(latest));
    }).catch(() => {
      if (active() && current === searchSeq.current && !manualRef.current) {
        setPicked([]);
        setSelectionNotice('暂时无法核对试用状态，请手动勾选。');
      }
    });
  });
  useEffect(() => {
    let live=true;
    if (!openedId) recheck(()=>live);
    return ()=>{live=false;};
  },[openedId,rerank]);

  const [includeLocal, setIncludeLocal] = useState(false);
  useEffect(() => {
    let cancelled = false;
    if (!includeLocal) return;
    void scanLocalCapabilities().then((items) => {
      if (!cancelled) setLocalCapabilities(items);
    });
    return () => {
      cancelled = true;
    };
  }, [includeLocal]);

  useEffect(() => {
    if (openingQuery) return;
    saveSolveDraft({
      query, activeQuery, result, picked, format, direct, rerank, rerankPhase,
      manual: manualRef.current, selectionNotice,
    });
  }, [saveSolveDraft, openingQuery, query, activeQuery, result, picked, format, direct, rerank, rerankPhase, selectionNotice]);

  const selectedHits = result ? orderedPicks(result.hits, picked) : [];
  const packInput = useMemo(() => {
    if (!result) return null;
    const hits = direct ? [] : orderedPicks(result.hits, picked);
    if (!direct && hits.length === 0) return null;
    const request = buildPackRequest(
      activeQuery,
      hits,
      includeLocal && !direct ? pickLocalCapabilities(localCapabilities, hits, result.intents) : [],
      direct,
    );
    return solvePackInput(request, format, todayLocalDate(new Date()), searchVersion, packAttempt);
  }, [result, picked, direct, format, includeLocal, localCapabilities, activeQuery, searchVersion, packAttempt]);
  const packView = currentSolvePack(packInput, packState);
  // 问题、工具、格式或本机能力变化时立即收起旧版，等当前版本就绪再允许复制。
  const pack = packView?.output ?? null;
  const hasResult = result !== null;
  const hasPriorRanking = rerankPhase === 'done' && (rerank?.status === 'cached' || rerank?.status === 'ok');
  const rerankStatus = rerankStatusText({ phase: rerankPhase, result: rerank, enabled: aiEnabled || hasPriorRanking });
  const showNoneFit = Boolean(rerank && (rerank.status === 'ok' || rerank.status === 'cached') && rerank.noneFit);
  const canCopy = Boolean(pack?.content) && !packView?.error;
  const copied = copiedKey !== null && copiedKey === packInput?.key;

  useEffect(() => {
    if (!packInput) return;
    let cancelGeneration: (() => void) | undefined;
    const timer = window.setTimeout(() => {
      cancelGeneration = generateSolvePack(packInput, buildReferencePack, setPackState, describeInvokeError);
    }, 250);
    return () => {
      window.clearTimeout(timer);
      cancelGeneration?.();
    };
  }, [packInput]);

  // 复制成功后按钮上显示一会儿「已复制」
  useEffect(() => {
    if (copiedKey === null) return;
    const timer = window.setTimeout(() => setCopiedKey(null), 1600);
    return () => window.clearTimeout(timer);
  }, [copiedKey]);

  function editQuestion(value: string) {
    setQuery(value);
    if (value.trim() === activeQuery) return;
    // 改回原文也必须重新提交。迟到的搜索、精选和交接单都不能重新开放复制。
    searchSeq.current++;
    rerankSeq.current++;
    setResult(null);
    setPhase('idle');
    setSelectionNotice(null);
    setError(null);
    setRerank(null);
    setRerankPhase('idle');
    setOpenedId(null);
    setDirect(false);
    setPicked([]);
    setPackState(null);
    setCopiedKey(null);
  }

  function searchCurrent() {
    // 仅表单重查与失败重试沿用选择。命令面板或示例显式开新任务。
    runSearch(query, query.trim() === activeQuery ? manualRef.current : null);
  }

  function onSubmit(event: FormEvent) {
    event.preventDefault();
    searchCurrent();
  }

  function openDiscover(scenarioId: string | null) {
    props.onOpenDiscover?.(scenarioId);
  }

  async function copyToCodex() {
    if (!canCopy || !pack || !packInput) return;
    const detail = direct
      ? '直接交给 AI 助手'
      : `${Number.isFinite(pack.itemCount) ? pack.itemCount : selectedHits.length} 个工具`;
    const key = packInput.key;
    if (await copy(pack.content, COPY_FOR_CODEX_TOAST, detail)) setCopiedKey(key);
  }

  function choose(next: string[], asDirect: boolean) {
    if (!result) return;
    manualRef.current = rememberSelection(result.hits, next, asDirect);
    setPicksEdited(true);
    setSelectionNotice(null);
    setDirect(asDirect);
    setPicked(next);
  }

  function updatePicked(update: (current: string[]) => string[]) {
    choose(update(picked), false);
  }

  function toggleAi() {
    const next = !aiEnabledRef.current;
    const saved = saveSolveAiPreference(next);
    setPreferenceError(saved ? null : '精选偏好未保存；本次已关闭 AI 精选，下次打开请再确认。');
    const on = saved && next;
    aiEnabledRef.current = on;
    setAiEnabled(on);
    resetAccess();
    if (!on) {
      rerankSeq.current++;
      // 关的是后续付费，不抹掉已经拿到的结果、勾选或缓存标志；在途旧回执不能改动界面。
      if (!rerankUsefulRef.current) {
        setRerank(null);
        setRerankPhase('idle');
      }
    } else if (result && result.hits.length >= 2 && !rerankUsefulRef.current) {
      requestRerank(result, result.query.trim() || activeQuery || query, searchSeq.current);
    } else {
      void checkAccess(() => aiEnabledRef.current);
    }
  }

  function retryPack() {
    setPackState(null);
    setPackAttempt((current) => current + 1);
  }

  // 没有结果时「找」是唯一的主按钮；有结果后改成次要，主按钮只留给「复制交接单给 Codex」。
  const findButton = hasResult ? (
    <Button type="submit" variant="default" className="h-10 shrink-0 rounded-lg px-5 text-sm" disabled={!query.trim()}>找</Button>
  ) : (
    <Button type="submit" variant="primary" className="h-10 shrink-0 rounded-lg px-5 text-sm" disabled={!query.trim()}>找</Button>
  );

  // N 数的是界面上此刻真勾着的（和右边「已选 N 个」同一个数）：AI 精选改勾之后、用户自己改过之后都跟着变。
  const pickNote = result ? pickListNote(result.hits, picked, direct, picksEdited) : null;
  const allDropped = Boolean(result && result.hits.length > 0 && result.hits.every((hit) => hit.readingGroup === 'dropped') && picked.length === 0);
  // 一个都没勾、又不是用户自己取消的（后端没默认勾，或 AI 精选说都不合适）：右边说一句为什么没替你勾
  const emptyNote = packEmptyNote(result, picksEdited);
  const missingNote = pack ? missingToolsNote(pack.missing.length) : null;

  const copyButton = (
    <Button variant={hasResult ? 'primary' : 'default'} disabled={!canCopy} onClick={() => void copyToCodex()}>
      <Icon name={copied ? 'check' : 'content_copy'} size={16} />
      {copied ? '已复制' : '复制交接单给 AI 助手'}
    </Button>
  );

  return (
    <section className="flex h-full min-h-0 flex-col gap-2.5 overflow-auto px-5 pt-3 pb-4 max-[899px]:px-4 max-[899px]:pt-2.5 max-[899px]:pb-4">
      <header className="flex min-h-8 shrink-0 flex-wrap items-baseline gap-x-3 gap-y-0.5">
        <h1 className="m-0 text-lg font-semibold tracking-tight text-foreground">找方案</h1>
        <p className="m-0 text-xs text-on-surface-variant">按手头需求从资料库挑出合适工具，一键生成发给 AI 助手的交接单。</p>
      </header>
      <Card className="flex shrink-0 flex-col gap-2 p-3">
        <form className="flex gap-2" onSubmit={onSubmit}>
          <div className="relative min-w-0 flex-1">
            <Icon name="search" size={18} className="pointer-events-none absolute top-1/2 left-3 -translate-y-1/2 text-on-surface-variant" />
            <input
              className="h-10 w-full min-w-0 rounded-lg border border-input bg-card pr-3 pl-9 text-sm text-foreground shadow-[0_1px_2px_rgba(31,35,41,0.05)] outline-none placeholder:text-on-surface-variant focus:border-primary focus:shadow-[0_0_0_3px_rgba(46,107,240,0.14)]"
              value={query}
              placeholder="你想解决什么？比如：把一段录音转成带时间轴的字幕"
              aria-label="你想解决什么"
              autoComplete="off"
              autoFocus={!openingQuery}
              onChange={(event) => editQuestion(event.target.value)}
            />
          </div>
          {findButton}
        </form>
        <div className="flex flex-wrap items-center gap-1.5">
          {EXAMPLES.map((example) => (
            <button
              key={example}
              type="button"
              className={cn(
                'inline-flex h-7 items-center rounded-full border px-3 text-xs whitespace-nowrap',
                activeQuery === example
                  ? 'border-primary bg-accent text-accent-foreground'
                  : 'border-input bg-card text-on-surface-variant hover:bg-surface-container-low hover:text-foreground',
              )}
              onClick={() => {
                setQuery(example);
                runSearch(example);
              }}
            >
              {example}
            </button>
          ))}
          {result ? (
            <div className="ml-auto hidden items-center gap-1.5 max-[899px]:flex">
              <button
                type="button"
                className="inline-flex h-7 items-center rounded-full border border-input bg-surface-container-low px-2.5 text-xs text-foreground"
                onClick={() => document.getElementById('solve-handoff-panel')?.scrollIntoView({ behavior: 'smooth', block: 'start' })}
              >
                去交接单（{selectedHits.length}）
              </button>
            </div>
          ) : null}
        </div>
      </Card>
      <div className="grid min-h-[420px] flex-none grid-cols-1 grid-rows-[auto_minmax(460px,auto)] gap-3 min-[900px]:flex-1 min-[900px]:grid-cols-[minmax(0,1fr)_minmax(340px,460px)] min-[900px]:grid-rows-[minmax(0,1fr)]">
        <Card className="flex min-h-0 flex-col overflow-hidden">
          <CardHeader
            title="你收藏里最相关的"
            count={result ? result.hits.length : undefined}
            actions={result && result.hits.length > 0 ? (
              <span className="text-xs text-on-surface-variant">勾选的写进交接单，点一行看详情</span>
            ) : undefined}
          />
          {pickNote ? (
            <p className="m-0 shrink-0 border-b border-muted px-4 py-2 text-xs leading-5 text-on-surface-variant">{pickNote}</p>
          ) : null}
          <SolveAiControls enabled={aiEnabled} notice={notice} status={rerankStatus} retained={hasPriorRanking} preferenceError={preferenceError}
            onToggle={toggleAi} onOpenAi={props.onOpenAiSettings} onOpenOrganize={props.onOpenToolbox} />
          {allDropped && result ? (
            <div className="flex shrink-0 flex-wrap items-center gap-2 border-b border-muted bg-accent/50 px-4 py-2 text-xs text-foreground">
              <span className="min-w-0 flex-1">命中的 {result.hits.length} 个工具都已标为「不要了」，可手动勾选复用，或去「发现」找新替代。</span>
              <Button variant="text" size="sm" onClick={() => openDiscover(result.suggestedScenarioId)}>去「发现」</Button>
            </div>
          ) : null}
          {result ? <GapBanner result={result} onOpenDiscover={openDiscover} /> : null}
          {result ? <NoIntentBanner result={result} /> : null}
          {showNoneFit ? (
            <div className="flex shrink-0 flex-wrap items-center gap-2.5 border-b border-muted px-4 py-2.5 text-sm text-foreground">
              {rerank?.note ? <span className="min-w-0 flex-1">{rerank.note}</span> : <span className="flex-1" />}
            </div>
          ) : null}
          <div className="max-h-[65vh] min-h-0 flex-none overflow-auto min-[900px]:max-h-none min-[900px]:flex-1">
            <ResultBody
              scenarios={scenarios}
              phase={phase}
              error={error}
              result={result}
              rerank={rerank}
              picked={picked}
              onToggle={(id) => updatePicked((current) => togglePick(current, id))}
              onOpen={(id) => setOpenedId(id)}
              onMakeMain={(id) => updatePicked((current) => makeMain(current, id))}
              onRetry={searchCurrent}
              onOpenDiscover={openDiscover}
            />
          </div>
          {result && result.hits.length > 0 ? (
            <ResultNotes result={result} scenarios={scenarios} onOpenDiscover={openDiscover} />
          ) : null}
        </Card>
        <Card className="flex min-h-0 flex-col overflow-hidden">
          <div id="solve-handoff-panel" className="flex min-h-12 shrink-0 flex-wrap items-center gap-2.5 border-b border-muted px-4 py-2">
            <h3 className="m-0 text-base font-semibold whitespace-nowrap text-foreground">交接单</h3>
            <span className="text-xs font-medium text-on-surface-variant">
              {direct ? '不选工具 · 直接交给 AI 助手' : `已选 ${selectedHits.length} 个`}
              {(direct || selectedHits.length > 0) && pack?.content ? ` · ${packSizeText(pack.content.length)}` : ''}
            </span>
            <div className="min-w-2 flex-1" />
            {format !== 'json' && (direct || selectedHits.length > 0) ? (
              <Button variant="text" size="sm" onClick={() => setShowRaw((current) => !current)}>
                {showRaw ? '看排版效果' : '看 Markdown 原文'}
              </Button>
            ) : null}

          </div>
          {result && <div role="group" aria-label="交接内容" className="flex shrink-0 flex-wrap gap-2 px-4 pt-2">
            <Button variant="text" size="sm" aria-pressed={!direct} onClick={() => choose(picked, false)}>带选中工具（{selectedHits.length}）</Button>
            <Button variant="text" size="sm" aria-pressed={direct} onClick={() => choose(picked, true)}>仅交接问题（不带工具）</Button>
            {!direct && <label className="flex items-center gap-1 text-xs"><input type="checkbox" checked={includeLocal} onChange={e=>setIncludeLocal(e.target.checked)} />附上本机工具名称和路径</label>}
          </div>}
          <FormatPicker options={formatOptions} value={format} onChange={setFormat} />
          {format === 'agents' && result ? (
            <p className="m-0 px-4 pt-2 text-xs text-on-surface-variant">长期规则只概括题目。需要保留完整要求时，请选「文档」或「程序用」。</p>
          ) : null}
          {pack && pack.warnings.length > 0 ? (
            <div className="shrink-0 space-y-1 px-4 pt-2.5">
              {pack.warnings.map((warning, index) => (
                <p key={`${index}-${warning}`} className="m-0 text-xs text-on-surface-variant">{warning}</p>
              ))}
            </div>
          ) : null}
          {result && selectionNotice ? (
            <p role="status" className="m-0 shrink-0 px-4 pt-2.5 text-xs text-on-surface-variant">{selectionNotice}</p>
          ) : null}
          {missingNote ? (
            <p className="m-0 shrink-0 px-4 pt-2.5 text-xs text-on-surface-variant">{missingNote}</p>
          ) : null}
          {!direct && selectedHits.length === 0 ? (
            result ? (
              <div className="flex min-h-[180px] flex-1 flex-col overflow-auto bg-background px-4 py-3.5 max-[899px]:max-h-[70vh] min-[900px]:max-h-none">
                <pre className="m-0 font-mono text-xs leading-[1.7] break-words whitespace-pre-wrap text-foreground [overflow-wrap:anywhere]">{packPlaceholder(format)}</pre>
                {emptyNote ? <p className="m-0 pt-2 text-xs leading-[1.7] text-on-surface-variant">{emptyNote}</p> : null}
              </div>
            ) : (
              <pre className={PREVIEW_CLASS}>{phase === 'idle' && query.trim() ? '点「找」后，按当前问题生成交接单。' : packPlaceholder(format)}</pre>
            )
          ) : packView?.error ? (
            <div className="flex flex-1 flex-col items-start justify-center gap-2 px-4 py-6">
              <p className="m-0 text-sm text-on-surface-variant">{packView.error}</p>
              <Button variant="text" onClick={retryPack}>重试</Button>
            </div>
          ) : pack ? (
            <PackPreview content={pack.content} format={format} raw={showRaw} hits={selectedHits} />
          ) : (
            <div className="flex flex-1 items-center justify-center" role="status" aria-label="正在整理交接单">
              <Spinner />
            </div>
          )}
          <div className="flex shrink-0 items-center gap-2 border-t border-muted px-4 py-3">

            <span className="flex-1" />
            {copyButton}
          </div>
        </Card>
      </div>
      {openedId && result ? (() => {
        const hit = result.hits.find((item) => item.id === openedId);
        if (!hit) return null;
        return (
          <HitDrawer
            key={hit.id}
            reading={props.reading}
            hit={hit}
            problem={activeQuery}
            scenarios={scenarios}
            picked={picked.includes(hit.id)}
            isMain={picked[0] === hit.id}
            onTogglePick={() => updatePicked((current) => togglePick(current, hit.id))}
            onMakeMain={() => updatePicked((current) => makeMain(current, hit.id))}
            onClose={() => setOpenedId(null)}
            onOpenToolbox={props.onOpenToolbox}
            onOpenAiSettings={props.onOpenAiSettings}
          />
        );
      })() : null}
    </section>
  );
}

/**
 * 交接单预览：Markdown / AGENTS.md 排成正常文档，JSON 和「看 Markdown 原文」显示等宽原文（复制的永远是原文）。
 * 排版预览里把写给 Codex 的「★27.2k」「2026-07-01」换成界面上的写法（★2.7 万、7 月 1 日）；原文和复制的不动。
 */
function PackPreview(props: { content: string; format: PackFormat; raw: boolean; hits: readonly SolveHit[] }) {
  if (props.format === 'json' || props.raw) {
    return <pre className={PREVIEW_CLASS}>{props.content}</pre>;
  }
  return (
    <div className="min-h-[180px] flex-1 overflow-auto bg-background px-4 py-3.5 max-[899px]:max-h-[70vh] min-[900px]:max-h-none">
      <Suspense fallback={<div className="flex justify-center py-6"><Spinner /></div>}>
        <ReadmeRenderer
          markdown={previewDisplayText(props.content, props.hits)}
          repositoryFullName=""
          sourcePath="交接单.md"
          className="readme-rendered min-w-0 text-sm text-foreground"
          singleTilde={false}
        />
      </Suspense>
    </div>
  );
}

function NoIntentBanner(props: { result: SolveResult }) {
  const note = noIntentNote(props.result);
  if (!note) return null;
  return (
    <div className="flex shrink-0 flex-wrap items-center gap-2.5 border-b border-muted bg-accent px-4 py-2.5 text-sm text-foreground">
      <Icon name="lightbulb" size={16} className="shrink-0 text-accent-foreground" />
      <span className="min-w-0 flex-1">{note}</span>
    </div>
  );
}

function GapBanner(props: { result: SolveResult; onOpenDiscover: (scenarioId: string | null) => void }) {
  const note = gapNote(props.result);
  if (!note) return null;
  return (
    <div className="flex shrink-0 flex-wrap items-center gap-2.5 border-b border-muted bg-accent px-4 py-2.5 text-sm text-foreground">
      <Icon name="lightbulb" size={16} className="shrink-0 text-accent-foreground" />
      <span className="min-w-0 flex-1">{note}</span>
      <Button variant="text" onClick={() => props.onOpenDiscover(props.result.suggestedScenarioId)}>去「发现」看看</Button>
    </div>
  );
}

function ResultNotes(props: {
  result: SolveResult;
  scenarios: ScenarioSummary[];
  onOpenDiscover: (scenarioId: string | null) => void;
}) {
  const cross = crossNote(props.result, props.scenarios);
  const pending = pendingNote(props.result);
  if (!cross && !pending) return null;
  return (
    <>
      {cross ? (
        <div className="flex shrink-0 flex-wrap items-center gap-2.5 border-t border-muted px-4 py-2.5 text-sm text-on-surface-variant">
          <Icon name="lightbulb" size={16} className="shrink-0 text-accent-foreground" />
          <span className="min-w-0 flex-1">{cross}</span>
          <Button variant="text" onClick={() => props.onOpenDiscover(props.result.suggestedScenarioId)}>去「发现」看看</Button>
        </div>
      ) : null}
      {pending ? <p className="m-0 shrink-0 border-t border-muted px-4 py-2.5 text-sm text-on-surface-variant">{pending}</p> : null}
    </>
  );
}

function ResultBody(props: {
  scenarios: ScenarioSummary[];
  phase: 'idle' | 'loading' | 'error' | 'ready';
  error: string | null;
  result: SolveResult | null;
  rerank: RerankResult | null;
  picked: readonly string[];
  onToggle: (id: string) => void;
  onOpen: (id: string) => void;
  onMakeMain: (id: string) => void;
  onRetry: () => void;
  onOpenDiscover: (scenarioId: string | null) => void;
}) {
  if (props.phase === 'loading') {
    return (
      <div className="flex h-full min-h-24 items-center justify-center" role="status" aria-label="正在找">
        <Spinner />
      </div>
    );
  }
  if (props.phase === 'error') {
    return (
      <div className="flex flex-col items-start gap-2 px-4 py-4">
        <p className="m-0 text-sm text-on-surface-variant" role="alert">{props.error ?? '操作没有完成，请稍后再试。'}</p>
        <Button variant="default" onClick={props.onRetry}>重试</Button>
      </div>
    );
  }
  if (!props.result) {
    return <p className="m-0 px-4 py-8 text-center text-sm text-on-surface-variant">输入想做的事，回车开始找。</p>;
  }
  if (props.result.hits.length === 0) {
    return (
      <div className="flex h-full items-center">
        <EmptyState
          icon="search_off"
          title="你的收藏里没有直接对得上的"
          description={emptyResultHint(props.result)}
          action={(
            <Button variant="default" onClick={() => props.onOpenDiscover(props.result?.suggestedScenarioId ?? null)}>去发现</Button>
          )}
        />
      </div>
    );
  }
  const picked = new Set(props.picked);
  const shown = applyRerank(props.result.hits, props.rerank);
  const aiById = new Map<string, { fit: RerankFit; reason: string }>();
  if (props.rerank && (props.rerank.status === 'ok' || props.rerank.status === 'cached')) {
    for (const item of props.rerank.items) {
      if (!isFit(item.fit)) continue;
      aiById.set(item.repoId, { fit: item.fit, reason: item.reason });
    }
  }
  return (
    <>
      {shown.map((hit) => (
        <SolveHitRow
          key={hit.id}
          hit={hit}
          intents={props.result?.intents ?? []}
          scenarios={props.scenarios}
          pressed={picked.has(hit.id)}
          isMain={props.picked[0] === hit.id}
          ai={aiById.get(hit.id)}
          onToggle={() => props.onToggle(hit.id)}
          onOpen={() => props.onOpen(hit.id)}
          onMakeMain={() => props.onMakeMain(hit.id)}
        />
      ))}
    </>
  );
}
