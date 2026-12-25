import { renderToStaticMarkup } from 'react-dom/server';
import { expect, it } from 'vitest';
import { spendSample } from '@/test/spend-snapshot';
import { SpendingStatus, SpendMetrics } from '@/pages/settings/spend-controls';
import { mergeSpendStatus } from './ai-spend-view';
import { readAiSpendSnapshot } from './ai-spend';
import { MAC_WINDOW_NOTE } from './desktop-platform';
import type { AutomationStatus } from './automation-view';

const stopped: AutomationStatus = {
  enabled: false, paused: false, dailyBudgetTokens: 100_000, pauseReason: null,
  tokens24h: 0, budgetRemaining: 100_000, queued: 0, running: 0, failed: 0,
  providerConfigured: true, model: 'fixture',
};

it('页首授权与操作来自同一份回执：首次进页处于总停，解除不会覆盖普通暂停，也不需要重新进页', () => {
  for (const paused of [true, false]) for (const limit of [0, 100_000]) {
    const s = spendSample({ paused, backgroundLimit: limit, backgroundRemaining: limit });
    expect(mergeSpendStatus(stopped, s)).toMatchObject({ enabled: !paused && limit > 0, paused, dailyBudgetTokens: limit });
    const global = { ...s, pauseAllPaidAi: true };
    expect(mergeSpendStatus(stopped, global)?.enabled).toBe(false);
    const group = renderToStaticMarkup(<SpendingStatus snapshot={global} />);
    expect(group).toContain('付费 AI：已暂停');
    expect(group).toContain('后台自动整理：' + (paused ? '已暂停' : limit ? '已开启' : '未开启'));
    expect(group).toContain('按需额度：未开启');
  }
  expect(mergeSpendStatus(stopped, spendSample({ fullScanActive: true }))?.enabled).toBe(true);
  expect(mergeSpendStatus(stopped, null)).toBeNull();
});

it('快照读不到，页首和分项都不猜零；坏字段不产生授权', () => {
  const summary = renderToStaticMarkup(<SpendingStatus snapshot={null} />);
  for (const label of ['付费 AI', '后台自动整理', '按需额度']) expect(summary).toContain(label + '：状态待确认');
  const metrics = renderToStaticMarkup(<SpendMetrics snapshot={null} />);
  expect(metrics.match(/状态待确认/g)).toHaveLength(3);
  expect(metrics).not.toMatch(/未开启|已用 0|排队 0/);
  for (const scope of ['onDemand', 'background', 'rerank', 'fullScan', 'singleRedo', 'probe', 'legacy']) {
    for (const key of [scope+'Reserved', scope+'Pending']) {
      for (const bad of [undefined, -1, 0.5]) expect(() => readAiSpendSnapshot({ ...spendSample(), [key]: bad })).toThrow();
    }
  }
  expect(() => readAiSpendSnapshot({ ...spendSample(), fullScanActive: undefined })).toThrow();
});

it('停付、零额仍逐用途展示实付、在途与待核对；精选属于按需，不重复扣费', () => {
  const data = spendSample({
    pauseAllPaidAi: true, onDemandUsed: 1000, onDemandReserved: 10000, onDemandPending: 12000,
    rerankUsed: 1000, rerankReserved: 10000, rerankPending: 12000,
    backgroundUsed: 7, backgroundReserved: 11, backgroundPending: 13,
    fullScanReserved: 17, fullScanPending: 19, singleRedoReserved: 23, singleRedoPending: 29,
    probeReserved: 37, probePending: 41, legacyReserved: 43, legacyPending: 47, total24h: 1007,
  });
  const view = renderToStaticMarkup(<SpendMetrics snapshot={data} />);
  for (const text of [
    '已用 1000 · 预留 10000 · 上限 0 token · 待核对 12000 token',
    '已用 7 · 预留 11 · 上限 0 token · 待核对 13 token',
    '其中 AI 精选（已计入按需）：已用 1000 · 预留 10000 · 待核对 12000',
    '整理现有收藏：预留 17 · 待核对 19 token', '单项重做：预留 23 · 待核对 29 token',
    '连接测试：预留 37 · 待核对 41 token', '旧版记录：预留 43 · 待核对 47 token',
    '24 小时全部 AI 已用约 1007 token',
  ]) expect(view).toContain(text);
});

it('仅 Mac 提示用完整句号区分关窗与完全退出', () => {
  expect(MAC_WINDOW_NOTE).toBe('在 Mac 上关闭窗口（⌘W）会退回程序坞，已确认开始的任务会在后台继续。要完全退出应用请按 ⌘Q。');
});
