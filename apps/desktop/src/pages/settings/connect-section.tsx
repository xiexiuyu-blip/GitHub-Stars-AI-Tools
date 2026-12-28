import { useCallback, useEffect, useRef, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { Button, useToast } from '@/components/kit';
import { Icon } from '@/components/ui/icon';
import { desktop, type DesktopPlatform } from '@/lib/desktop-platform';
import { errorText, Section, TokenRow } from './shared';

type ApiStatus = { enabled: boolean; host: string; port: number; listening: boolean; hasToken: boolean };

type McpSetup = { node: string | null; script: string | null; hasSearchToken: boolean };

export function mcpSetupView(
  setup: McpSetup | null, api: Pick<ApiStatus, 'enabled' | 'listening'> | null, checking: boolean,
  platform: DesktopPlatform = desktop.platform,
): { hint: string; config: string | null } {
  const unavailable = (hint: string) => ({ hint, config: null });
  if (checking) return unavailable('检测中…');
  if (!setup || !api) return unavailable('没能读取接入状态。请点「重新检测」。');
  if (!setup.node?.trim()) {
    return unavailable(platform === 'windows'
      ? '未在标准安装位置找到 node.exe。需要接入助手时，请安装 Windows 版 Node.js 20 或更高版本，再点「重新检测」。'
      : '未找到 Node.js。需要接入助手时，请安装 Node.js 20 或更高版本，再点「重新检测」。');
  }
  if (!setup.script?.trim()) return unavailable('找不到随包脚本，请重新安装完整应用。');
  if (!api.enabled) return unavailable('请先开启上方的本地接口。');
  if (!api.listening) return unavailable('本地接口还没开始监听。请点「重新检测」，仍未监听时关闭后再开启。');
  if (!setup.hasSearchToken) return unavailable('请先复制上方的只读检索口令。');
  // 绝对路径来自宿主。交给 JSON 编码反斜杠，不拼命令行，也不读取口令。
  return {
    hint: '把配置粘到信任的本机助手中，再自行填入只读检索口令。',
    config: JSON.stringify({ mcpServers: { stars: {
      command: setup.node, args: [setup.script],
      env: { FSL_MCP_API_URL: 'http://127.0.0.1:39217', FSL_MCP_READ_TOKEN: '' },
    } } }, null, 2),
  };
}

export function ConnectSection({connected}: {connected?: boolean} = {}) {
  const toast = useToast();
  const [setup, setSetup] = useState<McpSetup | null>(null);
  const [api, setApi] = useState<ApiStatus | null>(null);
  const [checking, setChecking] = useState(true);
  const [changingApi, setChangingApi] = useState(false);
  const [notice, setNotice] = useState('');
  const revision = useRef(0);

  function say(title: string, tone: 'success' | 'error' = 'success') {
    toast.show({ title, tone });
  }

  const loadStatus = useCallback(async (probe = false) => {
    const id = ++revision.current;
    setChecking(true);
    setNotice('');
    let message = '';
    if (probe) {
      try {
        await invoke('check_local_search');
        message = '本机只读检索正常。助手里若仍提示未授权，请更新只读口令。';
      } catch (e) {
        const text = e instanceof Error ? e.message : String(e);
        message = text.includes('未启动') ? '本机服务未启动，请先开启本地接口。'
          : text.includes('只读检索口令') ? '只读检索口令缺失或已失效，请重新复制口令，并更新助手配置。'
          : '只读检索暂不可用，请重新检测本地接口和资料库。';
      }
    }
    const [nextSetup, nextApi] = await Promise.all([
      invoke<McpSetup>('mcp_setup_status').catch(() => null),
      invoke<ApiStatus>('get_local_api_status').catch(() => null),
    ]);
    if (id !== revision.current) return;
    setNotice(message);
    setSetup(nextSetup);
    setApi(nextApi);
    setChecking(false);
  }, []);

  useEffect(() => {
    void loadStatus();
    return () => { revision.current++; };
  }, [loadStatus]);

  async function toggleApi() {
    if (!api || checking || changingApi) return;
    setNotice('');
    setChangingApi(true);
    try {
      setApi(await invoke<ApiStatus>('set_local_api_enabled', { enabled: !api.enabled }));
    } catch (reason) {
      const text = reason instanceof Error ? reason.message : String(reason);
      setNotice(text.includes('端口') ? '本机服务未能启动，请检查端口后重试。' : '设置未保存，仍使用之前的配置。');
    } finally {
      setChangingApi(false);
    }
  }

  const { config, hint } = mcpSetupView(setup, api, checking || changingApi);
  const apiLabel = checking ? '检测中…' : !api ? '状态读取失败，请重新检测' : api.enabled ? api.listening ? '已开启' : '本机服务未能启动，请检查端口后重试' : '已关闭';

  return (
    <div className="space-y-6">
      <Section
        icon="hub"
        hue={268}
        title="本地接口与外部工具接入"
        hint="默认关闭，需要让本机其他程序（例如本机脚本或 AI 助手）连进来时再开启。"
        actions={
          <Button disabled={!api || checking} loading={changingApi} onClick={() => void toggleApi()}>
            {api?.enabled ? '关闭' : '开启'}
          </Button>
        }
      >
        <p className="m-0 text-sm text-on-surface-variant">
          现在：{apiLabel}。开启后，只在本机地址（127.0.0.1:39217）接收请求，局域网或外网访问不到。
        </p>
        {notice && <p className="mt-2 text-sm" role="status">{notice}</p>}
        {api?.enabled && api.listening ? (
          <div className="mt-3 flex flex-col gap-2.5">
            <TokenRow
              title="收集专用口令（用于本机工具）"
              hint="复制后粘到外部工具的设置里。它只能往「收集」里放链接，看不到你的资料库。"
              onCopy={() => void invoke<string>('get_local_api_capture_token').then((token) => navigator.clipboard.writeText(token)).then(() => say('收集专用口令已复制')).catch((reason: unknown) => say(errorText(reason), 'error'))}
              onReset={() => void invoke<string>('rotate_local_api_capture_token').then(() => say('收集专用口令已重置，旧的立刻失效，请把新的粘回对应工具')).catch((reason: unknown) => say(errorText(reason), 'error'))}
            />
            <TokenRow
              title="只读检索口令（用于外部 AI 助手查库）"
              hint="复制后填到只读 MCP 配置（FSL_MCP_READ_TOKEN）。它只能按关键词查资料库标题和中文说明，不能写入，也看不到私密备注。"
              onCopy={() => void invoke<string>('get_local_api_search_token').then((token) => navigator.clipboard.writeText(token)).then(() => {loadStatus(); say('只读检索口令已复制');}).catch((reason: unknown) => say(errorText(reason), 'error'))}
              onReset={() => void invoke<string>('rotate_local_api_search_token').then(() => {loadStatus(); say('只读检索口令已重置，旧的立刻失效，请把新的填回 AI 助手配置');}).catch((reason: unknown) => say(errorText(reason), 'error'))}
            />
            <details className="group">
              <summary className="flex cursor-pointer list-none items-center gap-1 text-xs text-on-surface-variant [&::-webkit-details-marker]:hidden">
                <Icon name="chevron_right" size={16} className="transition-transform group-open:rotate-90" />
                高级：能读你资料库的完整令牌
              </summary>
              <div className="mt-2">
                <TokenRow
                  title="完整令牌"
                  hint="这串口令能读你的资料库。只填进你信得过的本机程序，不要发给别人，也不要贴到网页或聊天里。程序怎么填，按它自己的说明来。"
                  onCopy={() => void invoke<string>('get_local_api_token').then((token) => navigator.clipboard.writeText(token)).then(() => say('完整令牌已复制')).catch((reason: unknown) => say(errorText(reason), 'error'))}
                  onReset={() => void invoke<string>('rotate_local_api_token').then(() => { say('完整令牌已重置，旧的立即失效'); loadStatus(); }).catch((reason: unknown) => say(errorText(reason), 'error'))}
                />
              </div>
            </details>
          </div>
        ) : null}
      </Section>

      <Section
        icon="extension"
        hue={210}
        title="AI 助手只读接入（MCP）"
        hint={(connected ? "外部助手可以查当前已连接账号的资料库。只存在本机收集箱的内容、试用笔记和个人标签不在检索范围内。" : "还没连接 GitHub，暂时查不到资料库。") + "仅接入外部助手时需要 Node.js。平时使用无需安装。"}
      >
        <p className="mb-2 text-sm" role="status">{hint}</p>
        <div className="flex flex-wrap items-center gap-2">
          <Button variant="text" disabled={checking || changingApi} onClick={() => void loadStatus()}>重新检测</Button>
          <Button disabled={checking || changingApi} onClick={() => void loadStatus(true)}>只读自检</Button>
          <Button disabled={!config} onClick={async () => {
            if (!config) return;
            try {
              await navigator.clipboard.writeText(config);
              say('配置已复制，口令留空');
            } catch {
              say('未能复制，请重试', 'error');
            }
          }}>复制只读配置</Button>
        </div>
      </Section>
    </div>
  );
}
