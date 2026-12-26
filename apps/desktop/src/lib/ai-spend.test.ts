import { afterEach, describe, expect, it, vi } from 'vitest';
import { setInvokeForTests, getAiAutomationForHint, getAiSpendSnapshot, setAiOnDemandBudget, setAllPaidAiPaused } from './api';
import { parseOnDemandBudget, onDemandConfirmation, ON_DEMAND_PRESETS, spendMetrics } from './ai-spend-view';
import { spendSample } from '@/test/spend-snapshot';

afterEach(() => setInvokeForTests(null));

describe('按需额度与全局停付的 IPC', () => {
  it('只读用空对象；写入只带一个获准修改的字段，以回执而非意图为准', async () => {
    const first = spendSample({ paused: true, backgroundUsed: 83, total24h: 83 });
    const next = { ...first, onDemandLimit: 50_000, onDemandRemaining: 50_000, rerankLimit: 25_000, rerankRemaining: 25_000 };
    const stopped = { ...next, pauseAllPaidAi: true };
    const ipc = vi.fn().mockResolvedValueOnce(first).mockResolvedValueOnce(next)
      .mockResolvedValueOnce(stopped).mockResolvedValueOnce(next);
    setInvokeForTests(ipc);
    expect(await getAiSpendSnapshot()).toEqual(first);
    expect(await setAiOnDemandBudget(50_000)).toEqual(next);
    expect(await setAllPaidAiPaused(true)).toEqual(stopped);
    expect(await setAllPaidAiPaused(false)).toEqual(next);
    expect(ipc.mock.calls).toEqual([
      ['get_ai_spend_snapshot', {}], ['set_ai_on_demand_budget', { tokens: 50_000 }],
      ['set_all_paid_ai_paused', { paused: true }], ['set_all_paid_ai_paused', { paused: false }],
    ]);
  });

  it.each([
    null, {}, spendSample({ onDemandReserved: -1 }), spendSample({ total24h: Number.NaN }),
    { ...spendSample(), pauseAllPaidAi: 'false' }, { ...spendSample(), rerankRemaining: undefined },
  ])('缺项或坏快照不回填零、不当作已获授权', async bad => {
    setInvokeForTests(async () => bad);
    await expect(getAiSpendSnapshot()).rejects.toThrow();
  });

  it('错误回显也不能报告保存或恢复成功', async () => {
    setInvokeForTests(async () => spendSample({ pauseAllPaidAi: true }));
    await expect(setAiOnDemandBudget(50_000)).rejects.toThrow();
    await expect(setAllPaidAiPaused(false)).rejects.toThrow();
  });
});

