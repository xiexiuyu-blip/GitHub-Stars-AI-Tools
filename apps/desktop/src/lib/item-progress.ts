export const steps = ['readme', 'classify', 'queue', 'card'] as const;
export type ItemStep = typeof steps[number];
export const labels = { readme: '项目说明', classify: '场景归类', queue: '整理队列', card: '中文说明' };
const states = {
  none: '没有待办', pending: '待处理', waiting: '等项目说明', failed: '未完成', skipped: '无需处理',
  done: '已完成', cached: '已保存，待核对', missing: '找不到排队记录', confirmed: '已确认',
  paused: '已暂停', budget: '等待可用额度', unsettled: '等待核对用量', cancelled: '已取消',
  running: '正在生成', delayed: '稍后自动再试', queued: '排队中',
};
type Stage = { state: keyof typeof states; reason?: string | null; retryable: boolean };
export type ItemProgress = Record<ItemStep, Stage> & {
  repoId: string; accountId: string; version: string; hasCard: boolean;
  readmeHash: string | null; cardStamp: string | null;
};

export function stageText(p: ItemProgress, key: ItemStep) {
  const state = p[key].state;
  if (key === 'readme' && state === 'skipped') return '项目没有 README';
  if (key === 'queue' && state === 'done') return '已入队';
  if (key === 'card' && state === 'done') return '已生成';
  if (key === 'card' && state === 'none' && p.queue.retryable) return '尚未排队';
  return states[state];
}

export function summary(p: ItemProgress) {
  const failed = steps.find(key => p[key].state === 'failed');
  if (failed) return labels[failed] + '未完成';
  const pending = steps.find(key => p[key].retryable);
  if (pending) return labels[pending] + '待处理';
  if (p.queue.state === 'missing') return states.missing;
  if (p.card.state === 'none') return '没有待办';
  if (p.card.state === 'budget') return '已排队，等待额度';
  return '中文说明' + stageText(p, 'card');
}

export function needsAttention(p: ItemProgress) {
  return steps.some(key => ['failed', 'missing'].includes(p[key].state));
}

export function active(p: ItemProgress) {
  return steps.some(key => ['pending', 'running', 'queued', 'delayed'].includes(p[key].state));
}

// 仅显示约定内的错误。数据库或外部返回值不直接进入详情。
export function progressError(error: unknown) {
  const text = error instanceof Error ? error.message : String(error);
  if (text.includes('账号已')) return '账号已切换或未连接，请重新选择项目';
  if (text.includes('已取消收藏')) return '已取消收藏或项目已移除';
  if (text.includes('进度已变化')) return '进度已变化，请按最新状态操作';
  if (text.includes('正在处理收藏')) return '正在处理收藏，请稍后再试';
  return '暂时无法完成，请稍后刷新进度';
}
