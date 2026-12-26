import { describe, expect, it } from 'vitest';
import { renderToStaticMarkup } from 'react-dom/server';
import { ReadmeRenderer, resolveReadmeAssetUrl } from './readme-renderer';

describe('B-57 ReadmeRenderer 相对链接与协议安全', () => {
  it('未传 reading document 时按 HEAD 解析根目录与子目录相对链接，且阻止越界与非法协议', () => {
    expect(resolveReadmeAssetUrl('docs/install.md', 'fox/demo', '', 'HEAD')).toBe(
      'https://github.com/fox/demo/blob/HEAD/docs/install.md',
    );
    expect(resolveReadmeAssetUrl('./guide.md', 'fox/demo', 'docs', 'HEAD')).toBe(
      'https://github.com/fox/demo/blob/HEAD/docs/guide.md',
    );
    expect(resolveReadmeAssetUrl('../CHANGELOG.md', 'fox/demo', 'docs', 'HEAD')).toBe(
      'https://github.com/fox/demo/blob/HEAD/CHANGELOG.md',
    );
    expect(resolveReadmeAssetUrl('../../../etc/passwd', 'fox/demo', 'docs/sub', 'HEAD')).toBe(
      'https://github.com/fox/demo/blob/HEAD/etc/passwd',
    );
    expect(resolveReadmeAssetUrl('#install-step', 'fox/demo', 'docs', 'HEAD')).toBe('#install-step');
    expect(resolveReadmeAssetUrl('https://example.com/a', 'fox/demo', 'docs', 'HEAD')).toBe('https://example.com/a');
    expect(resolveReadmeAssetUrl('docs/a.md', '', '', 'HEAD')).toBeUndefined();
    for (const bad of ['javascript:alert(1)', 'data:text/html,hi', 'vbscript:msgbox(1)', 'file:///etc/passwd']) {
      expect(resolveReadmeAssetUrl(bad, 'fox/demo', 'docs', 'HEAD'), bad).toBeUndefined();
    }
  });

  it('无 document 的 ReadmePanel 渲染结果将相对链接输出为可点击 <a>，禁用协议退回 <span>', () => {
    const html = renderToStaticMarkup(
      <ReadmeRenderer
        markdown={[
          '[安装说明](docs/install.md)',
          '[当前指南](./guide.md)',
          '[上级日志](../CHANGELOG.md)',
          '[页内锚点](#quick-start)',
          '[危险脚本](javascript:alert(1))',
          '[外链文档](https://example.com/doc)',
          '## Quick Start',
        ].join('\n\n')}
        repositoryFullName="fox/demo"
        sourcePath="docs/README.md"
      />,
    );
    expect(html).toContain('href="https://github.com/fox/demo/blob/HEAD/docs/docs/install.md"');
    expect(html).toContain('href="https://github.com/fox/demo/blob/HEAD/docs/guide.md"');
    expect(html).toContain('href="https://github.com/fox/demo/blob/HEAD/CHANGELOG.md"');
    expect(html).toContain('href="#quick-start"');
    expect(html).toContain('href="https://example.com/doc"');
    expect(html).not.toContain('javascript:');
    expect(html).toContain('<span>危险脚本</span>');
  });
});
