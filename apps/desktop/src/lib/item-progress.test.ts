import { afterEach, expect, it } from 'vitest';
import { getItemProgress, retryItemStep, setInvokeForTests } from './api';
import { active, needsAttention, progressError, stageText, summary, type ItemProgress } from './item-progress';

const none = { state: 'none', retryable: false } as const;
const empty: ItemProgress = {
  accountId: '1', repoId: '1:8', version: 'old', hasCard: false,
  readmeHash: null, cardStamp: null, readme: none, classify: none, queue: none, card: none,
};
afterEach(() => setInvokeForTests(null));

it('没有待办不假定已排队或失败', () => {
  expect(summary(empty)).toBe('没有待办');
  expect(active(empty)).toBe(false);
  expect(needsAttention(empty)).toBe(false);
  expect(stageText({ ...empty, readme: { ...none, state: 'skipped' } }, 'readme')).toBe('项目没有 README');
});

it('已排队与生成结果分开显示', () => {
  const queued: ItemProgress = { ...empty, queue: { ...none, state: 'done' }, card: { ...none, state: 'budget' } };
  expect(summary(queued)).toBe('已排队，等待额度');
  expect(stageText(queued, 'queue')).toBe('已入队');
  expect(summary({ ...queued, card: { ...none, state: 'done' } })).toBe('中文说明已生成');
  expect(summary({ ...queued, card: { ...none, state: 'cancelled' } })).toBe('中文说明已取消');
  expect(active({ ...queued, card: { ...none, state: 'running' } })).toBe(true);
});

it('错误不展示外部响应', () => {
  expect(progressError('SQL private')).not.toContain('private');
  expect(progressError(new Error('账号已切换'))).toContain('重新选择');
});

it('重试限定账号、项目、步骤和快照，不发送费用授权', async () => {
  const seen: unknown[] = [];
  setInvokeForTests(async (name, args) => { seen.push([name, args]); return empty; });
  const p = await getItemProgress('1', '1:8');
  await retryItemStep(p.accountId, p.repoId, 'card', p.version);
  expect(seen).toEqual([
    ['get_item_progress', { accountId: '1', repoId: '1:8' }],
    ['retry_item_step', { accountId: '1', repoId: '1:8', step: 'card', version: 'old' }],
  ]);
});
