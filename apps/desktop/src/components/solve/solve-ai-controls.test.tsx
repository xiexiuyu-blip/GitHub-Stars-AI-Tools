import { renderToStaticMarkup } from 'react-dom/server';
import { afterEach, expect, it, vi } from 'vitest';
import { setInvokeForTests } from '@/lib/api';
import type { SolveAiNotice } from '@/lib/solve-ai';
import { SolveAiControls, SolveAiSettingsLink } from './solve-ai-controls';

afterEach(() => setInvokeForTests(null));

it.each([
  { message: '还未配置 AI 服务，本次按本地排序', action: '去设置 AI', tab: 'ai' },
  { message: '已暂停全部付费 AI，本次按本地排序', action: '去设置查看', tab: 'organize' },
  { message: '按需 AI 额度未开启，本次按本地排序', action: '去开启按需额度', tab: 'organize' },
] satisfies SolveAiNotice[])('开关开但被拦：温和提示，点 $action 只导航到 $tab，不改偏好或额度', notice => {
  const ai = vi.fn(), organize = vi.fn(), toggle = vi.fn(), ipc = vi.fn();
  setInvokeForTests(ipc);
  const html = renderToStaticMarkup(<SolveAiControls enabled notice={notice} status={null} preferenceError={null}
    onOpenAi={ai} onOpenOrganize={organize} onToggle={toggle} />);
  expect(html).toContain(notice.message);
  expect(html).toContain('role="status"');
  expect(html).not.toContain('role="alert"');
  expect(html).toContain(`>${notice.action}</button>`);
  expect(html).toContain('aria-describedby="solve-ai-cost"');
  const link = SolveAiSettingsLink({ notice, onOpenAi: ai, onOpenOrganize: organize });
  expect(link).not.toBeNull();
  link!.props.onClick();
  expect(ai).toHaveBeenCalledTimes(notice.tab === 'ai' ? 1 : 0);
  expect(organize).toHaveBeenCalledTimes(notice.tab === 'organize' ? 1 : 0);
  expect(toggle).not.toHaveBeenCalled();
  expect(ipc).not.toHaveBeenCalled();
});
