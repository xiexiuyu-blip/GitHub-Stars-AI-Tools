import type { AiSpendSnapshot } from './ai-spend';
import { formatTokens } from './automation-view';

export const ON_DEMAND_PRESETS = [
  { tokens: 0, title: '关闭', hint: '不调用按需付费 AI；本地查找与已有缓存照常用' },
  { tokens: 50_000, title: '轻量', hint: '每 24 小时最多 5 万 token，适合偶尔用几次 AI 精选' },
  { tokens: 200_000, title: '常用', hint: '每 24 小时最多 20 万 token，日常主动查找够用' },
  { tokens: 600_000, title: '充裕', hint: '每 24 小时最多 60 万 token，高频主动使用时选' },
] as const;

export function parseOnDemandBudget(raw: string): number | string {
  const text = raw.trim();
  if (!text) return '请先填写按需额度';
  if (text.startsWith('-')) return '按需额度不能小于 0';
  if (!/^\d+$/.test(text)) return '按需额度要填整数';
  const tokens = Number(text);
  if (tokens > 2_000_000) return '按需额度最高为 200 万 token';
  if (tokens > 0 && tokens < 4000) return '按需额度至少要 4000 token，再少连一次 AI 精选都不够用（要关闭就填 0）';
  return tokens;
}

export function onDemandConfirmation(tokens: number): string {
  return `每 24 小时按需最多使用约 ${formatTokens(tokens)} token（其中「找方案」AI 精选最多可用 ${formatTokens(Math.min(300_000, Math.floor(tokens / 2)))} token；具体费用以服务商账单为准）。不会启动后台自动整理，用到上限即停，随时可以关闭。`;
}

function reservation(n: number): string {
  return n > 0 ? `（另有处理中预留 ${n}）` : '';
}

export function dailyBudgetMetric(s: AiSpendSnapshot) {
  return {
    label: '每天自动整理额度',
    value: s.pauseAllPaidAi ? '已全局暂停' : s.backgroundLimit === 0 ? '未开启' : `还剩 ${s.backgroundRemaining} token`,
    sub: `${s.paused ? '已暂停 · ' : ''}已用 ${s.backgroundUsed}${reservation(s.backgroundReserved)} / 上限 ${s.backgroundLimit}`,
  };
}

export function spendMetrics(s: AiSpendSnapshot) {
  const held = reservation(s.onDemandReserved);
  const disabled = s.onDemandLimit === 0;
  const rows = [
    ['整理现有收藏', s.fullScan24h], ['单项重做', s.singleRedo24h],
    ['连接测试', s.probe24h], ['旧版记录', s.legacy24h],
  ] as const;
  const parts = rows.filter(([, n]) => n > 0).map(([name, n]) => `${name} ${n}`);
  return {
    onDemand: {
      label: '按需额度（24 小时）',
      value: s.pauseAllPaidAi ? '已全局暂停' : disabled ? '未开启' : `还剩 ${s.onDemandRemaining} token`,
      sub: s.pauseAllPaidAi ? `最近 24 小时已用 ${s.onDemandUsed} token${held} · 上限 ${s.onDemandLimit}` :
        disabled ? (s.onDemandUsed > 0 ? `最近 24 小时已用 ${s.onDemandUsed} token` : '开启后才可使用按需 AI') :
        `已用 ${s.onDemandUsed}${held} / 上限 ${s.onDemandLimit}`,
    },
    background: dailyBudgetMetric(s),
    queue: {
      label: '后台队列与 24 小时总计', value: `排队 ${s.queued} 个`,
      sub: `进行中 ${s.running} · 失败 ${s.failed} · 24 小时全部 AI 共用约 ${s.total24h} token`,
    },
    detail: parts.length ? `含${parts.join(' · ')}` : '',
  };
}
