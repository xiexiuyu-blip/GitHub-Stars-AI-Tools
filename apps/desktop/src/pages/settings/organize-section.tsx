import { formatReadableTokens } from '@/lib/ai-spend-view';
import { useEffect, useMemo, useRef, useState, type CSSProperties } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { Button, Spinner, useToast } from '@/components/kit';
import { Icon } from '@/components/ui/icon';
import {
  approxRepos,
  AUTO_ORGANIZE_DEFINITION,
  AUTO_ORGANIZE_DETAIL,
  automationState,
  BUDGET_PRESETS,
  DAILY_ORGANIZE_DESCRIPTION,
  DAILY_ORGANIZE_DURING_SCAN,
  DAILY_ORGANIZE_TITLE,
  dailyBudgetConfirmLead,
  formatMinute,

  FULL_SCAN_STARTED,
  FULL_SCAN_STOPPED,
  fullScanConfirmLines,
  fullScanPanel,
  organizeCountsLine,
  parseDailyBudget,
  readmeCheckText,
  roundedEstimate,
  scanConfirmation,
  type AutomationStatus,
  type FullScanPanel,
} from '@/lib/automation-view';
import type { SpendPreview } from '@/lib/contracts';
import { getAiAutomationWithRecent } from '@/lib/api';
import { hasPendingUsage, mergeSpendStatus } from '@/lib/ai-spend-view';
import { cn } from '@/lib/utils';
import { desktop, MAC_WINDOW_NOTE } from '@/lib/desktop-platform';
import { useSpendSettings } from '@/hooks/use-spend-settings';
import { GlobalPauseBar, OnDemandPanel, SpendingStatus, SpendMetrics } from './spend-controls';
import { EstimateReview } from './estimate-review';
import { errorText, Section } from './shared';

