import { expect, it } from 'vitest';
import { fullScanSpendIn24h, recentUsageLine } from './automation-view';

// 可独立在旧实现上跑红：这些用例不导入本批的新模块或测试夹具。
it.each([
  [undefined, 0], [0, 0], [3, 3], [9_999, 9_999], [20_000, 20_000],
] as const)('同期总额和日常已用完全相同；整理分项 %s 只报告 %i', (fullScan24h, expected) => {
  const input = { tokens24h: 85_000, dailyTokensUsed: 5_000, fullScan24h };
  expect(fullScanSpendIn24h(input)).toBe(expected);
});

it('刚结束的批次和一大笔其他费用同时存在，也不能给整笔归因为整理', () => {
  const now = new Date('2026-12-24T12:00:00Z');
  const input = {
    tokens24h: 85_000, dailyTokensUsed: 0, fullScan24h: 16, dailyBudgetTokens: 0, unlimited: false,
    lastFullScan: { startedAt: '2026-12-24T09:00:00Z', finishedAt: '2026-12-24T10:00:00Z',
      reason: 'completed' as const, tokensUsed: 16, total: 1, remaining: 0 },
  };
  expect(recentUsageLine(input, now)).toBe('最近 24 小时已用约 8.5 万 token（其中约 16 token 是整理现有收藏用的，不占每天额度）。');
});
