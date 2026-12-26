import { useEffect, useRef, useState } from 'react';
import { Button } from '@/components/kit';
import { type AiSpendSnapshot, needsBudgetConfirmation } from '@/lib/ai-spend';
import { formatReadableTokens, hasPendingUsage, ON_DEMAND_PRESETS, onDemandConfirmation, parseOnDemandBudget, spendBreakdown, spendMetrics } from '@/lib/ai-spend-view';
import type { SpendSettingsSession, SpendSettingsState } from '@/lib/spend-settings-state';
import { cn } from '@/lib/utils';
import { Metric } from './shared';

export function SpendingStatus({ snapshot: s }: { snapshot: AiSpendSnapshot | null }) {
  const unknown = '状态待确认';
  const paid = !s ? unknown : s.pauseAllPaidAi ? '已暂停' : '已允许';
  const bothOff = s && !s.pauseAllPaidAi && s.onDemandLimit === 0 && s.backgroundLimit === 0 &&
    !s.fullScanActive && !needsBudgetConfirmation(s.onDemandLimit);
  const background = !s ? unknown : s.paused ? '已暂停' : s.backgroundLimit > 0 ? '已开启' : '未开启';
  const demand = !s || needsBudgetConfirmation(s.onDemandLimit) ? unknown :
    s.onDemandLimit === 0 ? '未开启' : `${formatReadableTokens(s.onDemandLimit)} token`;
  return (
    <div role="group" aria-label="付费 AI 授权状态" aria-live="polite"
      className="mb-3 flex flex-wrap gap-x-4 gap-y-1 text-sm font-medium text-foreground">
      <span>{bothOff ? '总开关：未暂停' : '付费 AI：' + paid}</span><span>后台自动整理：{background}</span><span>按需额度：{demand}</span>
    </div>
  );
}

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
          : '暂停后不再发送新的付费 AI 请求。已发出的请求仍可能产生费用，本地查找和已有内容照常可用。'}</p>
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

export function OnDemandPanel({ state, session, onIntent, say, locked = false }: {
  state: SpendSettingsState; session: SpendSettingsSession; onIntent: () => void; say: (message: string) => void; locked?: boolean;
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
      confirmation.current?.scrollIntoView({ block: 'center' });
      confirmation.current?.querySelector<HTMLButtonElement>('button')?.focus({ preventScroll: true });
    }
  }, [pendingBudget]);
  useEffect(() => {
    if (customOpen) input.current?.focus();
  }, [customOpen]);
  if (!snapshot) return null;
  const current = snapshot.onDemandLimit;
  const busy = locked || saving !== null;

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
    if (locked || session.getSnapshot().saving) return;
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
      <p className="mt-1 mb-3 text-[13px] leading-relaxed text-on-surface-variant">「找方案」的 AI 精选、中文阅读翻译和「发现」的中文找工具共用这笔额度。只开启这里，不会启动后台自动整理。用 AI 起草频道条件也会使用这笔额度。</p>
      {needsBudgetConfirmation(current) && <p role="status" className="mb-3 text-sm text-on-surface-variant">旧按需额度为 {formatReadableTokens(current)} token，低于 2 万 token。请重新选择并确认，或选「关闭」。确认前不会发送按需请求。</p>}
      <div className="grid grid-cols-1 gap-2 min-[520px]:grid-cols-2 min-[1000px]:grid-cols-4">
        {ON_DEMAND_PRESETS.map(({ tokens, title, hint }) => (
          <button key={tokens} type="button" disabled={busy} aria-pressed={tokens === current}
            className={cn('min-w-0 rounded-lg border px-3.5 py-3 text-left focus-visible:outline-2 focus-visible:outline-primary disabled:opacity-60',
              tokens === current ? 'border-primary bg-accent' : tokens === pendingBudget ? 'border-primary bg-accent/40' : 'border-border bg-card hover:border-input')}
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
            onKeyDown={event => { if (event.key === 'Enter' && !event.nativeEvent.isComposing && event.nativeEvent.keyCode !== 229) { event.preventDefault(); chooseCustom(event.currentTarget); } }} />
          <Button disabled={busy} onClick={event => chooseCustom(event.currentTarget)}>保存</Button>
          {draft !== null && draft !== String(current) && pendingBudget === null ? (
            <span role="status" className="text-xs text-warning">修改未保存，请点「保存」</span>
          ) : null}
        </> : <Button variant="text" disabled={busy} onClick={() => { session.cancelBudget(); setCustomOpen(true); }}>自定义按需额度</Button>}
        {!ON_DEMAND_PRESETS.some(preset => preset.tokens === current) && <span className="text-xs text-subtle">当前按需额度：{formatReadableTokens(current)} token</span>}
        {problem && <p role="alert" id="on-demand-error" className="m-0 w-full text-sm text-error">{problem}</p>}
      </div>
    </section>
  );
}

