import { describe, expect, it } from 'vitest';
import { renderToStaticMarkup } from 'react-dom/server';
import { ToastProvider } from '@/components/kit';
import { ConnectSection, mcpSetupView } from './connect-section';

const setup = {
  node: 'C:\\测试 夹具\\Node.js\\node.exe',
  script: 'C:\\测试 夹具\\应用资源\\fox-stars-lab-mcp-server.mjs',
  hasSearchToken: true,
};
const api = { enabled: true, listening: true };

describe('WIN-01 可选只读 MCP', () => {
  it('首次渲染仍在检测，不谎报未装 Node 或本地接口已关闭', () => {
    const html = renderToStaticMarkup(<ToastProvider><ConnectSection /></ToastProvider>);
    expect(html).toContain('检测中');
    expect(html).not.toMatch(/未找到 Node|现在：已关闭/);
    expect(html).toMatch(/<button[^>]*disabled[^>]*>[^<]*复制只读配置/);
  });

  it('Windows 完整路径通过 JSON 往返；不是命令行，不加引号，不附加已存口令', () => {
    const view = mcpSetupView(setup, api, false, 'windows');
    expect(JSON.parse(view.config!)).toEqual({ mcpServers: { stars: {
      command: setup.node, args: [setup.script], env: {
        FSL_MCP_API_URL: 'http://127.0.0.1:39217', FSL_MCP_READ_TOKEN: '',
      },
    } } });
  });

  it.each([
    ['检测中', setup, api, true, /检测中/],
    ['宿主检测失败', null, api, false, /重新检测/],
    ['接口读取失败', setup, null, false, /重新检测/],
    ['缺 Node', { ...setup, node: null }, api, false, /node\.exe/],
    ['缺脚本', { ...setup, script: null }, api, false, /重新安装/],
    ['接口关闭', setup, { ...api, enabled: false }, false, /开启/],
    ['没有监听', setup, { ...api, listening: false }, false, /监听/],
    ['缺只读口令', { ...setup, hasSearchToken: false }, api, false, /只读检索口令/],
  ] as const)('%s 不产生半份配置，并给出下一步', (_, data, status, busy, expected) => {
    const view = mcpSetupView(data, status, busy, 'windows');
    expect(view.config).toBeNull();
    expect(view.hint).toMatch(expected);
    expect(view.hint).not.toMatch(/Homebrew|钥匙串|访达|[.]app\//);
  });
});
