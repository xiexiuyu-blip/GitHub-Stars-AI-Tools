import { afterEach, expect, it, vi } from 'vitest';
import { setInvokeForTests, solveRerankV2, solveV2 } from './api';
import { inspectSolveAi, readSolveAiPreference, saveSolveAiPreference, type SolveAiNotice } from './solve-ai';
import { spendSample } from '@/test/spend-snapshot';

function prefs(initial?: string) {
  const values = new Map<string, string>();
  if (initial !== undefined) values.set('fsl.solve.ai', initial);
  return {
    getItem: vi.fn((k: string) => values.get(k) ?? null),
    setItem: vi.fn((k: string, v: string) => { values.set(k, v); }),
  };
}

afterEach(() => setInvokeForTests(null));

it.each([
  [undefined, false], ['true', true], ['false', false], ['TRUE', false], [' true ', false],
  ['', false], ['off', false], ['null', false], ['2', false], ['任意非空', false],
] as const)('只有规范 true 开启；缺键真的是缺键，其他格式不写盘：%s', (raw, expected) => {
  const storage = prefs(raw);
  expect(readSolveAiPreference(storage)).toBe(expected);
  expect(storage.getItem).toHaveBeenCalledWith('fsl.solve.ai');
  expect(storage.setItem).not.toHaveBeenCalled();
});

it.each([['1', 'true', true], ['0', 'false', false]] as const)('旧 %s 规范化一次，重开保留原选择，迁移不访问任何费用或模型命令', (raw, canonical, enabled) => {
  const ipc = vi.fn();
  setInvokeForTests(ipc);
  const storage = prefs(raw);
  expect(readSolveAiPreference(storage)).toBe(enabled);
  expect(readSolveAiPreference(storage)).toBe(enabled);
  expect(storage.setItem.mock.calls).toEqual([['fsl.solve.ai', canonical]]);
  expect(ipc).not.toHaveBeenCalled();
});

it('只写规范偏好；存取或旧值迁移失败时不授予临时开关', () => {
  const s = prefs();
  expect(saveSolveAiPreference(true, s)).toBe(true);
  expect(readSolveAiPreference(s)).toBe(true);
  expect(saveSolveAiPreference(false, s)).toBe(true);
  expect(readSolveAiPreference(s)).toBe(false);
  expect(s.setItem.mock.calls).toEqual([['fsl.solve.ai','true'], ['fsl.solve.ai','false']]);
  s.getItem.mockImplementation(() => { throw new Error('不可读取'); });
  expect(readSolveAiPreference(s)).toBe(false);
  const bad = prefs('1');
  bad.setItem.mockImplementation(() => { throw new Error('不可写入'); });
  expect(readSolveAiPreference(bad)).toBe(false);
  expect(saveSolveAiPreference(true, bad)).toBe(false);
});

const allowed = spendSample({ paused: true, onDemandLimit: 50_000, onDemandRemaining: 50_000, rerankLimit: 25_000, rerankRemaining: 25_000 });
const paused = { message: '已暂停全部付费 AI，本次按本地排序', action: '去设置查看', tab: 'organize' };
const noBudget = { message: '按需 AI 额度未开启，本次按本地排序', action: '去开启按需额度', tab: 'organize' };
const noProvider = { message: '还未配置 AI 服务，本次按本地排序', action: '去设置 AI', tab: 'ai' };

it.each([
  { enabled: false, s: allowed, configured: true, notice: undefined },
  { enabled: true, s: spendSample({ backgroundLimit: 600_000, backgroundRemaining: 600_000 }), configured: true, notice: noBudget },
  { enabled: true, s: { ...allowed, pauseAllPaidAi: true }, configured: false, notice: paused },
  { enabled: true, s: spendSample({ pauseAllPaidAi: true }), configured: true, notice: paused },
  { enabled: true, s: allowed, configured: false, notice: noProvider },
  { enabled: true, s: { ...allowed, onDemandLimit: 19_999 }, configured: true,
    notice: { message: '原按需额度需要重新确认，本次按本地排序', action: '去设置查看', tab: 'organize' } },
  { enabled: true, s: { ...allowed, onDemandRemaining: 0 }, configured: true, notice: { message: '按需 AI 额度暂时用完，本次按本地排序', action: '去设置查看', tab: 'organize' } },
  { enabled: true, s: { ...allowed, rerankRemaining: 0 }, configured: true, notice: { message: 'AI 精选额度暂时用完，本次按本地排序', action: '去设置查看', tab: 'organize' } },
])('本地结果先返回，开关、授权、服务或余额不允许就没有精选调用 $enabled $configured $notice', async ({ enabled, s, configured, notice }) => {
  const ipc = vi.fn(async (command: string) => command === 'solve_v2' ? { hits: ['本地结果'] } : s);
  setInvokeForTests(ipc);
  expect(await solveV2('封面')).toEqual({ hits: ['本地结果'] });
  const report = vi.fn();
  await inspectSolveAi(configured, () => enabled, report, () => { void solveRerankV2({ query: '封面', candidateIds: ['a','b'] }); });
  expect(ipc.mock.calls.map(c => c[0])).toEqual(enabled ? ['solve_v2','get_ai_spend_snapshot'] : ['solve_v2']);
  if (notice) expect(report.mock.calls).toEqual([[notice]]);
  else expect(report).not.toHaveBeenCalled();
});

it('按需单开不看后台暂停或日额；只读检查不发精选，真实查找只调用一次并保留后端缓存结果', async () => {
  const cached = { status: 'cached', items: [], noneFit: false, tokens: 0, note: null, message: null };
  const ipc = vi.fn(async (command: string) => command === 'get_ai_spend_snapshot' ? allowed : cached);
  setInvokeForTests(ipc);
  const report = vi.fn();
  await inspectSolveAi(true, () => true, report);
  let received: unknown = null;
  await inspectSolveAi(true, () => true, report, async () => {
    received = await solveRerankV2({ query: '封面', candidateIds: ['a', 'b'] });
  });
  expect(received).toBe(cached);
  expect(report.mock.calls).toEqual([[null], [null]]);
  expect(ipc.mock.calls).toEqual([
    ['get_ai_spend_snapshot', {}], ['get_ai_spend_snapshot', {}], ['solve_rerank_v2', { request: { query: '封面', candidateIds: ['a','b'] } }],
  ]);
});

it('关闭、换题或切走使未发的精选失效；读失败不复用上次的授权', async () => {
  let finish!: (s: typeof allowed) => void;
  const wait = new Promise<typeof allowed>(resolve => { finish = resolve; });
  const ipc = vi.fn().mockReturnValueOnce(wait).mockRejectedValueOnce(new Error('读取失败'));
  setInvokeForTests(ipc);
  const run = vi.fn();
  const notices: Array<SolveAiNotice | null> = [];
  let current = true;
  const old = inspectSolveAi(true, () => current, n => notices.push(n), run);
  current = false;
  finish(allowed);
  await old;
  expect(notices).toEqual([]);
  await inspectSolveAi(true, () => true, n => notices.push(n), run);
  expect(notices).toEqual([{ message: '暂时无法确认 AI 额度，本次按本地排序', action: '去设置查看', tab: 'organize' }]);
  expect(run).not.toHaveBeenCalled();
});
