import { describe, expect, it, vi } from 'vitest';
import type { ToastInput } from '@/components/kit/toast-state';
import type { InboxItem } from './contracts';
import { createInboxStatusSession } from './inbox-status-session';

function item(status: InboxItem['status'], id = '214') {
  return { id, status, title: '验收链接', normalizedUrl: 'https://example.invalid/' + id };
}

function fixture() {
  const save = vi.fn(async (_id: string, _target: string) => null);
  const show = vi.fn<(input: ToastInput) => void>();
  const session = createInboxStatusSession(save, show);
  const disconnect = session.connect();
  const lastAction = () => {
    const action = show.mock.lastCall?.[0].actions?.[0];
    expect(action).toBeDefined();
    return action!.onClick;
  };
  return { save, show, session, disconnect, lastAction };
}

function delay() {
  let resolve!: (value: null) => void;
  let reject!: (reason: Error) => void;
  const promise = new Promise<null>((ok, fail) => { resolve = ok; reject = fail; });
  return { promise, resolve, reject };
}

describe('INBOX-01 本次连接的状态写入', () => {
  it.each([
    ['pending', 'archived'], ['ready', 'archived'], ['archived', 'pending'],
  ] as const)('INBOX-01.1a 撤销回到原始 %s，而非总写 pending', async (from, to) => {
    const f = fixture();
    await f.session.change(item(from));
    f.lastAction()();
    await f.session.writes.settled();
    expect(f.save.mock.calls).toEqual([['214', to], ['214', from]]);
  });

  it('INBOX-01.1b 撤销提交后换页，只通知回执时挂载的列表；双击和同条恢复不能插队', async () => {
    const f = fixture();
    const original = vi.fn(), current = vi.fn();
    const leave = f.session.subscribe(original);
    await f.session.change(item('ready'));
    const undo = f.lastAction();
    const ack = delay();
    f.save.mockImplementationOnce(() => ack.promise);
    undo();
    undo();
    f.session.subscribe(current);
    leave(); // 旧页迟到的清理不能解绑新页。
    await f.session.change(item('archived'));
    expect(f.save.mock.calls).toEqual([['214','archived'], ['214','ready']]);
    ack.resolve(null);
    await f.session.writes.settled();
    undo();
    expect(f.save).toHaveBeenCalledTimes(2);
    expect(original).toHaveBeenCalledTimes(1);
    expect(current).toHaveBeenCalledExactlyOnceWith({id:'214', status:'ready', undo:true});
  });

  it('INBOX-01.1c 同一 ID 再次回到 archived，只有最新操作能撤销；其他 ID 不互相失效', async () => {
    const f = fixture();
    await f.session.change(item('ready'));
    const first = f.lastAction();
    await f.session.change(item('archived'));
    const middle = f.lastAction();
    await f.session.change(item('pending'));
    const last = f.lastAction();
    await f.session.change(item('ready','315'));
    const other = f.lastAction();
    first(); middle(); other(); last();
    await f.session.writes.settled();
    expect(f.save.mock.calls).toEqual([
      ['214','archived'], ['214','pending'], ['214','archived'], ['315','archived'],
      ['315','ready'], ['214','pending'],
    ]);
  });

  it('INBOX-01.2b 写失败可重试同一个撤销，成功后再点旧回调零写入', async () => {
    const f = fixture();
    const notify = vi.fn();
    f.session.subscribe(notify);
    await f.session.change(item('ready'));
    const undo = f.lastAction();
    f.save.mockRejectedValueOnce(new Error('本地写入失败'));
    undo();
    await f.session.writes.settled();
    expect(notify).toHaveBeenCalledTimes(1);
    expect(f.show.mock.lastCall?.[0].title).toContain('本地写入失败');
    const retry = f.lastAction();
    retry();
    await f.session.writes.settled();
    retry(); undo();
    expect(f.save.mock.calls).toEqual([['214','archived'], ['214','ready'], ['214','ready']]);
    expect(notify).toHaveBeenCalledTimes(2);
  });

  it.each(['success','error'])('INBOX-01.2c 断开和同 ID 重连后，旧提示和迟到的 %s 回执无效', async outcome => {
    const f = fixture();
    const notify = vi.fn();
    f.session.subscribe(notify);
    await f.session.change(item('ready'));
    const oldUndo = f.lastAction();
    const ack = delay();
    f.save.mockImplementationOnce(() => ack.promise);
    const oldWrite = f.session.change(item('pending','315'));
    f.disconnect();
    oldUndo();
    f.session.connect();
    const current = vi.fn();
    f.session.subscribe(current);
    oldUndo();
    if (outcome === 'success') ack.resolve(null);
    else ack.reject(new Error('旧连接写入失败'));
    await oldWrite;
    expect(f.save.mock.calls).toEqual([['214','archived'], ['315','archived']]);
    expect(current).not.toHaveBeenCalled();
    expect(notify).toHaveBeenCalledTimes(1);
    expect(f.show).toHaveBeenCalledTimes(1);
  });
});
