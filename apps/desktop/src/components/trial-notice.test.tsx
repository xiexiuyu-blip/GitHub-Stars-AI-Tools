import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it, vi } from 'vitest';
import { TrialNoticeBody } from './trial-notice';

const base = { ready: true, supported: true, configured: true, auto: true, busy: false,
  currentVersion: '2.2.0-fox.9', lastCheckedAt: null, message: '', release: null, choice: null, prompt: false, badge: false };
const controls = { onCheck: vi.fn(), onAuto: vi.fn(), onLater: vi.fn(), onSkip: vi.fn() };
describe('REL-02 仅提醒', () => {
  it('未配置和已是最新不是同一状态，不提供安装操作', () => {
    const html = renderToStaticMarkup(<TrialNoticeBody state={{...base, configured:false}} {...controls}/>);
    expect(html).toContain('暂未配置更新来源');
    expect(html).toContain('检查新版');
    expect(html).toMatch(/<input[^>]*type="checkbox"[^>]*disabled/);
    expect(html).not.toMatch(/已是最新|立即安装|重启/);
  });
  it('显示中文纯文本、日期和私发方式，说明内的标记不会变成链接', () => {
    const release = {version:'2.2.0-fox.10', date:'2026-12-18', summary:'改进查找。<a href="https://example.invalid">外部文字</a>'};
    const html = renderToStaticMarkup(<TrialNoticeBody state={{...base,release}} {...controls}/>);
    for (const text of [release.version,release.date,'&lt;a','请通过原试用渠道获取新版','安装前请先备份资料','稍后提醒','跳过此版本','自动检查新版']) expect(html).toContain(text);
    expect(html).not.toMatch(/<a\s|立即安装/);
  });
});
