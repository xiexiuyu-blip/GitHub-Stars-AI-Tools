import { rememberSelection, type ManualSelection } from './solve-selection';
import type { PackFormat } from '@/lib/api';
import type { LibraryDetail, RerankResult, SolveHit, SolveResult } from '@/lib/contracts';

/**
 * 「找方案」的草稿：问了什么、找到了什么、勾了哪些、选了哪种格式、是不是直接交给 Codex。
 * 切到别的页面（资料库、发现……）再回来时接着用，不要让人白做一遍。只放在内存里，关掉应用就没了。
 */
export type SolveRerankPhase = 'idle' | 'loading' | 'done';

export type SolveDraft = {
  query: string;
  activeQuery: string;
  /** 还没提交、搜索中或失败时，只保留编辑状态，不能恢复为可复制的结果。 */
  result: SolveResult | null;
  picked: string[];
  /** 人工选择也要能跨过未完成的重查。null 表示仍按推荐，旧草稿按人工处理。 */
  manual?: ManualSelection | null;
  selectionNotice?: string | null;
  format: PackFormat;
  /** 没勾工具、直接交给 Codex。旧草稿没传这个字段时当作 false。 */
  direct?: boolean;
  /** AI 精选结果。旧草稿没传就当作没有。 */
  rerank?: RerankResult | null;
  /** 进行中的精选恢复时当作 idle：请求已经没人等了。 */
  rerankPhase?: SolveRerankPhase;
};

/** 每个工作区会话独有。过期回调即使保存，也写不到下一次连接。 */
export function createSolveDraftStore() {
  let current: SolveDraft | null = null;

  function saveSolveDraft(draft: SolveDraft | null) {
    current = draft;
  }

  function loadSolveDraft(initialQuestion = '') {
    return initialQuestion.trim() ? null : current;
  }

  function addDetailToSolveDraft(detail: LibraryDetail) {
    return addDetail(current, detail, saveSolveDraft);
  }

  return { saveSolveDraft, loadSolveDraft, addDetailToSolveDraft };
}

export type SolveDraftStore = ReturnType<typeof createSolveDraftStore>;

export function draftSelection(draft: SolveDraft | null): ManualSelection | null {
  if (draft?.manual !== undefined) return draft.manual;
  return draft?.result ? rememberSelection(draft.result.hits, draft.picked, Boolean(draft.direct)) : null;
}

/** 从工具详情一键加入「找方案」草稿：已有草稿则追加并选中，没有则新建一份单工具草稿。 */
function addDetail(
  current: SolveDraft | null,
  detail: LibraryDetail,
  saveSolveDraft: (next: SolveDraft) => void,
): { mode: 'appended' | 'already' | 'created' } {
  // 同题重查被切页打断时，只追加意图。等下次「找」核对候选，不复活旧结果。
  if (current?.manual && !current.result && current.query.trim() === current.activeQuery) {
    const { items, direct } = current.manual;
    const included = items.some((item) => item.id === detail.id);
    if (included && !direct) return { mode: 'already' };
    const next = included ? items : [...items, { id: detail.id, fullName: detail.fullName }];
    saveSolveDraft({ ...current, manual: { items: next, direct: false } });
    return { mode: 'appended' };
  }

  const why = detail.oneLiner?.trim() || detail.whatItIs?.trim() || '从详情手动加入';
  const hit: SolveHit = {
    id: detail.id,
    fullName: detail.fullName,
    htmlUrl: detail.htmlUrl,
    starsCount: detail.starsCount,
    pushedAt: detail.pushedAt,
    archived: detail.archived ?? null,
    readingGroup: detail.readingGroup, trialNote: detail.trial?.note,
    oneLiner: detail.oneLiner,
    form: detail.form,
    scenarioIds: detail.scenarioIds,
    matched: [],
    missing: [],
    why,
    score: 1,
    fullMatch: true,
    hasCard: detail.hasCard,
  };

  if (!current?.result) {
    const label = current?.query.trim() || detail.oneLiner?.trim() || detail.fullName;
    saveSolveDraft({
      query: label,
      activeQuery: label,
      result: {
        query: label,
        intents: [],
        extras: [],
        hits: [hit],
        preselected: [detail.id],
        fullMatchCount: 1,
        gapIntents: [],
        suggestedScenarioId: null,
        suggestedScenarioCount: null,
        pendingMatches: 0,
      },
      picked: [detail.id],
      manual: rememberSelection([hit], [detail.id], false),
      format: current?.format ?? 'markdown',
      direct: false,
      rerank: null,
      rerankPhase: 'idle',
    });
    return { mode: 'created' };
  }

  const included = current.picked.includes(detail.id);
  if (included && !current.direct) {
    // 即便本来就是默认推荐，点过「加入当前方案」也要按人工选择保留顺序。
    if (!current.manual) saveSolveDraft({ ...current, manual: rememberSelection(current.result.hits, current.picked, false) });
    return { mode: 'already' };
  }

  const hasHit = current.result.hits.some((item) => item.id === detail.id);
  const result = hasHit ? current.result : { ...current.result, hits: [...current.result.hits, hit] };
  const picked = included ? current.picked : [...current.picked, detail.id];
  saveSolveDraft({
    ...current,
    result,
    picked,
    manual: rememberSelection(result.hits, picked, false),
    selectionNotice: null,
    direct: false,
  });
  return { mode: 'appended' };
}
