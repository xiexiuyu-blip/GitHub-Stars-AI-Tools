import { renderToStaticMarkup } from 'react-dom/server';
import { afterEach, expect, it } from 'vitest';
import { setInvokeForTests } from '@/lib/api';
import { createSpendSettings } from '@/lib/spend-settings-state';
import { spendSample } from '@/test/spend-snapshot';
import { GlobalPauseBar, OnDemandPanel, SpendMetrics } from './spend-controls';
import SOURCE from './organize-section.tsx?raw';

afterEach(() => setInvokeForTests(null));

it('全局停付、按需、整理现有收藏、日常、总账依次出现；错误可以重读', () => {
  const panels = ['<GlobalPauseBar', '<OnDemandPanel', '<FullScanPanelView', '{DAILY_ORGANIZE_TITLE}', '<SpendMetrics'];
  const positions = panels.map(tag => SOURCE.indexOf(tag));
  expect(positions.every(n => n >= 0)).toBe(true);
  expect(positions).toEqual([...positions].sort((a,b) => a-b));
  expect(SOURCE).toContain('重新读取费用设置');
});

it('全局开关的两个状态与说明均完整，名称可以用于键盘导航', () => {
  const render = (paused: boolean) => renderToStaticMarkup(<GlobalPauseBar paused={paused} busy={false} onChange={() => {}} />);
  expect(render(false)).toContain('>暂停全部付费 AI</button>');
  expect(render(false)).toContain('需要时可一键停掉所有会产生费用的 AI 请求；已有的中文说明、缓存和本地查找照常可用。');
  expect(render(true)).toContain('已暂停全部付费 AI');
  expect(render(true)).toContain('已停止发出任何新的付费 AI 请求（包括每天自动整理、整理现有收藏、找方案 AI 精选和连接测试）。已有的中文说明、本地缓存和查找照常可用。');
  expect(render(true)).toContain('>恢复付费 AI 权限</button>');
});

it('已选择和还待确认的额度不能混为一档；真实确认区与取消键、处理中的按键隔离', async () => {
  const session = createSpendSettings();
  const snapshot = spendSample({ onDemandLimit: 50_000 });
  setInvokeForTests(async () => snapshot);
  await session.refresh();
  const render = () => renderToStaticMarkup(<OnDemandPanel session={session} state={session.getSnapshot()} onIntent={() => {}} say={() => {}} />);
  expect(render()).toContain('按需 AI 额度（按滚动 24 小时计）');
  expect(render()).toContain('用于你主动触发的 AI 功能（目前含「找方案」AI 精选，后续中文阅读和搜项目也共用这笔额度）。与下方的后台自动整理互不影响；只开启这里不会启动后台自动整理。');
  expect(render()).toContain('自定义按需额度');
  expect(render()).not.toContain('>确认开启</button>');
  await session.chooseBudget(200_000);
  const markup = render();
  expect(markup.match(/aria-pressed="true"/g)).toHaveLength(1);
  expect(markup.match(/<button[^>]+aria-pressed="true"[^>]*>[\s\S]*?<\/button>/)?.[0]).toContain('轻量');
  expect(markup).toContain('aria-label="确认按需额度"');
  expect(markup).toContain('每 24 小时按需最多使用约 20 万 token（其中「找方案」AI 精选最多可用 10 万 token；具体费用以服务商账单为准）。不会启动后台自动整理，用到上限即停，随时可以关闭。');
  expect(markup).toContain('>确认开启</button>');
  expect(markup).toContain('>取消</button>');
  session.cancelBudget();
  expect(render()).not.toContain('aria-label="确认按需额度"');
});

it('底部独立显示三格和非零明细，而不是把总账或探测塞进后台日常', () => {
  const markup = renderToStaticMarkup(<SpendMetrics snapshot={spendSample({ legacy24h: 9001, probe24h: 52, total24h: 9053 })} />);
  for (const text of ['按需额度（24 小时）', '每天自动整理额度', '后台队列与 24 小时总计',
    '进行中 0 · 失败 0 · 24 小时全部 AI 共用约 9053 token', '含连接测试 52 · 旧版记录 9001']) expect(markup).toContain(text);
  expect(markup).not.toContain('含整理现有收藏');
});
