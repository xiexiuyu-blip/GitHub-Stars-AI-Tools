import { invoke } from '@tauri-apps/api/core';
import { useEffect, useRef, useState } from 'react';
import { Button } from '@/components/kit';
import { formatReadableTokens } from '@/lib/ai-spend-view';
import { errorText } from './shared';

const sources: Record<string, string> = {
  read: '阅读翻译', search: '中文找工具', 'solve-rerank': 'AI 精选', probe: '连接测试，不占按需额度',
  legacy: '旧版记录', background: '每天自动整理', 'single-redo': '单项重做', 'full-scan': '整理现有收藏',
};
type Entry = { scope: string; requestedAt: number; byBookingTime?: boolean; known: number; reserved: number; withinWindow: boolean };
type Review = { previewId: string | null; onDemand: Entry[]; background: Entry[] };
type Props = {
  busy: boolean;
  lock: () => boolean;
  unlock: () => void;
  onPreview: () => void;
  refresh: () => Promise<unknown>;
  say: (message: string, tone?: 'success' | 'error') => void;
};

function validEntry(row: Entry, demand: boolean) {
  if (!row || typeof row.scope !== 'string' || !Object.hasOwn(sources, row.scope) ||
      ['read', 'search', 'solve-rerank', 'probe'].includes(row.scope) !== demand) return false;
  return row.reserved > 0 && typeof row.withinWindow === 'boolean' &&
    Number.isSafeInteger(row.requestedAt) && Number.isFinite(new Date(row.requestedAt * 1000).getTime()) &&
    [row.known, row.reserved].every(n => Number.isSafeInteger(n) && n >= 0);
}

function sameEntries(expected: Entry[], actual: Entry[]) {
  return expected.length === actual.length && expected.every((entry, i) => {
    const next = actual[i];
    return entry.scope === next.scope && entry.requestedAt === next.requestedAt &&
      entry.byBookingTime === next.byBookingTime && entry.known === next.known && entry.reserved === next.reserved && entry.withinWindow === next.withinWindow;
  });
}

function ReviewGroup({ title, rows }: { title: string; rows: Entry[] }) {
  return (
    <div>
      <h5 className="mt-2 mb-1 text-sm font-semibold">{title} · {rows.length} 条</h5>
      {rows.length > 0 && <ul aria-label={title} className="m-0 list-none divide-y divide-border p-0 text-xs">
        {rows.map(({ scope, requestedAt, byBookingTime, known, reserved, withinWindow }, i) =>
          <li className="flex flex-wrap gap-x-3 py-1 leading-relaxed" key={i}>
            <span>{new Date(requestedAt * 1000).toLocaleString('zh-CN', { hour12: false })}{byBookingTime && '（按记账时间）'} · {sources[scope]}</span>
            <span>已知 {formatReadableTokens(known)} token · 预留 {formatReadableTokens(reserved)} token</span>
            <span>{withinWindow ? '仍在 24 小时内' : scope === 'probe' ? '已满 24 小时' : '已满 24 小时，确认后不再占额'}</span>
          </li>)}
      </ul>}
    </div>
  );
}

export function EstimateReview({ busy, lock, unlock, refresh, onPreview, say }: Props) {
  const [review, setReview] = useState<Review | null>(null);
  const [problem, setProblem] = useState('');
  const [empty, setEmpty] = useState(false);
  const panel = useRef<HTMLDivElement>(null);
  const opener = useRef<HTMLDivElement>(null);
  const mounted = useRef(true);
  useEffect(() => {
    mounted.current = true;
    return () => { mounted.current = false; };
  }, []);
  useEffect(() => {
    if (review) panel.current?.focus();
  }, [review]);

  function dismiss() {
    setReview(null);
    requestAnimationFrame(() => opener.current?.querySelector('button')?.focus());
  }

  async function request(confirmed: boolean) {
    const previewId = confirmed ? review?.previewId : null;
    if ((confirmed && !previewId) || !lock()) return;
    setProblem('');
    setEmpty(false);
    let reread = confirmed;
    try {
      if (!confirmed) onPreview();
      const result = await invoke<Review>('review_ai_estimates', { previewId, confirmed });
      if (!mounted.current) return;
      const invalid = new Error('无法核对这批记录，请重新预览。');
      if (!Array.isArray(result?.onDemand) || !Array.isArray(result.background) ||
          !result.onDemand.every(row => validEntry(row, true)) || !result.background.every(row => validEntry(row, false))) throw invalid;
      if (confirmed) {
        if (!review || result.previewId !== null || !sameEntries(review.onDemand, result.onDemand) ||
            !sameEntries(review.background, result.background)) throw invalid;
        dismiss();
        say('已按预留量结转，收到实际用量后会自动核对');
      } else if (!result.onDemand.length && !result.background.length && result.previewId === null) {
        reread = true;
        setEmpty(true);
      } else {
        if (typeof result.previewId !== 'string' || !result.previewId.trim()) throw invalid;
        setReview(result);
      }
    } catch (reason) {
      if (mounted.current) {
        dismiss();
        const message = errorText(reason);
        setProblem(message);
        say(message, 'error');
      }
    } finally {
      if (reread && mounted.current) await refresh();
      unlock();
    }
  }

  return (
    <section aria-labelledby="estimate-title" className="mb-4 rounded-lg border border-border p-4 text-sm leading-relaxed"
      onKeyDown={event => {
        if (review && !busy && event.key === 'Escape' && !event.nativeEvent.isComposing) {
          event.preventDefault(); event.stopPropagation(); dismiss();
        }
      }}>
      <div ref={opener} className="flex flex-wrap items-center justify-between gap-2">
        <h4 id="estimate-title" className="m-0 text-base font-semibold">历史用量待核对</h4>
        {!review && <Button disabled={busy} onClick={() => void request(false)}>按预留量结转</Button>}
      </div>
      <p className="mt-1 mb-0 text-on-surface-variant">有些请求已结束，服务商还没返回完整用量。你可以先预览，再确认。</p>
      <p className="mt-1 mb-0 text-on-surface-variant">确认前，缺少用量的部分会继续预留。确认后，从原请求发出时算满 24 小时就释放预留。结转不会重发请求或额外扣费。</p>
      {empty && <p role="status" className="mt-2 mb-0">暂时没有可结转的记录。仍在请求或记账的用量请稍后再核对。</p>}
      {problem && <p role="alert" className="mt-2 mb-0 text-error">{problem}</p>}
      {review && <div ref={panel} tabIndex={-1} role="group" aria-label="预览结转记录" className="mt-3 rounded-md bg-surface-container-low p-3">
        <div className="max-h-56 overflow-y-auto">
          <ReviewGroup title="按需 AI" rows={review.onDemand} />
          <ReviewGroup title="后台整理" rows={review.background} />
        </div>
        <p className="mt-2 mb-0">已知用量照常计算。预留的估算部分从原请求起占额 24 小时，不算实付。收到完整用量后会替换估算。</p>
        <p className="mt-1 mb-0 text-xs text-on-surface-variant">连接测试不占按需额度。单独确认的整理和重做不占每天自动整理额度。结转不会重发请求或开启额度。</p>
        <div className="mt-3 flex flex-wrap gap-2">
          <Button disabled={busy} onClick={() => void request(true)}>确认结转</Button>
          <Button disabled={busy} onClick={dismiss}>取消</Button>
        </div>
      </div>}
    </section>
  );
}