describe('COST-02：按需设置与真实分项', () => {
  it.each([
    ['', '请先填写按需额度'], ['   ', '请先填写按需额度'], ['-1', '按需额度不能小于 0'],
    ['4000.5', '按需额度要填整数'], ['4e3', '按需额度要填整数'], ['四千', '按需额度要填整数'],
    ['1', '按需额度最低为 2 万 token，填 0 可关闭。'],
    ['3999', '按需额度最低为 2 万 token，填 0 可关闭。'],
    ['4000', '按需额度最低为 2 万 token，填 0 可关闭。'],
    ['19999', '按需额度最低为 2 万 token，填 0 可关闭。'],
    ['2000001', '按需额度最高为 200 万 token'], ['999999999999999999', '按需额度最高为 200 万 token'],
  ])('自定义 %s 的逐字校验', (raw, message) => expect(parseOnDemandBudget(raw)).toBe(message));

  it.each([0, 20_000, 20_001, 100_000, 300_000, 1_000_000, 2_000_000])('允许 %i', n => expect(parseOnDemandBudget(String(n))).toBe(n));

  it('四个档位与确认中的半额、向下取整、封顶，均为实际显示的文字', () => {
    expect(ON_DEMAND_PRESETS).toEqual([
      { tokens: 0, title: '关闭', hint: '关闭按需付费 AI，本地查找和已有缓存照常用' },
      { tokens: 100_000, title: '轻量', hint: '每 24 小时 10 万 token' },
      { tokens: 300_000, title: '常用', hint: '每 24 小时 30 万 token' },
      { tokens: 1_000_000, title: '充裕', hint: '每 24 小时 100 万 token' },
    ]);
    expect(onDemandConfirmation(20_001)).toBe('按需额度为每 24 小时 20,001 token，其中「找方案」AI 精选最多可用 1 万 token。发送前会先预留，剩余额度不足就不发送。只开启这里不会启动后台自动整理。具体费用以服务商账单为准。');
    expect(onDemandConfirmation(2_000_000)).toBe('按需额度为每 24 小时 200 万 token，其中「找方案」AI 精选最多可用 30 万 token。发送前会先预留，剩余额度不足就不发送。只开启这里不会启动后台自动整理。具体费用以服务商账单为准。');
  });

  it('混合账逐项对账；两桶剩余照后端读，绝不用实付总额减后台，也不把预留或精选子额再加一次', () => {
    const s = spendSample({
      onDemandLimit: 50_000, onDemandUsed: 701, onDemandReserved: 31, onDemandRemaining: 49_249,
      backgroundLimit: 200_000, backgroundUsed: 307, backgroundReserved: 41, backgroundRemaining: 199_602,
      rerankLimit: 25_000, rerankUsed: 600, rerankRemaining: 24_369,
      fullScan24h: 73, singleRedo24h: 5, probe24h: 2, legacy24h: 51, total24h: 1139,
      queued: 8, running: 4, failed: 3,
    });
    expect(spendMetrics(s)).toEqual({
      onDemand: { label: '按需额度（24 小时）', value: '还剩 49,249 token', sub: '已用 701 token · 预留 31 token · 上限 5 万 token' },
      background: { label: '每天自动整理额度', value: '还剩 199,602 token', sub: '已用 307 token · 预留 41 token · 上限 20 万 token' },
      queue: { label: '后台队列与 24 小时总计', value: '排队 8 个', sub: '进行中 4 · 失败 3 · 24 小时全部 AI 已用约 1,139 token' },
      detail: '含整理现有收藏 73 token · 单项重做 5 token · 连接测试 2 token · 旧版记录 51 token',
    });
    const onlyProbe = spendMetrics(spendSample({ total24h: 20_001, probe24h: 20_001 }));
    expect(onlyProbe.detail).toBe('含连接测试 20,001 token');
    expect(onlyProbe.queue.value).toBe('排队 0 个');
    expect(onlyProbe.queue.sub).toBe('进行中 0 · 失败 0 · 24 小时全部 AI 已用约 20,001 token');
    expect(spendMetrics(spendSample()).detail).toBe('');
  });

  it('全局停付优先于零额，普通后台暂停不禁用按需，零额不抹去滚动历史', () => {
    const s = spendSample({ paused: true, onDemandUsed: 91, onDemandReserved: 4 });
    expect(spendMetrics({ ...s, pauseAllPaidAi: true }).onDemand).toEqual({
      label: '按需额度（24 小时）', value: '已全局暂停', sub: '已用 91 token · 预留 4 token · 上限 0 token',
    });
    expect(spendMetrics(s).onDemand).toEqual({ label: '按需额度（24 小时）', value: '未开启', sub: '已用 91 token · 预留 4 token · 上限 0 token' });
    expect(spendMetrics(spendSample()).onDemand.sub).toBe('已用 0 token · 预留 0 token · 上限 0 token');
    expect(spendMetrics({ ...s, onDemandLimit: 20_000, onDemandRemaining: 19_905 }).onDemand.value).toBe('还剩 19,905 token');
    expect(spendMetrics(spendSample({ onDemandReserved: 10_000 })).onDemand.sub).toBe('已用 0 token · 预留 1 万 token · 上限 0 token');
  });
});

it('今日和资料库横幅也只接账本真实分项；快照读不到不拿总账或刚结束的整理去猜', async () => {
  const old = { tokens24h: 52_000, dailyTokensUsed: 1, dailyBudgetTokens: 0, enabled: false, providerConfigured: true };
  const spend = spendSample({ total24h: 52_083, fullScan24h: 83, probe24h: 52_000, pauseAllPaidAi: true });
  let unavailable = false;
  setInvokeForTests(async command => {
    if (command === 'get_ai_automation') return old;
    if (command === 'get_ai_queue_status') return { succeeded24h: 9 };
    if (command === 'get_ai_spend_snapshot' && !unavailable) return spend;
    throw new Error('读不到');
  });
  expect(await getAiAutomationForHint()).toMatchObject({
    tokens24h: 52_083, fullScan24h: 83, succeeded24h: 9, pauseAllPaidAi: true,
  });
  unavailable = true;
  expect(await getAiAutomationForHint()).toEqual({ ...old, succeeded24h: 9 });
});
