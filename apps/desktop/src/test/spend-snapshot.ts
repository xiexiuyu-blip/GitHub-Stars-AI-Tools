import type { AiSpendSnapshot } from '@/lib/ai-spend';

// 只有测试显式授予的额度才非零。使用独立数字，避免两桶或总账接反也能通过。
export function spendSample(overrides: Partial<AiSpendSnapshot> = {}): AiSpendSnapshot {
  return {
    pauseAllPaidAi: false, paused: false,
    onDemandLimit: 0, onDemandUsed: 0, onDemandReserved: 0, onDemandRemaining: 0,
    backgroundLimit: 0, backgroundUsed: 0, backgroundReserved: 0, backgroundRemaining: 0,
    rerankLimit: 0, rerankUsed: 0, rerankRemaining: 0,
    fullScan24h: 0, singleRedo24h: 0, probe24h: 0, legacy24h: 0, total24h: 0,
    queued: 0, running: 0, failed: 0, ...overrides,
  };
}
