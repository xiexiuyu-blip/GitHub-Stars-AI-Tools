import { describe, expect, it } from 'vitest';
import type { InboxItem, InboxStarResult } from './contracts';
import { observeRepositoryReceipt, repositoryOutcome, repositoryView, type RepositoryReceipt } from './inbox-repository-action';

const url = 'https://github.com/demo/lantern';
const fresh: InboxItem = {
  id: 'inbox-link', normalizedUrl: url, originalUrl: url, title: '旧项目', itemType: 'github_repository',
  platform: 'github', sourceContext: '', userNote: '原项目备注', status: 'pending',
  repositoryId: null, githubStarred: false, createdAt: '',
};
const bound = { boundFullName: 'demo/lantern', repositoryId: 'local-42' };
const candidate = { ...fresh, candidateGithubId: '42', repositoryId: bound.repositoryId, githubStarred: true };
const conflict = { ...fresh, identityConflict: true as const };

function previous(status: 'unstarred' | 'imported', retainedLocally: boolean): InboxStarResult {
  return { status, githubRepositoryId: '42', fullName: bound.boundFullName, githubStarred: status === 'imported',
    repositoryId: status === 'imported' || retainedLocally ? bound.repositoryId : null, retainedLocally, error: null };
}

// 模拟操作之后的 list_inbox；另用不带回执的 repositoryView 验证重开。
function afterRead(item: InboxItem, receipt: RepositoryReceipt) {
  return repositoryView(item, observeRepositoryReceipt(receipt, item) ?? undefined);
}

describe('CAP-01.5 旧链接身份与再收藏核对', () => {
  it.each([
    ['无同名候选', conflict], ['仍有同名候选', { ...candidate, identityConflict: true as const }],
  ] as const)('A：未绑定旧链接已有身份冲突（%s），先核对，不放行任一命令或详情', (_name, item) => {
    expect(repositoryView(item)).toMatchObject({ operation: null, repositoryId: null, message: expect.stringMatching(/核对|核实/) });
  });

  it('A：候选核对期间出现换主，上一笔拒绝不能把补同步按钮带回冲突行', () => {
    const rejected = repositoryOutcome(candidate, 'reconcile', null, '模拟请求未完成');
    expect(afterRead(conflict, rejected)).toMatchObject({ operation: null, repositoryId: null, message: expect.stringMatching(/核对|核实/) });
  });

  it('A 正对照：真正新链接允许显式 Star，唯一同名候选只允许核对', () => {
    expect(repositoryView(fresh)).toMatchObject({ operation: 'star', repositoryId: null });
    expect(repositoryView(candidate)).toMatchObject({ operation: 'reconcile', repositoryId: null, message: expect.stringContaining('42') });
  });

  it.each([
    ['unstarred', false], ['unstarred', true], ['imported', true],
  ] as const)('B：原 %s（本机保留 %s）再次收藏后读到持久 pending，重开和留在页面都只读恢复', (state, retainedLocally) => {
    const oldReceipt = repositoryOutcome(candidate, 'reconcile', previous(state, retainedLocally));
    const row: InboxItem = { ...fresh, ...bound, status: retainedLocally ? 'ready' : 'pending', retainedLocally,
      starImportState: 'pending', starImportError: '' };
    for (const view of [repositoryView(row), afterRead(row, oldReceipt)]) {
      expect(view).toMatchObject({ operation: 'reconcile', repositoryId: null });
      expect(view?.message).not.toMatch(/未收藏|已进资料库/);
    }
  });

  it.each(['命令拒绝', '业务失败'] as const)('B：在途%s后，按新读到的 pending 恢复，不因旧 ID、收藏快照或错误文案再次 Star', failure => {
    const old = previous('unstarred', true);
    const item: InboxItem = { ...fresh, ...bound, retainedLocally: true, starImportState: 'unstarred' };
    const error = '模拟连接中断';
    const receipt = repositoryOutcome(item, 'star', failure === '命令拒绝' ? null : { ...old, status: 'failed', error }, error);
    const pending: InboxItem = { ...item, githubStarred: true, starImportState: 'pending', starImportError: '' };
    expect(afterRead(pending, receipt)).toMatchObject({ operation: 'reconcile', repositoryId: null, error });
    expect(repositoryView(pending)).toMatchObject({ operation: 'reconcile', repositoryId: null });
  });

  it.each([
    [true, 'ready', null, bound.repositoryId],
    [false, 'pending', 'reconcile', null],
  ] as const)('C：全量确认同一 ID 已重新收藏（本机保留 %s），已关联可查看，否则只读补齐', (retainedLocally, status, operation, repositoryId) => {
    // 未留存的对应项也能按稳定 GitHub ID 找到本机行，但收集条目尚未关联。
    const row: InboxItem = { ...fresh, ...bound, status, retainedLocally, starImportState: 'unstarred', githubStarred: true };
    const cancelled = repositoryOutcome(candidate, 'reconcile', previous('unstarred', retainedLocally));
    for (const view of [repositoryView(row), afterRead(row, cancelled)]) {
      expect(view).toMatchObject({ operation, repositoryId });
      expect(view?.message).not.toMatch(/未收藏|没有收藏|已取消/);
    }
  });

  it.each([
    ['只有同名候选', candidate],
    ['缺本机定位', { ...fresh, githubStarred: true, boundFullName: bound.boundFullName }],
  ] as const)('C：已收藏但%s，只读补齐；归档后旧 ID 不提供详情', (_reason, input) => {
    const row = { ...input, starImportState: 'unstarred' as const, retainedLocally: true };
    const cancelled = repositoryOutcome(candidate, 'reconcile', previous('unstarred', true));
    expect(repositoryView(row)).toMatchObject({ operation: 'reconcile', repositoryId: null });
    expect(afterRead(row, cancelled)).toMatchObject({ operation: 'reconcile', repositoryId: null });
    expect(afterRead({ ...row, status: 'archived' }, cancelled)).toMatchObject({ operation: null, repositoryId: null });
  });

  it('C：旧归档行只有历史本机 ID、没有可靠关联，不放出旧回执里的详情', () => {
    const archived: InboxItem = { ...fresh, status: 'archived', repositoryId: bound.repositoryId,
      githubStarred: true, retainedLocally: true, starImportState: 'unstarred' };
    const old = repositoryOutcome(candidate, 'reconcile', previous('unstarred', true));
    expect(repositoryView(archived)).toMatchObject({ operation: null, repositoryId: null });
    expect(afterRead(archived, old)).toMatchObject({ operation: null, repositoryId: null });
  });

  it.each([false, true])('B/C 正对照：实际取消（本机保留 %s），旧错误不是 pending 的证据', retainedLocally => {
    for (const state of ['unstarred', 'imported'] as const) {
      const row: InboxItem = { ...fresh, ...bound, retainedLocally, starImportState: state,
        githubStarred: false, starImportError: 'GitHub 收藏结果保存失败：空间不足' };
      expect(repositoryView(row)).toMatchObject({ state: 'unstarred', operation: 'star',
        repositoryId: retainedLocally ? bound.repositoryId : null, message: expect.stringMatching(/未收藏|已取消/) });
    }
  });
});
