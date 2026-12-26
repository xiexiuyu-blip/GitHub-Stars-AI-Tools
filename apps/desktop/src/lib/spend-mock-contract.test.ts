import { runInNewContext } from 'node:vm';
import { describe, expect, it, vi } from 'vitest';
import acceptance from '../../../../tools/dev-ui/acceptance-fixture.js?raw';
import shim from '../../../../tools/dev-ui/mock-host/shim.js?raw';

// 不连浏览器、磁盘或网络。执行两套独立宿主的 IPC 入口；重新装入用同一份合成存储。
function host(kind: 'acceptance' | 'shim', seed: Record<string, unknown>) {
  const key = kind === 'shim' ? 'fsl.mock-host.spend' : 'fsl.fixture.spend';
  const saved = new Map([[key, JSON.stringify(seed)]]);
  const storage = { getItem: (k: string) => saved.get(k) ?? null,
    setItem: vi.fn((k: string, s: string) => { saved.set(k, s); }) };
  function open() {
    type Invoke = (command: string, args?: Record<string, unknown>) => Promise<Record<string, unknown>>;
    const win = { addEventListener() {} } as { __TAURI_INTERNALS__?: { invoke: Invoke }; addEventListener(): void };
    runInNewContext(kind === 'shim' ? shim : acceptance.replace('export function installFixture', 'function installFixture') +
      '\ninstallFixture("spend-contract"); window.__FSL_ACCEPTANCE__.rerankOutput={status:"ok",items:[],tokens:7};', { window: win, navigator: {}, sessionStorage: storage, structuredClone });
    const invoke = win.__TAURI_INTERNALS__?.invoke;
    if (!invoke) throw new Error('费用替身未安装');
    return invoke;
  }
  return { open, storage, persisted: () => JSON.parse(saved.get(key)!) };
}

