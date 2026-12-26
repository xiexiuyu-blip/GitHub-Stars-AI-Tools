// 一个回执同时描述授权与账本；缺字段不能按 0 或“允许”解读。前端不重新计算可用余额。
export const MIN_ON_DEMAND_BUDGET = 20_000;
export const MAX_ON_DEMAND_BUDGET = 2_000_000;

export function needsBudgetConfirmation(limit: number): boolean {
  return limit > 0 && limit < MIN_ON_DEMAND_BUDGET;
}

const counts = [
  'onDemandLimit', 'onDemandUsed', 'onDemandReserved', 'onDemandPending', 'onDemandRemaining',
  'backgroundLimit', 'backgroundUsed', 'backgroundReserved', 'backgroundPending', 'backgroundRemaining',
  'rerankLimit', 'rerankUsed', 'rerankReserved', 'rerankPending', 'rerankRemaining',
  'fullScan24h', 'fullScanReserved', 'fullScanPending',
  'singleRedo24h', 'singleRedoReserved', 'singleRedoPending',
  'probe24h', 'probeReserved', 'probePending', 'legacy24h', 'legacyReserved', 'legacyPending',
  'total24h', 'queued', 'running', 'failed',
] as const;

export type AiSpendSnapshot = Record<(typeof counts)[number], number> & {
  pauseAllPaidAi: boolean;
  paused: boolean;
  fullScanActive: boolean;
  onDemandCarried?: number;
  backgroundCarried?: number;
};

function isSnapshot(value: unknown): value is AiSpendSnapshot {
  if (value === null || typeof value !== 'object' || Array.isArray(value)) return false;
  const fields = value as Record<string, unknown>;
  return typeof fields.pauseAllPaidAi === 'boolean' && typeof fields.paused === 'boolean' &&
    typeof fields.fullScanActive === 'boolean' &&
    ['onDemandCarried', 'backgroundCarried'].every(key => {
      const n = fields[key];
      return !(key in fields) || (typeof n === 'number' && Number.isSafeInteger(n) && n >= 0);
    }) && counts.every(key => {
      const n = fields[key];
      return typeof n === 'number' && Number.isSafeInteger(n) && n >= 0 &&
        (key !== 'onDemandLimit' || n <= MAX_ON_DEMAND_BUDGET);
    });
}

export function readAiSpendSnapshot(value: unknown): AiSpendSnapshot {
  if (!isSnapshot(value)) throw new Error('无法确认 AI 额度与授权状态，请重新读取费用设置。');
  return value;
}
