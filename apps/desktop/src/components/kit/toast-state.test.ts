import { describe, expect, it } from 'vitest';
import {
  DEFAULT_TOAST_DURATION_MS,
  dedupeToast,
  pushToast,
  removeToast,
  ACTION_TOAST_DURATION_MS,
  toastDuration,
  type ToastRecord,
} from './toast-state';

function toast(id: string): ToastRecord {
  return { id, title: id };
}

describe('toast-state', () => {
  it('不到 4 条时按加入顺序保留', () => {
    const next = pushToast([toast('a')], toast('b'));
    expect(next.map((item) => item.id)).toEqual(['a', 'b']);
  });

  it('第 5 条挤掉最旧的一条', () => {
    let items: ToastRecord[] = [];
    for (const id of ['a', 'b', 'c', 'd', 'e']) {
      items = pushToast(items, toast(id));
    }
    expect(items.map((item) => item.id)).toEqual(['b', 'c', 'd', 'e']);
  });

  it('按 id 移除，没有这条时原样返回', () => {
    const items = [toast('a'), toast('b')];
    expect(removeToast(items, 'a').map((item) => item.id)).toEqual(['b']);
    expect(removeToast(items, 'missing')).toEqual(items);
  });

  it('普通结果不挤掉仍可撤销的操作', () => {
    const undo = { ...toast('undo'), undo: true };
    const filled = [undo, ...['a', 'b', 'c'].map(toast)];
    expect(pushToast(filled, toast('d')).map(item => item.id)).toEqual(['undo', 'b', 'c', 'd']);
    const pending = ['a', 'b', 'c', 'd'].map(id => ({ ...toast(id), undo: true }));
    expect(pushToast(pending, toast('result'))).toEqual(pending);
  });

  it('默认 4.6 秒，0 和负数不自动关闭', () => {
    expect(toastDuration({})).toBe(DEFAULT_TOAST_DURATION_MS);
    expect(DEFAULT_TOAST_DURATION_MS).toBe(4600);
    expect(toastDuration({ durationMs: 0 })).toBe(0);
    expect(toastDuration({ durationMs: -5 })).toBe(0);
    expect(toastDuration({ durationMs: Number.NaN })).toBe(0);
    expect(toastDuration({ durationMs: 1200 })).toBe(1200);
  });
});

describe('带按钮的提示留得更久', () => {
  it('没写时长：有按钮 9 秒，没按钮 4.6 秒；写了就按写的', () => {
    expect(toastDuration({ actions: [{ label: '撤销', onClick: () => {} }] })).toBe(ACTION_TOAST_DURATION_MS);
    expect(toastDuration({ actions: [] })).toBe(DEFAULT_TOAST_DURATION_MS);
    expect(toastDuration({ durationMs: 2000, actions: [{ label: 'x', onClick: () => {} }] })).toBe(2000);
  });
});

describe('重复提示合并去重', () => {
  it('A、B、A 合并后将 A 排在最后，保留原 ID、计数和独立的撤销操作', () => {
    const undo = { ...toast('undo'), title: 'a', undo: true };
    const result = dedupeToast([toast('a'), undo, toast('b')], { ...toast('a'), id: 'new' });
    expect(result.matchedId).toBe('a');
    expect(result.next).toEqual([undo, toast('b'), { ...toast('a'), count: 2 }]);
    expect(result.next[0]).toBe(undo);
    const filled = pushToast(result.next, toast('c'));
    expect(pushToast(filled, toast('d')).map(item => item.id)).toEqual(['undo', 'a', 'c', 'd']);
  });

  it('相同 title + sub + tone 原地累加计数且不重复叠加', () => {
    const first = dedupeToast([], { id: '1', title: '已保存到本机', tone: 'success' });
    expect(first.matchedId).toBeNull();
    const second = dedupeToast(first.next, { id: '2', title: '已保存到本机', tone: 'success' });
    expect(second.matchedId).toBe('1');
    expect(second.next).toHaveLength(1);
    expect(second.next[0].count).toBe(2);
    const other = dedupeToast(second.next, { id: '3', title: '保存失败', tone: 'error' });
    expect(other.next).toHaveLength(2);
    const undoA = dedupeToast([], { id: 'u1', title: '已标记', undo: true, actions: [{ label: '撤销', onClick: () => {} }] });
    const undoB = dedupeToast(undoA.next, { id: 'u2', title: '已标记', undo: true, actions: [{ label: '撤销', onClick: () => {} }] });
    expect(undoB.matchedId).toBeNull();
    expect(undoB.next).toHaveLength(2);
  });
});

it('动作与撤销已经占满四条时，错误和警告仍然显示，并保留每个已有动作', () => {
  const actions = ['a','b','c','d'].map((id,i) => ({
    ...toast(id), undo: i % 2 === 0, actions:[{label:'重试', onClick:() => {}}],
  }));
  const error = {...toast('error'), tone:'error' as const};
  const warning = {...toast('warning'), tone:'warning' as const};
  expect(pushToast(actions, error)).toEqual([...actions, error]);
  const after = pushToast([...actions, error], warning);
  expect(after).toEqual([...actions, warning]);
  expect(pushToast(after, toast('普通提醒'))).toEqual(after);
});
