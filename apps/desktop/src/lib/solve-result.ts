import type { SolveResult } from '@/lib/contracts';

export function readSolveResult(value: SolveResult, submitted: string): SolveResult {
  if (!value || !Array.isArray(value.hits) || !Array.isArray(value.intents) || !Array.isArray(value.preselected)) {
    throw new Error('找方案的结果不完整');
  }
  if (value.query?.trim() !== submitted) throw new Error('这份结果和刚才的问题不一致，请重新找。');
  return {
    ...value,
    extras: Array.isArray(value.extras) ? value.extras : [],
    fullMatchCount: Number.isFinite(value.fullMatchCount) ? value.fullMatchCount : 0,
    gapIntents: Array.isArray(value.gapIntents) ? value.gapIntents : [],
    suggestedScenarioId: value.suggestedScenarioId ?? null,
    suggestedScenarioCount: typeof value.suggestedScenarioCount === 'number' ? value.suggestedScenarioCount : null,
    pendingMatches: Number.isFinite(value.pendingMatches) ? value.pendingMatches : 0,
    hits: readHits(value.hits),
    // 旧后端没有这一项：当作没有后备候选
    moreHits: readHits(Array.isArray(value.moreHits) ? value.moreHits : []),
  };
}

function readHits(hits: SolveResult['hits']): SolveResult['hits'] {
  return hits.filter((hit) => hit && typeof hit.id === 'string' && hit.id).map((hit) => ({
    ...hit,
    matched: Array.isArray(hit.matched) ? hit.matched : [],
    missing: Array.isArray(hit.missing) ? hit.missing : [],
    why: hit.why ?? '',
    fullName: hit.fullName ?? hit.id,
    htmlUrl: hit.htmlUrl ?? '',
    starsCount: Number.isFinite(hit.starsCount) ? hit.starsCount : 0,
    fullMatch: Boolean(hit.fullMatch),
  }));
}
