import { expect, it } from 'vitest';
import { formatTokens, fullScanConfirmLines, fullScanPanel, roundedEstimate, scanConfirmation, type AutomationStatus } from './automation-view';
import samples from './spend-samples.json';

it.each(samples)('按后端原值展示并确认 $count 项，均值 $sample', sample => {
  const preview = { ...sample, accountId: '1', previewId: 'fixed', expiresAt: '2030-01-01T00:00:00Z', durationSeconds: 172800 };
  const panel = fullScanPanel({ spendPreview: preview, awaiting: 99, providerConfigured: true,
    enabled: false, dailyBudgetTokens: 0, paused: false, pauseReason: null, tokens24h: 0,
    budgetRemaining: 0, queued: 0, running: 0, failed: 0, model: null } satisfies AutomationStatus);
  if (panel.kind !== 'ready' || !panel.preview) throw Error('没有预览');
  expect(panel.pending).toBe(sample.count);
  expect(panel.preview.stopTokens).toBe(sample.stopTokens);
  expect(panel.preview.estimateTokens).toBe(sample.estimateTokens);
  expect(fullScanConfirmLines(panel.preview.count, roundedEstimate(panel.preview.estimateTokens), panel.preview.stopTokens)[2])
    .toContain(`上限约 ${formatTokens(sample.stopTokens)} token`);
  expect(scanConfirmation(panel.preview, 0)).toEqual({ confirmed: true, previewId: 'fixed' });
  expect(scanConfirmation(panel.preview, Date.parse(preview.expiresAt))).toBeNull();
});
