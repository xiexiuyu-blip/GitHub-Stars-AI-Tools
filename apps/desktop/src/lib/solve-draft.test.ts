import { afterEach, describe, expect, it } from 'vitest';
import type { LibraryDetail } from '@/lib/contracts';
import { createSolveDraftStore, type SolveDraft } from '@/lib/solve-draft';

function detail(id: string, fullName: string): LibraryDetail {
  return {
    id,
    fullName,
    htmlUrl: `https://github.com/${fullName}`,
    description: 'desc',
    language: 'TypeScript',
    starsCount: 100,
    starredAt: '2026-10-01T00:00:00Z',
    pushedAt: '2026-10-02T00:00:00Z',
    oneLiner: `一句话：${fullName}`,
    form: 'cli',
    scenarioIds: ['scn-1'],
    readingStatus: 'unread',
    readingGroup: 'unseen',
    hasCard: true,
    confidence: 0.9,
    cardReview: 'suggested',
    whatItIs: null,
    capabilities: [],
    problemsSolved: [],
    useWhen: [],
    notFor: [],
    howToTry: null,
    integratesWith: [],
    alternativesHint: [],
    inspirationForFox: null,
    risks: [],
    license: null,
    maturity: null,
    zhFriendly: null,
    keywords: [],
    topics: [],
    forksCount: 1,
    readmeExcerpt: null,
  };
}

function draft(): SolveDraft {
  return {
    query: '做封面', activeQuery: '做封面', picked: ['b', 'a'], format: 'json', direct: false,
    result: {
      query: '做封面', intents: ['封面'], extras: [], hits: [], preselected: ['a', 'b'],
      fullMatchCount: 0, gapIntents: [], suggestedScenarioId: null, suggestedScenarioCount: null, pendingMatches: 0,
    },
  };
}

const { addDetailToSolveDraft, loadSolveDraft, saveSolveDraft } = createSolveDraftStore();
afterEach(() => saveSolveDraft(null));

describe('找方案会话草稿：新任务与普通返回', () => {
  it('换接后读取、追加和迟到保存互相隔离，即使重新连接同一个账号也从空白开始', () => {
    const old = createSolveDraftStore();
    const next = createSolveDraftStore();
    old.saveSolveDraft({ ...draft(), query: '私有输入', result: null });
    expect(next.loadSolveDraft()).toBeNull();
    expect(next.addDetailToSolveDraft(detail('b', 'acme/b'))).toEqual({ mode: 'created' });
    old.saveSolveDraft(draft());
    old.addDetailToSolveDraft(detail('c', 'acme/c'));
    expect(next.loadSolveDraft()).toMatchObject({ query: '一句话：acme/b', picked: ['b'] });
    expect(createSolveDraftStore().loadSolveDraft()).toBeNull();
  });

  it('详情明确加入已推荐的工具也记为人工选择，避免重查改掉它', () => {
    addDetailToSolveDraft(detail('b', 'acme/b'));
    saveSolveDraft({ ...loadSolveDraft()!, manual: null });
    expect(addDetailToSolveDraft(detail('b', 'acme/b'))).toEqual({ mode: 'already' });
    expect(loadSolveDraft()?.manual).toEqual({ items: [{ id: 'b', fullName: 'acme/b' }], direct: false });
  });

  it('没有待消费问题时恢复勾选顺序、格式和任务结果', () => {
    saveSolveDraft(draft());
    expect(loadSolveDraft()).toEqual(draft());
    expect(loadSolveDraft('   ')?.picked).toEqual(['b', 'a']);
  });

  it.each(['另一个问题', '做封面'])('明确带入「%s」是新任务，不能加载已有草稿', (question) => {
    saveSolveDraft(draft());
    expect(loadSolveDraft(question)).toBeNull();
  });

  it('消费带入问题、保存用户调整后，离开返回恢复这份草稿', () => {
    expect(loadSolveDraft('做封面')).toBeNull();
    saveSolveDraft({ ...draft(), picked: ['b'], format: 'agents', direct: true });
    expect(loadSolveDraft('')).toMatchObject({ picked: ['b'], format: 'agents', direct: true });
  });

  it('新搜索开始时清空旧草稿，未完成就离开不会复活上一任务', () => {
    saveSolveDraft(draft());
    saveSolveDraft(null);
    expect(loadSolveDraft('')).toBeNull();
  });

  it('未提交的输入可恢复，但不能带回旧题的搜索结果', () => {
    saveSolveDraft({ ...draft(), query: '剪辑视频', result: null, picked: [] });
    expect(loadSolveDraft()).toMatchObject({ query: '剪辑视频', result: null, picked: [] });
    expect(loadSolveDraft('剪辑视频')).toBeNull();
  });

  it('同题重查未完成时追加只改选择，改了题则不带旧工具', () => {
    const manual = { items: [{ id: 'a', fullName: 'acme/a' }], direct: false };
    const pending = { ...draft(), result: null, picked: [], manual };
    const added = detail('b', 'acme/b');
    saveSolveDraft(pending);
    expect(addDetailToSolveDraft(added)).toEqual({ mode: 'appended' });
    expect(addDetailToSolveDraft(added)).toEqual({ mode: 'already' });
    expect(loadSolveDraft()).toMatchObject({ result: null, picked: [], manual: { items: [{ id: 'a' }, { id: 'b' }] } });

    saveSolveDraft({ ...pending, query: '加字幕' });
    expect(addDetailToSolveDraft(added)).toEqual({ mode: 'created' });
    expect(loadSolveDraft()).toMatchObject({ activeQuery: '加字幕', picked: ['b'], manual: { items: [{ id: 'b' }] } });
  });

  it('addDetailToSolveDraft：无草稿新建、已有追加、已选中提示重复', () => {
    const d1 = detail('r1', 'acme/first');
    const d2 = detail('r2', 'acme/second');

    expect(addDetailToSolveDraft(d1)).toEqual({ mode: 'created' });
    const created = loadSolveDraft('');
    expect(created?.picked).toEqual(['r1']);
    expect(created?.result?.hits.map((h) => h.id)).toEqual(['r1']);

    expect(addDetailToSolveDraft(d1)).toEqual({ mode: 'already' });
    expect(addDetailToSolveDraft(d2)).toEqual({ mode: 'appended' });
    const updated = loadSolveDraft('');
    expect(updated?.picked).toEqual(['r1', 'r2']);
    expect(updated?.result?.hits.map((h) => h.id)).toEqual(['r1', 'r2']);
  });
});
