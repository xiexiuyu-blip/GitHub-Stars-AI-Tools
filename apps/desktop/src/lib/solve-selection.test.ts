import { describe, expect, it } from 'vitest';
import type { SolveHit, SolveResult } from './contracts';
import { reconcileSelection, rememberSelection } from './solve-selection';

function hit(id: string): SolveHit {
  return {
    id, fullName: `fox/${id}`, htmlUrl: '', starsCount: 0, oneLiner: null, form: null, scenarioIds: [],
    matched: [], missing: [], why: '', score: 1, fullMatch: true, hasCard: true,
  };
}

const result: SolveResult = {
  query: '做封面', intents: [], extras: [], hits: ['a', 'b'].map(hit), moreHits: ['c', 'd'].map(hit),
  preselected: ['b', 'a'], fullMatchCount: 2, gapIntents: [], suggestedScenarioId: null,
  suggestedScenarioCount: null, pendingMatches: 0,
};

describe('同题重新找工具', () => {
  it('默认推荐、手动全取消、主动直接交接互相独立', () => {
    expect(reconcileSelection(result, null)).toMatchObject({ picked: ['b', 'a'], direct: false });
    expect(reconcileSelection(result, { items: [], direct: false })).toMatchObject({ picked: [], direct: false });
    expect(reconcileSelection(result, { items: [], direct: true })).toMatchObject({ picked: [], direct: true });
  });

  it('按原主次顺序保留后备命中，内容采用本次结果，不加回取消项', () => {
    const manual = rememberSelection([{ ...hit('c'), fullName: '旧名字' }, hit('a')], ['c', 'a', 'c'], false);
    const next = reconcileSelection(result, manual);
    expect(next.picked).toEqual(['c', 'a']);
    expect(next.result.hits.map((item) => item.fullName)).toEqual(['fox/a', 'fox/b', 'fox/c']);
    expect(result.hits).toHaveLength(2);
    expect(next.notice).toBeNull();
  });

  it('按 ID 区分同名工具，缺项报名称，失去全部后也不自动换成其他工具', () => {
    const manual = rememberSelection([{ ...hit('x'), fullName: 'fox/a' }, hit('y')], ['y', 'x'], false);
    const next = reconcileSelection(result, manual);
    expect(next.notice).toBe('这次没找到 fox/y、fox/a，已从交接单移除。');
    expect(next.picked).toEqual([]);
    expect(next.direct).toBe(false);
  });

  it('直接模式保留仍能切回的选择，不自动切到推荐', () => {
    const manual = rememberSelection(['x', 'c', 'b'].map(hit), ['x', 'c', 'b'], true);
    expect(reconcileSelection(result, manual)).toMatchObject({ picked: ['c', 'b'], direct: true });
  });
});
