import { describe, expect, it } from 'vitest';
import type { InboxItem, InboxStarResult } from './contracts';
import { repositoryView, repositoryOutcome } from './inbox-repository-action';

const url = 'https://github.com/demo/lantern';
const row: InboxItem = {
  id: 'in-a', normalizedUrl: url, originalUrl: url, title: '原帖中的工具',
  itemType: 'github_repository', platform: 'github', sourceContext: '合成读书会', userNote: '个人备注',
  status: 'pending', repositoryId: null, githubStarred: false, createdAt: '2026-01-01T00:00:00Z',
};
const id = '15001:65001';
const success: InboxStarResult = {
  status: 'imported', githubStarred: true, retainedLocally: true, repositoryId: id,
  githubRepositoryId: '65001', fullName: 'demo/new-name', error: null,
};

describe('CAP-01.5 收集条目的操作资格', () => {
  it.each([
    { itemType: 'webpage' }, { itemType: 'github_skill' }, { itemType: 'github_repo' },
    { normalizedUrl: url + '/blob/main/SKILL.md' }, { normalizedUrl: url + '/tree/main/docs' },
    { normalizedUrl: 'https://github.com/settings/profile' }, { normalizedUrl: 'https://github.com/../x' },
    { normalizedUrl: 'https://github.com.invalid/demo/lantern' }, { normalizedUrl: 'https://u@github.com/demo/lantern' },
    { originalUrl: url + '/blob/main/docs/tutorial.md' },
  ])('非仓库、子路径及未确认候选没有任何仓库动作：%j', patch => {
    expect(repositoryView({ ...row, ...patch })).toBeNull();
  });

  it.each<[Partial<InboxItem>, string | null, string | null]>([
    [{}, 'star', null],
    [{ githubStarred: undefined, starImportState: undefined }, 'star', null],
    [{ repositoryId: id, githubStarred: true }, 'reconcile', null],
    [{ starImportState: 'pending' }, 'reconcile', null],
    [{ starImportState: 'starred_pending_sync', repositoryId: id }, 'reconcile', null],
    [{ starImportState: 'follow_up', repositoryId: id }, 'reconcile', null],
    [{ starImportState: 'imported', githubStarred: true, repositoryId: id }, null, id],
    [{ starImportState: 'imported', githubStarred: true }, null, null],
    [{ starImportState: 'imported', githubStarred: false, retainedLocally: true, repositoryId: id }, 'star', id],
    [{ starImportState: 'unstarred', retainedLocally: false, repositoryId: id }, 'star', null],
    [{ status: 'archived' }, null, null],
    [{ status: 'archived', starImportState: 'imported', githubStarred: true, repositoryId: id }, null, id],
    [{ status: 'failed', starImportState: 'pending', starImportError: '模拟连接中断' }, 'reconcile', null],
  ])('状态 %j → 写动作 %s、本机定位 %s', (patch, operation, repositoryId) => {
    expect(repositoryView({ ...row, ...patch })).toMatchObject({ fullName: 'demo/lantern', operation, repositoryId });
  });

  it('未绑定的同名匹配将具体 GitHub ID 收进核对详情，主文案保持简洁，不拿命中的本机 ID 当详情目标', () => {
    const candidate = { ...row, githubStarred: true, repositoryId: id, candidateGithubId: '9007199254740993' };
    const view = repositoryView(candidate);
    expect(view).toMatchObject({ state: 'known', operation: 'reconcile', repositoryId: null });
    expect(view?.detail).toBe('本机匹配到同名项目（GitHub ID 9007199254740993）');
    expect(view?.message).toContain('资料库已有同名项目');
    expect(view?.message).toContain('请确认是要关联的项目');
    expect(view?.message).toContain('不会再次 Star');
    expect(repositoryView({ ...candidate, status: 'archived' })).toMatchObject({ operation: null, repositoryId: null });
    expect(repositoryView({ ...row, githubStarred: true })?.message).not.toContain('同名');
    expect(repositoryView({ ...candidate, starImportState: 'imported' })?.message).not.toContain('同名');
  });

  it.each([true, false])('未绑定候选保留字符串身份，归档只读，不取决于本机收藏标志 %s', githubStarred => {
    const candidate = { ...row, candidateGithubId: '9007199254740993', repositoryId: id, githubStarred };
    expect(repositoryView(candidate)).toMatchObject({ operation: 'reconcile', repositoryId: null,
      detail: expect.stringContaining('GitHub ID 9007199254740993') });
    const archived = repositoryView({ ...candidate, status: 'archived' });
    expect(archived).toMatchObject({ operation: null, repositoryId: null,
      detail: expect.stringContaining('GitHub ID 9007199254740993') });
    expect(archived?.message).not.toMatch(/请确认|再补本机同步/);
  });

  it('不把数值类型的候选 ID 转为可确认的字符串', () => {
    const item = { ...row, repositoryId: id, githubStarred: true, candidateGithubId: 42 as unknown as string };
    expect(repositoryView(item)).toMatchObject({ operation: null, repositoryId: null });
    expect(repositoryView(item)?.message).not.toContain('42');
  });

  it('候选 ID 无效时不回显也不提交，只有可读的固定身份才能确认', () => {
    const view = repositoryView({ ...row, githubStarred: true, candidateGithubId: 'invalid-private-value' });
    expect(view).toMatchObject({ operation: null, repositoryId: null });
    expect(view?.message).not.toContain('invalid-private-value');
  });

  it('已取消的最新回执不能因旧归档行仍有 ID 而重新获得详情', () => {
    const receipt = repositoryOutcome(row, 'reconcile', { ...success, status: 'unstarred', githubStarred: false, retainedLocally: false });
    const archived = { ...row, status: 'archived' as const, repositoryId: id, githubStarred: true };
    expect(repositoryView(archived, receipt)).toMatchObject({ operation: null, repositoryId: null });
  });

  it('远端已取消，按是否实际留存分别说明，不从旧 ID 推断仍可查看', () => {
    const cancelled = { ...row, starImportState: 'unstarred' as const, repositoryId: id };
    expect(repositoryView({ ...cancelled, retainedLocally: true })?.message).toMatch(/本机仍保留/);
    expect(repositoryView({ ...cancelled, retainedLocally: false })?.message).toMatch(/本机没有保留/);
  });

  it('按回执的稳定 ID 和新名字定位，不从标题或 GitHub 数字 ID 拼导航目标', () => {
    const receipt = repositoryOutcome(row, 'star', { ...success, repositoryId: 'local-original-id' });
    expect(receipt).toMatchObject({ id: 'in-a', view: { fullName: 'demo/new-name', repositoryId: 'local-original-id', operation: null } });
    expect(repositoryView({ ...row, status: 'archived' }, receipt)?.operation).toBeNull();
    expect(repositoryView({ ...row, id: 'another' }, receipt)?.operation).toBe('star');
  });

  it('回执带 error 不是完整成功；远端确认后只补同步，不能二次 Star', () => {
    for (const status of ['starred_pending_sync', 'failed', 'imported'] as const) {
      const receipt = repositoryOutcome(row, 'star', { ...success, status, error: '模拟本机写入中断' });
      expect(receipt.view).toMatchObject({ operation: 'reconcile', repositoryId: null, error: '模拟本机写入中断' });
    }
    const failure = { ...success, error: '模拟远端拒绝', status: 'failed' as const, githubStarred: false, repositoryId: null };
    expect(repositoryOutcome(row, 'star', failure).view.operation).toBe('star');
    expect(repositoryOutcome(row, 'reconcile', failure).view.operation).toBe('reconcile');
  });

  it('拒绝不假报成功，也不回显私密技术信息', () => {
    const receipt = repositoryOutcome(row, 'reconcile', null, new Error('Authorization: Bearer SYNTHETIC_ONLY /private/test/path'));
    expect(receipt.view).toMatchObject({ repositoryId: null, operation: 'reconcile' });
    expect(receipt.view.error).toBeTruthy();
    expect(JSON.stringify(receipt)).not.toMatch(/SYNTHETIC_ONLY|private\/test/);
  });
});
