import { useState } from 'react';
import type { ItemProgressView } from '@/hooks/use-item-progress';
import { labels, needsAttention, stageText, steps, summary } from '@/lib/item-progress';
import { Button } from '@/components/kit';
import { Icon } from '@/components/ui/icon';

export function ProgressPanel({ view, settings }: { view: ItemProgressView; settings?: () => void }) {
  const [expanded, expand] = useState<boolean | null>(null);
  const { data, busy, message } = view;
  const attention = !!data && needsAttention(data);
  const open = expanded ?? attention;
  const refresh = view.refresh && <Button size="sm" variant="text" className="h-7 px-1 text-xs" onClick={view.refresh}>刷新进度</Button>;
  return (
    <section aria-label="整理进度" className="mt-3 rounded-lg border border-border px-3 text-[13px]">
      {data ? (
        <button type="button" aria-expanded={open} onClick={() => expand(!open)}
          className="flex min-h-10 w-full flex-wrap items-center gap-2 py-2 text-left hover:text-primary">
          <Icon
            name={attention ? 'error' : 'check_circle'}
            size={16}
            className={attention ? 'shrink-0 text-destructive' : 'shrink-0 text-primary'}
          />
          <span aria-live="polite" className="min-w-0 flex-1">已入库 · {summary(data)}</span>
          <span className="hidden items-center gap-1 text-[11px] text-on-surface-variant sm:inline-flex" aria-hidden="true">
            {[
              { label: '入库', done: true },
              { label: '说明', done: data.readme.state === 'done' },
              { label: '整理', done: data.card.state === 'done' },
            ].map((node, index) => (
              <span key={node.label} className="inline-flex items-center gap-1">
                {index > 0 ? <span className={`h-px w-2.5 ${node.done ? 'bg-primary' : 'bg-border'}`} /> : null}
                <span className={`size-1.5 rounded-full ${node.done ? 'bg-primary' : 'bg-border'}`} />
                <span className={node.done ? 'text-foreground' : undefined}>{node.label}</span>
              </span>
            ))}
          </span>
          <span className="text-xs text-on-surface-variant">进度</span>
          <Icon name={open ? 'expand_less' : 'expand_more'} size={16} />
        </button>
      ) : null}
      {open && data ? (
        <div className="border-t border-border py-2">
          <dl>
            <div className="flex items-center justify-between gap-2 py-1"><dt>收藏</dt><dd>已入库</dd></div>
            {steps.map(key => {
              const stage = data[key];
              return (
                <div key={key} tabIndex={-1} className="flex flex-wrap items-center justify-between gap-x-2 py-1">
                  <dt>{labels[key]}{key === 'readme' ? ' (README)' : ''}</dt>
                  <dd className="flex flex-wrap items-center justify-end gap-2">
                    <span className="text-on-surface-variant">{stageText(data, key)}</span>
                    {stage.retryable ? (
                      <Button variant="text" size="sm" className="h-7 px-1 text-xs" disabled={!!busy} onClick={event => {
                        expand(true);
                        event.currentTarget.closest<HTMLElement>("[tabindex]")?.focus({ preventScroll: true });
                        view.retry(key);
                      }}>{busy === key ? '正在重试…' : '重试' + labels[key]}</Button>
                    ) : null}
                  </dd>
                  {stage.reason ? <dd className="w-full pb-1 text-xs leading-5 text-destructive">{stage.reason}</dd> : null}
                </div>
              );
            })}
          </dl>
          <div className="mt-1 flex items-center justify-end gap-3 border-t border-border pt-1.5">
            {settings && ['paused', 'budget', 'unsettled'].includes(data.card.state) ?
              <Button variant="text" size="sm" className="h-7 px-1 text-xs" onClick={settings}>查看整理设置</Button> : null}
            {refresh}
          </div>
        </div>
      ) : null}
      {message || !data ? <div role="status" className="flex min-h-10 flex-wrap items-center justify-between gap-2 py-1">
        {message || '正在读取进度…'}{message && !data ? refresh : null}
      </div> : null}
    </section>
  );
}
