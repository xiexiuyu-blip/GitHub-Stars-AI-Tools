import { describe, expect, it } from 'vitest';
import type { SolveResult } from '@/lib/contracts';
import { readSolveResult } from './solve-result';

const result: SolveResult = {
  query: '剪辑视频。不要上传原片。', intents: [], extras: [], hits: [], preselected: [],
  fullMatchCount: 0, gapIntents: [], suggestedScenarioId: null, suggestedScenarioCount: null, pendingMatches: 0,
};

describe('找方案的题目归属', () => {
  it('要求整道题匹配，即使首句一样也不收旧结果', () => {
    expect(() => readSolveResult(result, '剪辑视频。只导出字幕。')).toThrow('不一致');
    expect(readSolveResult(result, result.query).query).toBe(result.query);
  });

  it('旧响应可以没有后备候选，缺少题目则不能交接', () => {
    expect(readSolveResult(result, result.query).moreHits).toEqual([]);
    expect(() => readSolveResult({ ...result, query: '' }, result.query)).toThrow('不一致');
  });
});
