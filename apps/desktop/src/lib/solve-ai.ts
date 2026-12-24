import { getAiSpendSnapshot } from './api';
import { needsBudgetConfirmation } from './ai-spend';

const key = 'fsl.solve.ai';
type PreferenceStorage = Pick<Storage, 'getItem' | 'setItem'>;

export function readSolveAiPreference(storage?: PreferenceStorage): boolean {
  try {
    // localStorage 本身的 getter 也可能抛错，因此必须在 try 内访问。
    const local = storage ?? window.localStorage;
    let raw = local.getItem(key);
    if (raw === '1' || raw === '0') {
      raw = raw === '1' ? 'true' : 'false';
      local.setItem(key, raw);
    }
    return raw === 'true';
  } catch {
    return false;
  }
}

export function saveSolveAiPreference(on: boolean, storage?: PreferenceStorage): boolean {
  try {
    (storage ?? window.localStorage).setItem(key, on ? 'true' : 'false');
    return true;
  } catch {
    return false;
  }
}

export type SolveAiNotice = { message: string; action: string; tab: 'ai' | 'organize' };

// 只给明确发起的查找传 run。切页、恢复草稿、更新提示都是只读；后端仍须在发送前按实际开销预留。
export async function inspectSolveAi(configured: boolean, current: () => boolean,
  report: (notice: SolveAiNotice | null) => void, run?: () => void | Promise<void>,
): Promise<void> {
  if (!current()) return;
  const s = await getAiSpendSnapshot().catch(() => null);
  if (!current()) return;
  let notice: SolveAiNotice | null = null;
  if (!s) {
    notice = { message: '暂时无法确认 AI 额度，本次按本地排序', action: '去设置查看', tab: 'organize' };
  } else if (s.pauseAllPaidAi) {
    notice = { message: '已暂停全部付费 AI，本次按本地排序', action: '去设置查看', tab: 'organize' };
  } else if (!configured) {
    notice = { message: '还未配置 AI 服务，本次按本地排序', action: '去设置 AI', tab: 'ai' };
  } else if (s.onDemandLimit === 0) {
    notice = { message: '按需 AI 额度未开启，本次按本地排序', action: '去开启按需额度', tab: 'organize' };
  } else if (needsBudgetConfirmation(s.onDemandLimit)) {
    notice = { message: '原按需额度需要重新确认，本次按本地排序', action: '去设置查看', tab: 'organize' };
  } else if (s.onDemandRemaining === 0 || s.rerankRemaining === 0) {
    notice = { message: s.onDemandRemaining === 0 ? '按需 AI 额度暂时用完，本次按本地排序' : 'AI 精选额度暂时用完，本次按本地排序',
      action: '去设置查看', tab: 'organize' };
  }
  report(notice);
  if (!notice && current()) await run?.();
}
