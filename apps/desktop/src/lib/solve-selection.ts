import type { SolveHit, SolveResult } from './contracts';
import { initialPicks, orderedPicks } from './solve-view';

/** null 表示还在用推荐。人工取消全部时 items 为空，只有主动切换才会 direct。 */
export type ManualSelection = {
  items: Pick<SolveHit, 'id' | 'fullName'>[];
  direct: boolean;
};

export function rememberSelection(hits: SolveHit[], picked: string[], direct: boolean): ManualSelection {
  return { items: orderedPicks(hits, picked).map(({ id, fullName }) => ({ id, fullName })), direct };
}

/** 同题只保留仍在本次候选中的工具。旧名称只用来解释缺项，生成时用新结果。 */
export function reconcileSelection(result: SolveResult, manual: ManualSelection | null) {
  if (!manual) return { result, picked: initialPicks(result), direct: false, notice: null };

  const visible = new Set(result.hits.map((hit) => hit.id));
  const ids = manual.items.map((item) => item.id);
  const extra = orderedPicks(result.moreHits ?? [], ids).filter((hit) => !visible.has(hit.id));
  const ready = extra.length ? { ...result, hits: [...result.hits, ...extra] } : result;
  const picked = orderedPicks(ready.hits, ids).map((hit) => hit.id);
  const kept = new Set(picked);
  const missing = manual.items.filter((item) => !kept.has(item.id)).map((item) => item.fullName);
  const notice = missing.length ? `这次没找到 ${missing.join('、')}，已从交接单移除。` : null;
  return { result: ready, picked, direct: manual.direct, notice };
}