/** 「整理现有收藏」：按 fullScanPanel 的 kind 画。确认面板不调用命令，只有「确认开始」才开始。 */
export function FullScanPanelView(props: {
  onOpenAiSettings?: () => void;
  panel: FullScanPanel;
  confirming: boolean;
  confirmPreview?: SpendPreview | null;
  globallyPaused?: boolean;
  startDisabled?: boolean;
  startPrimary: boolean;
  starting: boolean;
  stopping: boolean;
  onAsk: () => void;
  onCancel: () => void;
  onStart: () => void;
  onStop: () => void;
}) {
  const { panel } = props;
  const confirmationRef = useRef<HTMLDivElement>(null);
  const showingConfirmation = props.confirming && panel.kind === 'ready';
  useEffect(() => {
    if (!showingConfirmation) return;
    const confirmation = confirmationRef.current;
    confirmation?.scrollIntoView({ block: 'nearest' });
    confirmation?.querySelector<HTMLButtonElement>('[data-confirm-full-scan]')?.focus({ preventScroll: true });
  }, [showingConfirmation]);

  return (
    <div className={cn('mb-4 rounded-lg bg-card p-4', panel.kind === 'unavailable' || panel.kind === 'nothing'
      ? 'border border-border' : 'border-2 border-primary')}>
      <div className="mb-3 flex items-start gap-3">
        <span className="hue-tile grid size-9 shrink-0 place-items-center rounded-[10px]" style={{ '--h': 148 } as CSSProperties}>
          <Icon name="autorenew" size={20} fill />
        </span>
        <div className="min-w-0 flex-1">
          <div className="flex flex-wrap items-center gap-2">
            <h4 className="m-0 text-base font-semibold text-foreground">{panel.title}</h4>
            {panel.kind === 'running' ? (
              <span className="hue-tile ml-auto inline-flex h-5 shrink-0 items-center rounded-full px-2 text-[11px] font-medium" style={{ '--h': props.globallyPaused || panel.paused ? 4 : 148 } as CSSProperties}>
                {props.globallyPaused ? '已全局暂停' : panel.paused ? '已暂停' : '进行中'}
              </span>
            ) : null}
          </div>
          {panel.description ? <p className="mt-1 mb-0 text-[13px] leading-[1.6] text-on-surface-variant">{panel.description}</p> : null}
        </div>
      </div>

      {panel.kind === 'loading' ? (
        <div className="flex items-center gap-2 text-sm text-on-surface-variant"><Spinner /> 读取中</div>
      ) : null}

      {panel.kind === 'unavailable' ? (
        <div className="flex flex-wrap items-center gap-2">
          <p className="m-0 text-sm leading-[1.7] text-on-surface-variant">{panel.reason}</p>
          {props.onOpenAiSettings && <Button size="sm" onClick={props.onOpenAiSettings}>去设置 AI</Button>}
        </div>
      ) : null}

      {panel.kind === 'nothing' ? (
        panel.last ? <p className="mt-2 mb-0 text-xs leading-[1.6] text-subtle">{panel.last}</p> : null
      ) : null}

      {panel.kind === 'ready' ? (
        <>
          <p className="m-0 text-sm leading-[1.7] text-foreground">{panel.body}</p>
          {panel.last ? <p className="mt-2 mb-0 text-xs leading-[1.6] text-subtle">{panel.last}</p> : null}
          {props.confirming ? (() => {
            const activePreview = props.confirmPreview ?? panel.preview ?? null;
            const confirmPending = activePreview ? activePreview.count : panel.pending;
            const confirmEstimate = activePreview ? roundedEstimate(activePreview.estimateTokens) : panel.estimate;
            return (
              <div ref={confirmationRef} className="mt-3 rounded-lg border border-primary/40 bg-accent p-4 text-sm leading-[1.7] text-foreground">
                {fullScanConfirmLines(confirmPending, confirmEstimate, activePreview?.stopTokens).map((line) => (
                  <p key={line} className="mt-2 mb-0 first:mt-0">{line}</p>
                ))}
                <div className="mt-3 flex flex-wrap gap-2">
                  <Button data-confirm-full-scan variant="primary" loading={props.starting} onClick={props.onStart}>确认开始</Button>
                  <Button disabled={props.starting} onClick={props.onCancel}>取消</Button>
                </div>
              </div>
            );
          })() : (
            <div className="mt-3">
              <Button variant={props.startPrimary ? 'primary' : 'default'} disabled={props.startDisabled} onClick={props.onAsk}>{panel.buttonLabel}</Button>
            </div>
          )}
        </>
      ) : null}

      {panel.kind === 'running' ? (
        <>
          <div className="h-2 overflow-hidden rounded-full bg-surface-container-low">
            <div
              className="h-full rounded-full bg-primary"
              role="progressbar"
              aria-valuenow={panel.percent}
              aria-valuemin={0}
              aria-valuemax={100}
              aria-label="现在整理进度"
              aria-valuetext={`已整理 ${panel.done} / ${panel.total} 个`}
              style={{ width: `${panel.percent}%` }}
            />
          </div>
          <p className="mt-2.5 mb-0 text-sm leading-[1.6] text-foreground tabular-nums">
            已整理 {Math.max(0, panel.done - panel.failed)} / {panel.total} 个{panel.failed > 0 ? `，失败 ${panel.failed} 个` : ''} · 本轮计入停止线约 {formatReadableTokens(panel.tokensUsed)} token（含预留） · 开始于 {formatMinute(panel.startedAt)}
          </p>
          <p className="mt-1 mb-0 text-xs leading-[1.6] text-subtle">
            最长到 {formatMinute(panel.until)} 自动结束；随时可以停止。
          </p>
          {panel.paused && !props.globallyPaused ? (
            <p className="mt-1.5 mb-0 text-[13px] leading-[1.6] text-error">
              现在是暂停状态{panel.pausedReason ? `（${panel.pausedReason}）` : ''}，点上面的「继续整理」才会接着做。
            </p>
          ) : null}
          <div className="mt-3">
            <Button loading={props.stopping} onClick={props.onStop}>停止</Button>
          </div>
        </>
      ) : null}
    </div>
  );
}

