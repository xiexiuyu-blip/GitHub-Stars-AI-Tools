import { describe, expect, it, vi } from 'vitest';
import { createReadingQueue, type ReadingChange } from './library-reading-queue';

const first: ReadingChange = { id: 'a', label: '项目', previous: 'unseen', group: 'want', page: 1 };
const next: ReadingChange = { ...first, group: 'in_use', previous: 'want', page: 2 };

function fixture() {
  const waiting: Array<(n: number) => void> = [];
  const save = vi.fn(() => new Promise<number>((done) => waiting.push(done)));
  const failed = vi.fn();
  const refresh = vi.fn();
  const offerUndo = vi.fn();
  const queue = createReadingQueue({ save, failed, refresh, offerUndo });
  return { ...queue, waiting, save, failed, refresh, offerUndo };
}

describe('同一连接的状态写入', () => {
  it('仅换页不足以放行另一笔，须确认已读到前写的值', async () => {
    const q = fixture();
    const a = q.submit(first);
    await Promise.resolve();
    const b = q.submit({ ...next, previous: 'unseen' });
    await Promise.resolve();
    expect(q.save).toHaveBeenCalledTimes(1);
    q.waiting[0](1);
    await a;
    expect(q.save).toHaveBeenCalledTimes(2);
    expect(q.offerUndo).not.toHaveBeenCalled();
    q.waiting[1](1);
    await b;
    expect(q.offerUndo.mock.calls[0][0]).toEqual(next);
    expect(q.refresh).toHaveBeenCalledExactlyOnceWith('a', 'in_use');
  });

  it.each([0, 1])('另一页已写入新状态，旧回执 %i 不得刷新或生成提示', async (count) => {
    const q = fixture();
    const a = q.submit(first);
    await Promise.resolve();
    const b = q.submit(next);
    await Promise.resolve();
    expect(q.save).toHaveBeenCalledTimes(2);
    q.waiting[1](1);
    await b;
    q.waiting[0](count);
    await a;
    expect(q.refresh).toHaveBeenCalledExactlyOnceWith('a', 'in_use');
    expect(q.failed).not.toHaveBeenCalled();
    expect(q.offerUndo).toHaveBeenCalledOnce();
    const [offered, current] = q.offerUndo.mock.calls[0];
    expect(offered).toEqual(next);
    expect(current()).toBe(true);
  });

  it('队尾失败只展示前一次未发出的成功，后续成功后旧撤销失效', async () => {
    const q = fixture();
    const a = q.submit(first);
    const b = q.submit({ ...next, page: 1 });
    await Promise.resolve();
    q.waiting[0](1);
    await a;
    q.waiting[1](0);
    await b;
    expect(q.failed).toHaveBeenCalledOnce();
    expect(q.offerUndo).toHaveBeenCalledOnce();
    const [offered, current] = q.offerUndo.mock.calls[0];
    expect(offered).toEqual(first);
    expect(current()).toBe(true);
    const c = q.submit(next);
    await Promise.resolve();
    q.waiting[2](1);
    await c;
    expect(current()).toBe(false);
  });

  it('断开后不再写队尾，不显示旧回执', async () => {
    const q = fixture();
    const disconnect = q.connect();
    const a = q.submit(first);
    const b = q.submit({ ...next, page: 1 });
    await Promise.resolve();
    disconnect();
    q.waiting[0](1);
    await Promise.all([a, b]);
    expect(q.save).toHaveBeenCalledOnce();
    expect(q.refresh).not.toHaveBeenCalled();
    expect(q.offerUndo).not.toHaveBeenCalled();
  });
});
