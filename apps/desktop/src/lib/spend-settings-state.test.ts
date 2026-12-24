import { afterEach, expect, it, vi } from 'vitest';
import { setInvokeForTests } from './api';
import { createSpendSettings } from './spend-settings-state';
import { spendSample } from '@/test/spend-snapshot';

function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>(done => { resolve = done; });
  return { promise, resolve };
}
afterEach(() => setInvokeForTests(null));

it('选正额度只预览，取消不写；确认只写一次，成功前选中值不动，降低非零档仍确认，选零直接关闭', async () => {
  const before = spendSample({ paused: true, backgroundLimit: 100_000 });
  const written = { ...before, onDemandLimit: 200_000 };
  const receipt = deferred<typeof written>();
  const ipc = vi.fn().mockResolvedValueOnce(before).mockReturnValueOnce(receipt.promise).mockResolvedValueOnce(before);
  setInvokeForTests(ipc);
  const s = createSpendSettings();
  await s.refresh();
  await s.chooseBudget(50_000);
  expect(s.getSnapshot().pendingBudget).toBe(50_000);
  s.cancelBudget();
  await s.confirmBudget();
  expect(ipc.mock.calls).toEqual([['get_ai_spend_snapshot', {}]]);
  await s.chooseBudget(200_000);
  const saving = s.confirmBudget();
  expect(s.getSnapshot()).toMatchObject({ saving: 'budget', snapshot: before });
  expect(await s.confirmBudget()).toBe(false);
  expect(await s.setPaused(true)).toBe(false);
  receipt.resolve(written);
  expect(await saving).toBe(true);
  expect(s.getSnapshot()).toMatchObject({ saving: null, pendingBudget: null, snapshot: written });
  await s.chooseBudget(50_000);
  expect(s.getSnapshot().pendingBudget).toBe(50_000);
  expect(await s.chooseBudget(0)).toBe(true);
  expect(s.getSnapshot().snapshot).toEqual(before);
  expect(ipc.mock.calls).toEqual([
    ['get_ai_spend_snapshot', {}], ['set_ai_on_demand_budget', { tokens: 200_000 }],
    ['set_ai_on_demand_budget', { tokens: 0 }],
  ]);
});

it('写失败后状态待确认，不扩大授权；重新读取磁盘再重试，重开只认回执', async () => {
  const initial = spendSample({ paused: true });
  const after = { ...initial, onDemandLimit: 20_001 };
  const ipc = vi.fn().mockResolvedValueOnce(initial).mockRejectedValueOnce(new Error('保存失败'))
    .mockResolvedValueOnce(initial).mockResolvedValueOnce(after).mockResolvedValueOnce(after);
  setInvokeForTests(ipc);
  const s = createSpendSettings();
  await s.refresh();
  await s.chooseBudget(20_001);
  expect(await s.confirmBudget()).toBe(false);
  expect(s.getSnapshot()).toMatchObject({ snapshot: null, pendingBudget: 20_001, saving: null });
  expect(await s.confirmBudget()).toBe(false);
  expect(await s.setPaused(false)).toBe(false);
  expect(ipc.mock.calls).toHaveLength(2);
  expect(s.getSnapshot().error).toBeTruthy();
  await s.refresh();
  expect(s.getSnapshot().snapshot).toEqual(initial);
  expect(await s.confirmBudget()).toBe(true);
  expect(s.getSnapshot()).toMatchObject({ snapshot: after, pendingBudget: null, error: null });
  const reopened = createSpendSettings();
  expect(reopened.getSnapshot().snapshot).toBeNull();
  await reopened.refresh();
  expect(reopened.getSnapshot().snapshot).toEqual(after);
});

it('迟到的旧读取不能撤销停付，恢复不改变零额度或后台单独暂停；离开后不发布旧结果', async () => {
  const initial = spendSample({ paused: true });
  const stopped = { ...initial, pauseAllPaidAi: true };
  const stale = deferred<typeof initial>();
  const restore = deferred<typeof initial>();
  const ipc = vi.fn().mockResolvedValueOnce(initial).mockReturnValueOnce(stale.promise)
    .mockResolvedValueOnce(stopped).mockReturnValueOnce(restore.promise).mockResolvedValueOnce(initial);
  setInvokeForTests(ipc);
  const s = createSpendSettings();
  await s.refresh();
  const poll = s.refresh();
  expect(await s.setPaused(true)).toBe(true);
  stale.resolve(initial);
  await poll;
  expect(s.getSnapshot().snapshot).toEqual(stopped);
  const saving = s.setPaused(false);
  s.detach();
  const reopened = createSpendSettings();
  const reading = reopened.refresh();
  expect(ipc.mock.calls).toHaveLength(4); // 等待正在持久化的恢复回执
  restore.resolve(initial);
  expect(await saving).toBe(false);
  await reading;
  expect(s.getSnapshot().snapshot).toBeNull();
  expect(reopened.getSnapshot().snapshot).toEqual(initial);
  expect(ipc.mock.calls).toEqual([
    ['get_ai_spend_snapshot', {}], ['get_ai_spend_snapshot', {}], ['set_all_paid_ai_paused', { paused: true }],
    ['set_all_paid_ai_paused', { paused: false }], ['get_ai_spend_snapshot', {}],
  ]);
});

it('读取失败不是零额度也不是可写；显式重读后恢复', async () => {
  const ipc = vi.fn().mockRejectedValueOnce(new Error('读取失败')).mockResolvedValueOnce(spendSample());
  setInvokeForTests(ipc);
  const s = createSpendSettings();
  await s.refresh();
  expect(s.getSnapshot().snapshot).toBeNull();
  expect(s.getSnapshot().error).toBeTruthy();
  expect(await s.setPaused(false)).toBe(false);
  expect(await s.chooseBudget(50_000)).toBe(false);
  expect(s.getSnapshot().pendingBudget).toBeNull();
  await s.refresh();
  expect(s.getSnapshot()).toMatchObject({ snapshot: spendSample(), error: null });
  expect(ipc.mock.calls).toHaveLength(2);
});