function QuotaBar({ used, remaining, limit }: { used: number; remaining: number; limit: number }) {
  if (limit <= 0) return null;
  // 按后台返回的实际余额画占用段。单独授权的整理也可结转，但不挤占日额。
  const reserved = Math.max(0, limit - remaining - used);
  const usedPct = Math.min(100, Math.max(0, (used / limit) * 100));
  const reservedPct = Math.min(100 - usedPct, Math.max(0, (reserved / limit) * 100));
  const totalPct = usedPct + reservedPct;
  const fill = totalPct >= 95 ? 'bg-error' : totalPct >= 80 ? 'bg-warning' : 'bg-primary';
  return (
    <div className="mt-1.5 flex h-2 w-full overflow-hidden rounded-full bg-surface-container" aria-hidden="true">
      {usedPct > 0 ? <div className={cn('h-full transition-all', fill)} style={{ width: `${usedPct}%` }} /> : null}
      {reservedPct > 0 ? (
        <div
          className="h-full opacity-55 transition-all"
          style={{
            width: `${reservedPct}%`,
            backgroundImage: 'repeating-linear-gradient(45deg, currentColor 0 3px, transparent 3px 6px)',
            color: totalPct >= 95 ? 'var(--color-error)' : totalPct >= 80 ? 'var(--color-warning)' : 'var(--color-primary)',
          }}
        />
      ) : null}
    </div>
  );
}

export function SpendMetrics({ snapshot, model }: { snapshot: AiSpendSnapshot | null; model?: string | null }) {
  const grid = 'mt-4 grid grid-cols-1 gap-2.5 min-[700px]:grid-cols-3';
  if (!snapshot) return <div className={grid}>
    {['按需额度（24 小时）', '每天自动整理额度', '后台队列与 24 小时总计'].map(label =>
      <Metric key={label} label={label} value="状态待确认" sub="" />)}
  </div>;
  const { onDemand, background, queue, detail } = spendMetrics(snapshot);
  const breakdown = spendBreakdown(snapshot);
  return (
    <div className={grid}>
      <Metric {...onDemand} footer={<QuotaBar used={snapshot.onDemandUsed} remaining={snapshot.onDemandRemaining} limit={needsBudgetConfirmation(snapshot.onDemandLimit) ? 0 : snapshot.onDemandLimit} />} />
      <Metric {...background} footer={<QuotaBar used={snapshot.backgroundUsed} remaining={snapshot.backgroundRemaining} limit={snapshot.backgroundLimit} />} />
      <Metric {...queue} title={model ? `当前模型：${model}` : undefined} />
      <p className="m-0 text-xs leading-relaxed text-subtle min-[700px]:col-span-3">预留是发出请求前暂时占用的额度。
        {hasPendingUsage(snapshot) && '还没收到实际用量的请求会继续占用额度，不会重复计入已用。暂时不能清空资料库，可以先备份。'}</p>
      {Boolean(snapshot.onDemandCarried || snapshot.backgroundCarried) &&
        <p className="m-0 text-xs leading-relaxed text-subtle min-[700px]:col-span-3">结转的估算不计入已用，从原请求起保留 24 小时。后台合计含单独确认的整理和重做，这两项不占每天自动整理额度。</p>}
      {detail && <p className="m-0 text-xs leading-relaxed text-subtle min-[700px]:col-span-3">{detail}</p>}
      {breakdown.length > 0 && <ul aria-label="各用途费用明细" className="m-0 list-none space-y-1 p-0 text-xs leading-relaxed text-on-surface-variant min-[700px]:col-span-3">
        {breakdown.map(line => <li key={line}>{line}</li>)}
      </ul>}
    </div>
  );
}