export function OrganizeSection({ onOpenAiSettings }: { onOpenAiSettings?: () => void }) {
  const toast = useToast();
  const [details, setAutomation] = useState<AutomationStatus | null>(null);
  const [budgetDraft, setBudgetDraft] = useState<string | null>(null);
  const [pendingBudget, setPendingBudget] = useState<number | null>(null);
  const [pendingFullScan, setPendingFullScan] = useState(false);
  const [pinnedPreview, setPinnedPreview] = useState<SpendPreview | null>(null);
  const [fullScanBusy, setFullScanBusy] = useState<'start' | 'stop' | null>(null);
  const [customOpen, setCustomOpen] = useState(false);
  const fullScanLock = useRef(false);
  const [controlsBusy, setControlsBusy] = useState(false);
  const statusRead = useRef(0);
  const mounted = useRef(true);
  const [spendActions, spend] = useSpendSettings();
  const automation = useMemo(() => mergeSpendStatus(details, spend.snapshot), [details, spend.snapshot]);
  const globallyPaused = spend.snapshot?.pauseAllPaidAi === true;
  const budgetInput = budgetDraft ?? (spend.snapshot ? String(spend.snapshot.backgroundLimit) : '');
  const budgetLoaded = automation !== null && spend.saving === null;

  function lockControls() {
    const fees = spendActions.getSnapshot();
    if (fullScanLock.current || fees.saving || !fees.snapshot) return false;
    fullScanLock.current = true;
    setControlsBusy(true);
    return true;
  }
  function unlockControls() {
    fullScanLock.current = false;
    if (mounted.current) setControlsBusy(false);
  }

  const lastReceipt = useRef<{ title: string; dismiss: () => void } | null>(null);
  function say(title: string, tone: 'error' | 'warning' | 'success' = 'success') {
    if (!mounted.current) return;
    if (lastReceipt.current?.title === title) lastReceipt.current.dismiss();
    lastReceipt.current = { title, dismiss: toast.show({ title, tone }) };
  }

  async function applyAutomation(next: AutomationStatus) {
    if (!mounted.current) return null;
    statusRead.current++;
    setAutomation((previous) => ({ ...next, succeeded24h: previous?.succeeded24h ?? null }));
    setBudgetDraft(null);
    return spendActions.refresh();
  }

  async function refreshAutomation() {
    if (!mounted.current) return;
    const ticket = ++statusRead.current;
    try {
      const next = await getAiAutomationWithRecent();
      if (ticket === statusRead.current) setAutomation(next);
    } catch (reason) {
      if (ticket !== statusRead.current) return;
      setAutomation(null);
      throw reason;
    }
  }

  function readSettings() {
    void Promise.all([spendActions.refresh(), refreshAutomation()]).catch(reason => say(errorText(reason), 'error'));
  }

  useEffect(() => {
    mounted.current = true;
    refreshAutomation().catch((reason: unknown) => say(errorText(reason), 'error'));
    return () => { mounted.current = false; statusRead.current++; };
  }, []);

  useEffect(() => {
    if (globallyPaused || fullScanPanel(automation).kind !== 'ready') {
      setPendingFullScan(false);
      setPinnedPreview(null);
    }
  }, [automation, globallyPaused]);

  const scanning = automation?.unlimited === true;
  useEffect(() => {
    if (!scanning) return undefined;
    const timer = window.setInterval(() => {
      void refreshAutomation().catch(() => undefined);
      void spendActions.refresh();
    }, 5000);
    return () => window.clearInterval(timer);
  }, [scanning, spendActions]);

  function saveBudget(tokens: number) {
    if (!lockControls()) return;
    void invoke<AutomationStatus>('set_ai_automation', { dailyBudgetTokens: tokens })
      .then(async (next) => {
        const receipt = await applyAutomation(next);
        if (!receipt) return;
        if (receipt.backgroundLimit !== tokens) throw new Error('未能确认每天额度已保存，请重新读取费用设置。');
        setPendingBudget(null);
        say(tokens === 0 ? '已关闭自动整理' : '已保存每天额度');
      })
      .catch((reason: unknown) => spendActions.invalidate(reason))
      .finally(unlockControls);
  }

  function chooseBudget(tokens: number) {
    if (fullScanLock.current) return;
    spendActions.cancelBudget();
    setPendingFullScan(false);
    setPinnedPreview(null);
    const current = spend.snapshot?.backgroundLimit;
    if (tokens === current) {
      setPendingBudget(null);
      return;
    }
    if (tokens > 0) {
      setPendingBudget(tokens);
      return;
    }
    saveBudget(0);
  }

  function requestSaveCustom() {
    const parsed = parseDailyBudget(budgetInput);
    if (typeof parsed === 'string') {
      say(parsed, 'warning');
      return;
    }
    chooseBudget(parsed);
  }

  function askFullScan() {
    spendActions.cancelBudget();
    setPendingBudget(null);
    setPinnedPreview(scanPanel.kind === 'ready' ? (scanPanel.preview ?? null) : null);
    setPendingFullScan(true);
  }

  function startFullScan() {
    if (!spend.snapshot || globallyPaused || fullScanLock.current) return;
    const preview = pinnedPreview ?? (scanPanel.kind === 'ready' ? (scanPanel.preview ?? null) : null);
    const confirmation = preview ? scanConfirmation(preview) : null;
    if (!confirmation) {
      setPendingFullScan(false);
      setPinnedPreview(null);
      say(preview ? '确认已过期，已刷新最新范围，请重新确认。' : '整理范围尚未就绪，已刷新最新状态，请重新确认。', 'warning');
      void refreshAutomation().catch(() => undefined);
      return;
    }
    if (!lockControls()) return;
    setFullScanBusy('start');
    void invoke<AutomationStatus>('start_full_scan', confirmation)
      .then(async (next) => {
        const receipt = await applyAutomation(next);
        setPendingFullScan(false);
        setPinnedPreview(null);
        if (receipt) say(FULL_SCAN_STARTED);
      })
      .catch((reason: unknown) => {
        say(errorText(reason), 'error');
        setPendingFullScan(false);
        setPinnedPreview(null);
        void refreshAutomation().catch(() => undefined);
      })
      .finally(() => {
        unlockControls();
        if (mounted.current) setFullScanBusy((current) => (current === 'start' ? null : current));
      });
  }

  function stopFullScan() {
    if (!lockControls()) return;
    setFullScanBusy('stop');
    void invoke<AutomationStatus>('stop_full_scan')
      .then(async (next) => {
        if (await applyAutomation(next)) say(FULL_SCAN_STOPPED);
      })
      .catch((reason: unknown) => say(errorText(reason), 'error'))
      .finally(() => {
        unlockControls();
        if (mounted.current) setFullScanBusy((current) => (current === 'stop' ? null : current));
      });
  }

  function setOrdinaryPause(paused: boolean) {
    if (!lockControls()) return;
    const update = paused ? invoke('pause_ai_queue') : invoke('resume_ai_queue');
    void update
      .then(async () => {
        if (!mounted.current) return;
        const [, receipt] = await Promise.all([refreshAutomation(), spendActions.refresh()]);
        if (!receipt) return;
        if (receipt.paused !== paused) throw new Error('未能确认暂停状态，请重新读取费用设置。');
        say(paused ? '已暂停' : '已继续');
      })
      .catch((reason: unknown) => spendActions.invalidate(reason))
      .finally(unlockControls);
  }
  function pauseAutomation() { setOrdinaryPause(true); }
  function resumeAutomation() { if (spend.snapshot && !globallyPaused) setOrdinaryPause(false); }

  async function setGlobalPause(paused: boolean) {
    if (!fullScanLock.current && await spendActions.setPaused(paused)) {
      say(paused ? '已暂停全部付费 AI' : '已恢复付费 AI 权限，各功能按下方已设额度运行');
    }
  }

  const state = automationState(automation);
  const current = spend.snapshot?.backgroundLimit;
  const scanPanel = fullScanPanel(automation);
  const countsLine = organizeCountsLine(automation);
  const readmeLine = readmeCheckText(automation?.lastReadmeCheck);
  const confirmingFullScan = !globallyPaused && pendingFullScan && scanPanel.kind === 'ready';

  return (
    <Section
      icon="auto_awesome"
      hue={222}
      title="额度与自动整理"
      hint={AUTO_ORGANIZE_DEFINITION}
      actions={automation && !globallyPaused && (
        <span className="hue-tile inline-flex h-6 shrink-0 items-center gap-1.5 rounded-full px-2.5 text-xs font-medium" style={{ '--h': state.hue } as CSSProperties}>
          <span className="size-1.5 rounded-full" style={{ background: `hsl(${state.hue} 70% 45%)` }} />
          {state.label}
        </span>
      )}
    >
      <SpendingStatus snapshot={spend.snapshot} />
      {spend.snapshot ? (
        <>
          <GlobalPauseBar paused={globallyPaused} busy={controlsBusy || spend.saving !== null} onChange={setGlobalPause} />
          {hasPendingUsage(spend.snapshot) && <EstimateReview busy={controlsBusy || spend.saving !== null}
            lock={lockControls} unlock={unlockControls} refresh={spendActions.refresh} say={say}
            onPreview={() => {
              spendActions.cancelBudget();
              setPendingBudget(null);
              setPendingFullScan(false);
              setPinnedPreview(null);
            }} />}
          <OnDemandPanel state={spend} session={spendActions} say={say} locked={controlsBusy} onIntent={() => {
            setPendingBudget(null);
            setPendingFullScan(false);
            setPinnedPreview(null);
          }} />
        </>
      ) : !spend.error ? (
        <p role="status" className="mb-3 flex items-center gap-2 text-sm text-on-surface-variant"><Spinner /> 正在读取费用设置</p>
      ) : null}
      {spend.error && (
        <div role="alert" className="mb-3 flex flex-wrap items-center gap-2 rounded-lg bg-error-container p-3 text-sm text-on-error-container">
          <span>{spend.error}</span><Button size="sm" onClick={readSettings}>重新读取费用设置</Button>
        </div>
      )}
      <details className="mb-3 border-b border-border pb-3 text-xs text-on-surface-variant">
        <summary className="cursor-pointer hover:text-foreground">查看详细说明</summary>
        <p className="mt-1.5 mb-0 leading-[1.6]">{AUTO_ORGANIZE_DETAIL}</p>
      </details>
      {desktop.platform === 'macos' && <p className="mb-3 text-xs text-on-surface-variant">{MAC_WINDOW_NOTE}</p>}

      {!globallyPaused && state.detail && !(!automation?.providerConfigured && scanPanel.kind === 'unavailable') ? (
        <div className="mb-3 flex flex-wrap items-center gap-2">
          <p className={cn('m-0 flex-1 text-[13px] leading-[1.6]', automation?.paused ? 'text-error' : 'text-on-surface-variant')}>
            {state.detail}
          </p>
          {automation && !automation.providerConfigured && onOpenAiSettings ? (
            <Button size="sm" onClick={onOpenAiSettings}>去设置 AI</Button>
          ) : null}
        </div>
      ) : null}
      {countsLine ? <p className="mt-0 mb-3 text-[13px] leading-[1.6] text-on-surface-variant">{countsLine}</p> : null}

      {!globallyPaused && automation?.paused ? (
        <div className="mb-3">
          <Button disabled={controlsBusy || !spend.snapshot} onClick={resumeAutomation}>继续整理</Button>
        </div>
      ) : null}

      <FullScanPanelView
        panel={scanPanel}
        onOpenAiSettings={!globallyPaused && automation && !automation.providerConfigured ? onOpenAiSettings : undefined}
        confirming={confirmingFullScan}
        confirmPreview={pinnedPreview}
        globallyPaused={globallyPaused}
        startDisabled={!budgetLoaded || controlsBusy || globallyPaused}
        startPrimary={pendingBudget === null && spend.pendingBudget === null}
        starting={fullScanBusy === 'start'}
        stopping={fullScanBusy === 'stop'}
        onAsk={askFullScan}
        onCancel={() => {
          setPendingFullScan(false);
          setPinnedPreview(null);
        }}
        onStart={startFullScan}
        onStop={stopFullScan}
      />
      {readmeLine ? <p className="mt-0 mb-3 text-xs leading-[1.6] text-subtle">{readmeLine}</p> : null}

      <b className="mb-1 block text-[13px] font-medium text-foreground">{DAILY_ORGANIZE_TITLE}</b>
      <p className="mt-0 mb-2 text-xs leading-[1.6] text-on-surface-variant">{DAILY_ORGANIZE_DESCRIPTION}</p>
      {automation?.unlimited === true && automation.enabled ? (
        <p className="mt-0 mb-2 text-xs leading-[1.6] text-on-surface-variant">{DAILY_ORGANIZE_DURING_SCAN}</p>
      ) : null}
      <div className="grid grid-cols-2 gap-2 min-[1000px]:grid-cols-4">
        {BUDGET_PRESETS.map((preset) => {
          const selected = preset.tokens === current;
          const pending = preset.tokens === pendingBudget;
          return (
            <button
              key={preset.tokens}
              type="button"
              disabled={!budgetLoaded || controlsBusy}
              aria-pressed={selected}
              onClick={() => chooseBudget(preset.tokens)}
              className={cn(
                'rounded-lg border px-3.5 py-3 text-left transition-all disabled:opacity-60',
                selected ? 'border-primary bg-accent shadow-[inset_0_0_0_1px_var(--color-primary)]' : pending ? 'border-primary border-dashed bg-card' : 'border-border bg-card hover:border-input hover:shadow-sm',
              )}
            >
              <b className={cn('block text-sm font-semibold', selected ? 'text-accent-foreground' : 'text-foreground')}>{preset.title}{selected && automation?.paused ? " · 已选，暂停中" : ""}</b>
              <span className="mt-0.5 block text-xs leading-[1.5] text-on-surface-variant">{preset.hint}</span>
            </button>
          );
        })}
      </div>

      {pendingBudget !== null ? (
        <div className="mt-3 rounded-lg border border-primary/40 bg-accent p-4 text-sm leading-[1.7] text-foreground">
          <p className="m-0">
            {dailyBudgetConfirmLead(pendingBudget)}（约 {formatReadableTokens(pendingBudget)} token，具体花多少钱以你服务商的账单为准）。用到额度就停。随时可以暂停或关闭。
          </p>
          <div className="mt-3 flex gap-2">
            <Button variant="primary" disabled={controlsBusy} onClick={() => saveBudget(pendingBudget)}>确认开启</Button>
            <Button disabled={controlsBusy} onClick={() => setPendingBudget(null)}>取消</Button>
          </div>
        </div>
      ) : null}

      <div className="mt-2.5 flex flex-wrap items-center justify-between gap-2">
        <div>
          {customOpen ? (
            <div className="flex flex-wrap items-center gap-2">
              <label className="text-[13px] text-on-surface-variant" htmlFor="daily-budget">自定义每天额度（token）</label>
              <input
                id="daily-budget"
                className="h-8 w-36 rounded-md border border-input bg-card px-2.5 text-sm outline-none focus:border-primary"
                type="number"
                min={0}
                step={1000}
                inputMode="numeric"
                value={budgetInput}
                onChange={(event) => setBudgetDraft(event.target.value)}
              />
              <Button disabled={!budgetLoaded || controlsBusy} onClick={requestSaveCustom}>保存</Button>
              <span className="text-xs text-subtle">约 {approxRepos(Number(budgetInput) || 0)} 个工具 / 天</span>
            </div>
          ) : (
            <Button variant="text" onClick={() => setCustomOpen(true)}>自定义额度</Button>
          )}
        </div>
        {!globallyPaused && automation && !automation.paused && automation.enabled ? (
          <Button variant="text" disabled={controlsBusy} onClick={pauseAutomation}>暂停</Button>
        ) : null}
      </div>

      <SpendMetrics snapshot={spend.snapshot} model={automation?.model} />
    </Section>
  );
}
