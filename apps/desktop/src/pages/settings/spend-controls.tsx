import { useEffect, useRef, useState } from 'react';
import { Button } from '@/components/kit';
import type { AiSpendSnapshot } from '@/lib/ai-spend';
import { ON_DEMAND_PRESETS, onDemandConfirmation, parseOnDemandBudget, spendMetrics } from '@/lib/ai-spend-view';
import type { SpendSettingsSession, SpendSettingsState } from '@/lib/spend-settings-state';
import { cn } from '@/lib/utils';
import { Metric } from './shared';

export function GlobalPauseBar({ paused, busy, onChange }: {
  paused: boolean; busy: boolean; onChange: (paused: boolean) => void | Promise<void>;
}) {
  return (
    <div className={cn('mb-4 flex flex-wrap items-center gap-3 rounded-lg border p-3',
      paused ? 'border-error/40 bg-error-container text-on-error-container' : 'border-border bg-card')}>
      <div className="min-w-0 flex-1 basis-64 text-sm leading-relaxed" aria-live="polite">
        {paused ? <strong className="mb-1 block w-fit rounded-full bg-error/10 px-2 py-0.5 text-xs text-error">已暂停全部付费 AI</strong> : null}
        <p className="m-0">{paused
          ? '已停止发出任何新的付费 AI 请求（包括每天自动整理、整理现有收藏、找方案 AI 精选和连接测试）。已有的中文说明、本地缓存和查找照常可用。'
          : '需要时可一键停掉所有会产生费用的 AI 请求；已有的中文说明、缓存和本地查找照常可用。'}</p>
      </div>
      <Button disabled={busy} onClick={async event => {
        const trigger = event.currentTarget;
        await onChange(!paused);
        requestAnimationFrame(() => {
          if (trigger.isConnected && document.activeElement === document.body) trigger.focus({ preventScroll: true });
        });
      }}>{paused ? '恢复付费 AI 权限' : '暂停全部付费 AI'}</Button>
    </div>
  );
}

