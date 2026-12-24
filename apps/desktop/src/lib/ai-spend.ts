// 一个回执同时描述授权与账本；缺字段不能按 0 或“允许”解读。前端不重新计算可用余额。
const counts = [
  'onDemandLimit', 'onDemandUsed', 'onDemandReserved', 'onDemandRemaining',
  'backgroundLimit', 'backgroundUsed', 'backgroundReserved', 'backgroundRemaining',
  'rerankLimit', 'rerankUsed', 'rerankRemaining',
  'fullScan24h', 'singleRedo24h', 'probe24h', 'legacy24h', 'total24h', 'queued', 'running', 'failed',
] as const;

export type AiSpendSnapshot = Record<(typeof counts)[number], number> & {
  pauseAllPaidAi: boolean;
  paused: boolean;
};

function isSnapshot(value: unknown): value is AiSpendSnapshot {
  if (value === null || typeof value !== 'object' || Array.isArray(value)) return false;
  const fields = value as Record<string, unknown>;
  return typeof fields.pauseAllPaidAi === 'boolean' && typeof fields.paused === 'boolean' &&
    counts.every(key => {
      const n = fields[key];
      return typeof n === 'number' && Number.isSafeInteger(n) && n >= 0;
    });
}

export function readAiSpendSnapshot(value: unknown): AiSpendSnapshot {
  if (!isSnapshot(value)) throw new Error('无法确认 AI 额度与授权状态，请重新读取费用设置。');
  return value;
}