describe.each(['acceptance', 'shim'] as const)('%s 费用命令与合成存储', kind => {
  it('拒绝无效输入，保存、取消与重开不改变其他授权，写失败不改旧值', async () => {
    const h = host(kind, { onDemandLimit: 300_000, backgroundLimit: 100_000, paused: true });
    const invoke = h.open();
    for (const tokens of ['', -1, 1.5, 1, 3999, 4000, 19_999, 2_000_001]) {
      await expect(invoke('set_ai_on_demand_budget', { tokens })).rejects.toThrow();
      expect(h.persisted()).toEqual({ onDemandLimit: 300_000, backgroundLimit: 100_000, paused: true });
    }
    for (const tokens of [20_000, 20_001, 100_000, 300_000, 1_000_000, 2_000_000, 0]) {
      await expect(invoke('set_ai_on_demand_budget', { tokens })).resolves.toMatchObject({ onDemandLimit: tokens });
      expect(await h.open()('get_ai_spend_snapshot')).toMatchObject({ onDemandLimit: tokens, backgroundLimit: 100_000, paused: true });
    }
    h.storage.setItem.mockImplementationOnce(() => { throw new Error('合成存储不可写'); });
    await expect(invoke('set_ai_on_demand_budget', { tokens: 20_000 })).rejects.toThrow('合成存储不可写');
    expect(h.persisted().onDemandLimit).toBe(0);
    expect((await invoke('get_ai_spend_snapshot')).onDemandLimit).toBe(0);
  });

  it.each([
    [5904, 0, 0, 0, ''],
    [5905, 0, 0, 0, 'AI 额度：本次需预留约 10001 token，超过精选剩余额度 10000 token，按本地排序展示。'],
    [6000, 0, 0, 0, 'AI 额度：本次需预留约 10096 token，超过精选剩余额度 10000 token，按本地排序展示。'],
    [5904, 1000, 7000, 2001, 'AI 额度：最近 24 小时按需已用 1000，已预留 9001。本次需预留约 10000，会超过 20000 token 的上限，暂未发送。请稍后再试，或到「设置 → 额度与自动整理」调整按需额度。'],
  ] as const)('真实预留边界不与实付混算，预计输入 %i（已结 %i、在途 %i、待核对 %i）', async (estimatedInput, onDemandUsed, onDemandReserved, onDemandPending, reason) => {
    const h = host(kind, { providerConfigured: true, onDemandLimit: 20000, estimatedInput, onDemandUsed, onDemandReserved, onDemandPending });
    const result = await h.open()('solve_rerank_v2', { request: { query: '合成查询', candidateIds: ['a', 'b'] } });
    if (reason) {
      expect(result).toMatchObject({ status: 'refused', message: reason });
      expect(h.persisted().sentReranks ?? 0).toBe(0);
    } else {
      expect(result.status).toBe('ok');
      expect(h.persisted()).toMatchObject({ sentReranks: 1, onDemandUsed: 7, rerankUsed: 7 });
    }
  });

  it('旧低值原样保留，两项可用余额为零；即使后台打开也不能发送，可显式关闭', async () => {
    const h = host(kind, { providerConfigured: true, onDemandLimit: 19999, backgroundLimit: 100000 });
    const invoke = h.open();
    expect(await invoke('get_ai_spend_snapshot')).toMatchObject({ onDemandLimit: 19999, onDemandRemaining: 0, rerankRemaining: 0 });
    expect(await invoke('solve_rerank_v2')).toMatchObject({ status: 'refused', message: 'AI 额度：旧按需额度不足 2 万 token，请到「设置 → 额度与自动整理」重新确认按需额度。' });
    expect(await invoke('set_ai_on_demand_budget', { tokens: 0 })).toMatchObject({ onDemandLimit: 0, backgroundLimit: 100000 });
    expect(h.persisted().sentReranks).toBe(0);
  });

  it('损坏回执拒绝付费和覆盖写入；重新读到完好的原设置才恢复', async () => {
    const key = kind === 'shim' ? 'fsl.mock-host.spend' : 'fsl.fixture.spend';
    const h = host(kind, { providerConfigured: true, onDemandLimit: 100000, paused: true });
    const invoke = h.open(), before = h.storage.getItem(key)!;
    for (const bad of ['{', 'null', '{"pauseAllPaidAi":0}', '{"onDemandLimit":2000001}']) {
      h.storage.setItem(key, bad);
      for (const [cmd, args] of [
        ['get_ai_spend_snapshot', {}], ['solve_rerank_v2', {}], ['test_ai_connection', {}],
        ['set_ai_on_demand_budget', { tokens: 0 }], ['set_all_paid_ai_paused', { paused: false }],
      ] as const) {
        await expect(invoke(cmd, args)).rejects.toThrow('AI 额度：当前无法确认额度与授权状态，为安全起见没有发出付费请求。请重新打开应用，或到「设置 → 额度与自动整理」检查设置。');
      }
      expect(h.storage.getItem(key)).toBe(bad);
    }
    h.storage.setItem(key, before);
    expect(await invoke('get_ai_spend_snapshot')).toMatchObject({ onDemandLimit: 100000, paused: true, total24h: 0 });
  });

  it.each([false,true])('停付和恢复的 enabled 与 Rust 一致，保留普通暂停=%s 和旧低值', async paused => {
    const h = host(kind, { onDemandLimit: 4000, backgroundLimit: 100_000, paused, pauseAllPaidAi: true });
    const invoke = h.open();
    expect(await invoke('get_ai_automation')).toMatchObject({ enabled: false, dailyBudgetTokens: 100_000, paused });
    await invoke('set_all_paid_ai_paused', { paused: false });
    expect(await h.open()('get_ai_automation')).toMatchObject({ enabled: !paused, dailyBudgetTokens: 100_000, paused });
    expect(h.persisted()).toMatchObject({ onDemandLimit: 4000, sentProbes: 0, sentReranks: 0 });
  });
});
