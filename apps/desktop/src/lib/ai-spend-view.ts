import { type AiSpendSnapshot, MAX_ON_DEMAND_BUDGET, needsBudgetConfirmation } from './ai-spend';
import { type AutomationStatus } from './automation-view';

export const ON_DEMAND_PRESETS = [
  { tokens: 0, title: '关闭', hint: '关闭按需付费 AI，本地查找和已有缓存照常用' },
  { tokens: 100_000, title: '轻量', hint: '每 24 小时 10 万 token' },
  { tokens: 300_000, title: '常用', hint: '每 24 小时 30 万 token' },
  { tokens: 1_000_000, title: '充裕', hint: '每 24 小时 100 万 token' },
] as const;

export function parseOnDemandBudget(raw: string): number | string {
  const text = raw.trim();
  if (!text) return '请先填写按需额度';
  if (text.startsWith('-')) return '按需额度不能小于 0';
  if (!/^\d+$/.test(text)) return '按需额度要填整数';
  const tokens = Number(text);
  if (tokens > MAX_ON_DEMAND_BUDGET) return '按需额度最高为 200 万 token';
  if (needsBudgetConfirmation(tokens)) return '按需额度最低为 2 万 token，填 0 可关闭。';
  return tokens;
}

// 常用的「万」刻度便于阅读，自定义确认绝不四舍五入用户将授权的整数。
export function formatReadableTokens(n: number): string {
  if (n >= 10_000 && n % 10_000 === 0) return `${n / 10_000} 万`;
  return Math.trunc(n).toLocaleString('en-US');
}
const exactTokens = formatReadableTokens;
const amount = (n: number) => exactTokens(n) + ' token';

export function hasPendingUsage(s: AiSpendSnapshot) {
  return s.onDemandPending > 0 || s.backgroundPending > 0 || s.rerankPending > 0 ||
    extraScopes.some(([, key]) => s[`${key}Pending`] > 0);
}

export function onDemandConfirmation(tokens: number): string {
  const cap = Math.min(300_000, Math.floor(tokens / 2));
  return `按需额度为每 24 小时 ${exactTokens(tokens)} token，其中「找方案」AI 精选最多可用 ${exactTokens(cap)} token。发送前会先预留，剩余额度不足就不发送。只开启这里不会启动后台自动整理。具体费用以服务商账单为准。`;
}

// 整理详情有独立的读取周期。只从同一份费用回执取权限，迟到的 enabled 不得覆盖它。
export function mergeSpendStatus(details: AutomationStatus | null, s: AiSpendSnapshot | null): AutomationStatus | null {
  if (!details || !s) return null;
  return {
    ...details, enabled: (s.backgroundLimit > 0 || s.fullScanActive) && !s.paused && !s.pauseAllPaidAi,
    paused: s.paused, pauseAllPaidAi: s.pauseAllPaidAi, dailyBudgetTokens: s.backgroundLimit,
    unlimited: s.fullScanActive, fullScan: s.fullScanActive ? details.fullScan : null,
    budgetRemaining: s.backgroundRemaining, queued: s.queued, running: s.running, failed: s.failed,
  };
}

function bucket(used: number, reserved: number, pending: number, limit: number) {
  return `已用 ${amount(used)} · 预留 ${amount(reserved)} · 上限 ${amount(limit)}` + (pending ? ` · 待核对 ${amount(pending)}` : '');
}

export function dailyBudgetMetric(s: AiSpendSnapshot) {
  return {
    label: '每天自动整理额度',
    value: s.pauseAllPaidAi ? '已全局暂停' : s.backgroundLimit === 0 ? '未开启' : `还剩 ${amount(s.backgroundRemaining)}`,
    sub: (s.paused ? '已暂停 · ' : '') + bucket(s.backgroundUsed, s.backgroundReserved, s.backgroundPending, s.backgroundLimit) +
      (s.backgroundCarried ? ' · 后台共结转 ' + amount(s.backgroundCarried) : ''),
  };
}

const extraScopes = [
  ['整理现有收藏', 'fullScan'], ['单项重做', 'singleRedo'], ['连接测试', 'probe'], ['旧版记录', 'legacy'],
] as const;

export function spendMetrics(s: AiSpendSnapshot) {
  const parts = extraScopes.flatMap(([name, key]) => s[`${key}24h`] ? [`${name} ${amount(s[`${key}24h`])}`] : []);
  return {
    onDemand: {
      label: '按需额度（24 小时）',
      value: s.pauseAllPaidAi ? '已全局暂停' : needsBudgetConfirmation(s.onDemandLimit) ? '状态待确认' :
        s.onDemandLimit === 0 ? '未开启' : `还剩 ${amount(s.onDemandRemaining)}`,
      sub: bucket(s.onDemandUsed, s.onDemandReserved, s.onDemandPending, s.onDemandLimit) +
        (s.onDemandCarried ? ' · 已结转 ' + amount(s.onDemandCarried) : ''),
    },
    background: dailyBudgetMetric(s),
    queue: {
      label: '后台队列与 24 小时总计', value: `排队 ${s.queued} 个`,
      sub: `进行中 ${s.running} · 失败 ${s.failed} · 24 小时全部 AI 已用约 ${amount(s.total24h)}`,
    },
    detail: parts.length ? `含${parts.join(' · ')}` : '',
  };
}

export function spendBreakdown(s: AiSpendSnapshot): string[] {
  const details: string[] = [];
  if (s.rerankLimit || s.rerankUsed || s.rerankReserved || s.rerankPending) {
    details.push(`其中 AI 精选（已计入按需）：已用 ${amount(s.rerankUsed)} · 预留 ${amount(s.rerankReserved)} · 待核对 ${amount(s.rerankPending)} · 上限 ${amount(s.rerankLimit)} · 还剩 ${amount(s.rerankRemaining)}`);
  }
  for (const [name, key] of extraScopes) {
    const reserved = s[`${key}Reserved`], pending = s[`${key}Pending`];
    if (reserved || pending) details.push(`${name}：预留 ${amount(reserved)} · 待核对 ${amount(pending)}`);
  }
  return details;
}