export function OnDemandPanel({ state, session, onIntent, say }: {
  state: SpendSettingsState; session: SpendSettingsSession; onIntent: () => void; say: (message: string) => void;
}) {
  const [customOpen, setCustomOpen] = useState(false);
  const [draft, setDraft] = useState<string | null>(null);
  const [problem, setProblem] = useState('');
  const confirmation = useRef<HTMLDivElement>(null);
  const input = useRef<HTMLInputElement>(null);
  const opener = useRef<HTMLElement | null>(null);
  const { snapshot, pendingBudget, saving } = state;
  useEffect(() => {
    if (pendingBudget !== null) {
      confirmation.current?.scrollIntoView({ block: 'nearest' });
      confirmation.current?.querySelector<HTMLButtonElement>('button')?.focus({ preventScroll: true });
    }
  }, [pendingBudget]);
  useEffect(() => {
    if (customOpen) input.current?.focus();
  }, [customOpen]);
  if (!snapshot) return null;
  const current = snapshot.onDemandLimit;
  const busy = saving !== null;

  function returnFocus() {
    const trigger = opener.current;
    requestAnimationFrame(() => {
      if (trigger?.isConnected && (document.activeElement === document.body || confirmation.current?.contains(document.activeElement))) {
        trigger.focus({ preventScroll: true });
      }
    });
  }
  function cancel() { session.cancelBudget(); returnFocus(); }

  async function choose(tokens: number, trigger: HTMLElement) {
    if (session.getSnapshot().saving) return;
    opener.current = trigger;
    setProblem('');
    onIntent();
    if (await session.chooseBudget(tokens)) {
      setDraft(null);
      say('已关闭按需 AI 额度');
    }
  }
  function chooseCustom(trigger: HTMLElement) {
    const parsed = parseOnDemandBudget(draft ?? String(current));
    if (typeof parsed === 'string') {
      session.cancelBudget();
      setProblem(parsed);
      input.current?.focus();
      return;
    }
    void choose(parsed, trigger);
  }
  async function confirmBudget() {
    if (await session.confirmBudget()) {
      setDraft(null);
      say('已保存按需 AI 额度');
      returnFocus();
    }
  }
  return (
    <section className="mb-4 rounded-lg border border-border p-4" aria-labelledby="on-demand-title" onKeyDown={event => {
      if (event.key === 'Escape' && pendingBudget !== null && !busy) {
        event.preventDefault(); event.stopPropagation(); cancel();
      }
    }}>
      <h4 id="on-demand-title" className="m-0 text-base font-semibold text-foreground">按需 AI 额度（按滚动 24 小时计）</h4>
      <p className="mt-1 mb-3 text-[13px] leading-relaxed text-on-surface-variant">用于你主动触发的 AI 功能（目前含「找方案」AI 精选，后续中文阅读和搜项目也共用这笔额度）。与下方的后台自动整理互不影响；只开启这里不会启动后台自动整理。</p>
      <div className="grid grid-cols-1 gap-2 min-[520px]:grid-cols-2 min-[1000px]:grid-cols-4">
        {ON_DEMAND_PRESETS.map(({ tokens, title, hint }) => (
          <button key={tokens} type="button" disabled={busy} aria-pressed={tokens === current}
            className={cn('min-w-0 rounded-lg border px-3.5 py-3 text-left focus-visible:outline-2 focus-visible:outline-primary disabled:opacity-60',
              tokens === current ? 'border-primary bg-accent' : tokens === pendingBudget ? 'border-dashed border-primary' : 'border-border bg-card hover:border-input')}
            onClick={event => { setDraft(null); void choose(tokens, event.currentTarget); }}>
            <b className="block text-sm font-semibold text-foreground">{title}</b>
            <span className="mt-0.5 block text-xs leading-normal text-on-surface-variant">{hint}</span>
          </button>
        ))}
      </div>
      {pendingBudget !== null ? (
        <div ref={confirmation} role="group" aria-label="确认按需额度" aria-describedby="on-demand-confirmation"
          className="mt-3 rounded-lg border border-primary/40 bg-accent p-4 text-sm leading-relaxed">
          <p id="on-demand-confirmation" className="m-0">{onDemandConfirmation(pendingBudget)}</p>
          <div className="mt-3 flex flex-wrap gap-2">
            <Button variant="primary" loading={saving === 'budget'} disabled={busy} onClick={() => void confirmBudget()}>确认开启</Button>
            <Button disabled={busy} onClick={cancel}>取消</Button>
          </div>
        </div>
      ) : null}
      <div className="mt-3 flex flex-wrap items-center gap-2 text-sm">
        {customOpen ? <>
          <label htmlFor="on-demand-custom">自定义按需额度（token）</label>
          <input ref={input} id="on-demand-custom" type="text" inputMode="numeric" maxLength={32} disabled={busy}
            className="h-8 w-36 rounded-md border border-input bg-card px-2.5 focus:border-primary"
            value={draft ?? String(current)} aria-invalid={Boolean(problem)} aria-describedby={problem ? 'on-demand-error' : undefined}
            onChange={event => { setDraft(event.target.value); setProblem(''); session.cancelBudget(); }}
            onKeyDown={event => { if (event.key === 'Enter' && !event.nativeEvent.isComposing) { event.preventDefault(); chooseCustom(event.currentTarget); } }} />
          <Button disabled={busy} onClick={event => chooseCustom(event.currentTarget)}>保存</Button>
        </> : <Button variant="text" disabled={busy} onClick={() => { session.cancelBudget(); setCustomOpen(true); }}>自定义按需额度</Button>}
        {!ON_DEMAND_PRESETS.some(preset => preset.tokens === current) && <span className="text-xs text-subtle">当前按需额度：{current} token</span>}
        {problem && <p role="alert" id="on-demand-error" className="m-0 w-full text-sm text-error">{problem}</p>}
      </div>
    </section>
  );
}

export function SpendMetrics({ snapshot, model }: { snapshot: AiSpendSnapshot; model?: string | null }) {
  const { onDemand, background, queue, detail } = spendMetrics(snapshot);
  return (
    <div className="mt-4 grid grid-cols-1 gap-2.5 min-[700px]:grid-cols-3">
      <Metric {...onDemand} />
      <Metric {...background} />
      <Metric {...queue} title={model ? `当前模型：${model}` : undefined} />
      {detail ? <p className="m-0 text-xs leading-relaxed text-subtle min-[700px]:col-span-3">{detail}</p> : null}
    </div>
  );
}
