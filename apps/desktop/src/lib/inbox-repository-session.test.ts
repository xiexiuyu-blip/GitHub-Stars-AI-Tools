import { expect, it, vi } from 'vitest';
import { createInboxStatusSession } from './inbox-status-session';
import type { InboxItem, InboxStarRequest, InboxStarResult } from './contracts';

const url = 'https://github.com/demo/lamp';
const row: InboxItem = { id: 'in-a', title: '原帖', normalizedUrl: url, originalUrl: url, itemType: 'github_repository',
  platform: 'github', sourceContext: '群聊', userNote: '甲的备注', status: 'pending', repositoryId: null, createdAt: '' };
const result: InboxStarResult = { status: 'imported', repositoryId: 'stable-local', githubRepositoryId: '123', fullName: 'demo/lamp',
  githubStarred: true, retainedLocally: true, error: null };
function gate() {
  let resolve!: (v: InboxStarResult) => void, reject!: (e: Error) => void;
  const promise = new Promise<InboxStarResult>((ok, fail) => { resolve = ok; reject = fail; });
  return { resolve, reject, promise };
}
function fixture(accountId = '15001') {
  const ack = gate(), save = vi.fn(async () => null), show = vi.fn();
  const star = vi.fn((_request: InboxStarRequest) => ack.promise), reconcile = vi.fn(async (_request: InboxStarRequest) => result);
  const session = createInboxStatusSession(save, show, { accountId, star, reconcile });
  const disconnect = session.connect();
  return { session, ack, save, show, star, reconcile, disconnect };
}

it('CAP-01.5 先锁行再发 IPC；双击和同项归档不能插队，离页只通知回执时的窗口', async () => {
  const f = fixture(), oldWindow = vi.fn(), current = vi.fn();
  const leave = f.session.subscribe(oldWindow);
  const first = f.session.repository(row, 'star', 'pending');
  expect(f.session.writes.isWriting(row.id)).toBe(true);
  await f.session.repository(row, 'star', 'pending');
  await f.session.change(row);
  expect(f.save).not.toHaveBeenCalled();
  expect(f.star.mock.calls).toEqual([[{ accountId: '15001', itemId: 'in-a' }]]);
  expect(f.reconcile).not.toHaveBeenCalled();
  f.session.subscribe(current);
  leave();
  f.ack.resolve(result);
  await first;
  expect(current).toHaveBeenCalledTimes(1);
  expect(oldWindow).not.toHaveBeenCalled();
  expect(f.session.getReceipts().get(row.id)?.view.repositoryId).toBe('stable-local');
  // 已成功但原窗口还没有重读，不能借旧行再次写入。
  await f.session.repository(row, 'star', 'pending');
  await f.session.change(row);
  expect(f.star).toHaveBeenCalledTimes(1);
  expect(f.save).not.toHaveBeenCalled();
});

it('CAP-01.5 归档在途或已归档都不发单仓命令；旧撤销只对未被新成功修改的条目生效', async () => {
  const f = fixture();
  const archiving = f.session.change(row);
  await f.session.repository(row, 'star', 'pending');
  await archiving;
  await f.session.repository({ ...row, status: 'archived' }, 'star', 'archived');
  expect(f.star).not.toHaveBeenCalled();
  const undo = f.show.mock.lastCall?.[0].actions[0].onClick;
  undo();
  await f.session.writes.settled();
  expect(f.save.mock.calls).toEqual([['in-a', 'archived'], ['in-a', 'pending']]);
});

it.each(['成功', '拒绝'])('CAP-01.5 断开、同号重连及换号隔离迟到的%s', async outcome => {
  const a = fixture(), oldNotice = vi.fn();
  a.session.subscribe(oldNotice);
  const first = a.session.repository(row, 'star', 'pending');
  a.disconnect();
  await a.session.repository(row, 'star', 'pending');
  const same = fixture(), b = fixture('15002');
  await b.session.repository({ ...row, starImportState: 'pending' }, 'reconcile', 'pending');
  if (outcome === '成功') a.ack.resolve(result);
  else a.ack.reject(new Error('旧连接断开'));
  await first;
  expect(a.star).toHaveBeenCalledTimes(1);
  expect(a.session.getReceipts().size).toBe(0);
  expect(oldNotice).not.toHaveBeenCalled();
  expect(a.show).not.toHaveBeenCalled();
  expect(same.session.getReceipts().size).toBe(0);
  expect(b.reconcile.mock.calls).toEqual([[{ accountId: '15002', itemId: 'in-a' }]]);
});

it('CAP-01.5 拒绝与业务错误均保留补同步；重读后显式点击才能重试', async () => {
  const f = fixture();
  const pending = { ...row, starImportState: 'pending' as const };
  f.reconcile.mockRejectedValueOnce(new Error('模拟账号拒绝'));
  await f.session.repository(pending, 'reconcile', 'pending');
  expect(f.session.getReceipts().get(row.id)?.view).toMatchObject({ error: '模拟账号拒绝', operation: 'reconcile' });
  f.session.observeRows([pending]);
  f.reconcile.mockResolvedValueOnce({ ...result, status: 'starred_pending_sync', error: '模拟本机写入失败' });
  await f.session.repository(pending, 'reconcile', 'pending');
  f.session.observeRows([pending]);
  await f.session.repository(pending, 'star', 'pending');
  expect(f.reconcile).toHaveBeenCalledTimes(2);
  expect(f.star).not.toHaveBeenCalled();
  expect(f.session.getReceipts().get(row.id)?.view).toMatchObject({ operation: 'reconcile', error: '模拟本机写入失败' });
  await f.session.repository(pending, 'reconcile', 'pending');
  expect(f.reconcile).toHaveBeenCalledTimes(3);
});

it('CAP-01.5 新的本地投影已确认取消且未保留，不再用历史入库 ID 跳转', async () => {
  const f = fixture();
  f.ack.resolve(result);
  await f.session.repository(row, 'star', 'pending');
  const removed = { ...row, status: 'ready' as const, repositoryId: 'stable-local', starImportState: 'imported' as const,
    githubStarred: false, retainedLocally: false };
  f.session.observeRows([removed]);
  expect(f.session.getReceipts().get(row.id)?.view).toMatchObject({ operation: 'star', repositoryId: null });
});
