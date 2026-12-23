import { afterAll, describe, expect, it, vi } from 'vitest';
import { renderToStaticMarkup } from 'react-dom/server';
import type { ComponentProps } from 'react';
import { AppLayout } from '@/components/app-layout';
import { ToastProvider } from '@/components/kit';
import { InstallPanel } from '@/components/library/detail-panels';
import { AppIdentityDetails, GeneralAboutSection } from '@/pages/settings/general-about-section';
import { DEFAULT_SETTINGS } from '@/types-settings';
import type { AppIdentity } from '@/types';
import { aiKeyHelpText, aiKeySaveStatusText, keychainFailureText } from './ai-config';
import { CONNECT_SAVING_KEYCHAIN, GITHUB_TOKEN_SAVED_NOTE, GITHUB_TOKEN_WILL_SAVE_NOTE } from './automation-view';
import { describeUpdaterError } from './api';
import { buildCommunityPrompt, buildInstallPrompt, installTarget, workRules } from './codex-prompts';
import { COPY_FAILED_NOTICE } from './item-format';

vi.hoisted(() => vi.stubGlobal('navigator', { platform: 'Win32' }));
afterAll(() => vi.unstubAllGlobals());

const sample = { fullName: 'fixture/tool', form: 'app' };
const macOnly = /macOS|\bMac\b|\.dmg|\.pkg|应用程序|钥匙串|访达|⌘|\bbrew\b|\bsudo\b/i;
const noop = () => {};

describe('WIN-01 Windows 界面和实际交接文字', () => {
  it('GitHub 令牌与 AI 密钥指向 Windows 凭据管理器；不承诺 GitHub 验证从不发送令牌', () => {
    for (const text of [GITHUB_TOKEN_SAVED_NOTE, GITHUB_TOKEN_WILL_SAVE_NOTE, CONNECT_SAVING_KEYCHAIN,
      aiKeyHelpText({ hasSavedKey: false, provider: 'anthropic' }), aiKeyHelpText({ hasSavedKey: false, provider: 'openai-compatible' }),
      aiKeySaveStatusText('saving'), aiKeySaveStatusText('saved'), keychainFailureText('save'), keychainFailureText('read')]) {
      expect(text).toContain('凭据管理器');
      expect(text).not.toMatch(macOnly);
    }
    expect(GITHUB_TOKEN_WILL_SAVE_NOTE).not.toContain('不会上传到任何服务器');
    expect(keychainFailureText('read')).toMatch(/重试|重新填/);
  });

  it('安装、社区调查和工作约定不引向 Mac；Windows 安装仍受原有权限、账号和密钥约束', () => {
    const install = buildInstallPrompt(sample);
    expect(install).toContain('Windows');
    expect(installTarget('app', 'tool')).toMatch(/\.exe|\.msi/);
    expect(buildCommunityPrompt(sample)).toContain('Windows');
    expect([install, installTarget('cli', 'tool'), buildCommunityPrompt(sample), workRules()].join('\n')).not.toMatch(macOnly);
    expect(install).toContain('遇到这几种情况，先停下来问我');
    expect(install).toContain('不要读取也不要打印');
    expect(install).toContain('不要登录我的账号');
  });

  it('资料库第三方发布页只建议查看适用的 Windows 包，不声称每个项目都有安装包', () => {
    const detail = { ...sample, htmlUrl: 'https://github.com/fixture/tool' } as ComponentProps<typeof InstallPanel>['detail'];
    const html = renderToStaticMarkup(<InstallPanel detail={detail} readme={{ state: 'ready', readme: null }}
      steps={[]} howFallback="" hasDownload onCopyText={noop} onCopyPrompt={noop} />);
    expect(html).toContain('https://github.com/fixture/tool/releases/latest');
    expect(html).toContain('Windows');
    expect(html).not.toMatch(macOnly);
  });

  it('顶栏主键与辅助技术标签一致；复制失败、旧更新器写入失败不指导去 Mac 目录', () => {
    const html = renderToStaticMarkup(<AppLayout currentPage="today" user={null} onNavigate={noop}
      isSyncing={false} isFetchingReadmes={false} onSyncStars={noop} onFetchReadmes={noop} onOpenToolbox={noop}
      syncSummary={null} syncedAt={null} taskProgress={null} onRetryTask={null} retryTaskLabel={null}
      isRetryingTask={false} statusMessage={null} errorMessage={null} notificationOpenSignal={0} onOpenCommandPalette={noop}>
      测试</AppLayout>);
    expect(html).toContain('Ctrl+K');
    expect(html).toContain('aria-keyshortcuts="Control+K"');
    expect(COPY_FAILED_NOTICE).toContain('Ctrl+C');
    expect(describeUpdaterError('Access denied')).not.toMatch(macOnly);
  });

  it('关于页显示资源管理器与对应按键，不假装已经读到本机目录', () => {
    type Props = ComponentProps<typeof GeneralAboutSection>;
    const settingsHook = { settings: DEFAULT_SETTINGS } as Props['settingsHook'];
    const html = renderToStaticMarkup(<ToastProvider><GeneralAboutSection workspace={{} as Props['workspace']}
      settingsHook={settingsHook} onOpenBackup={noop} /></ToastProvider>);
    expect(html).toContain('资源管理器');
    expect(html).toContain('Ctrl+K');
    expect(html).not.toMatch(macOnly);
    expect(html).toMatch(/<button[^>]*disabled[^>]*>[^<]*在文件资源管理器中打开/);
  });

  it('安装文件和命名原样取自 Rust 身份；中文、空格和反斜杠不被拼写或改写', () => {
    const identity: AppIdentity = {
      displayName: '验证应用', bundleIdentifier: 'fixture.app', appBundleName: '验证 应用.exe',
      dmgFilePattern: 'fixture_<版本>_x64-setup.exe', dataDir: 'C:\\夹具 空间', configDir: 'C:\\夹具 空间\\配置',
      databaseFile: 'db.sqlite', databasePath: 'C:\\夹具 空间\\db.sqlite', settingsFile: 'prefs.json',
      settingsPath: 'C:\\夹具 空间\\prefs.json', credentialService: 'fixture-service', annotationGistFile: 'marks.json',
      updateEndpoint: 'fixture', repositoryUrl: 'https://example.invalid/project',
    };
    const html = renderToStaticMarkup(<AppIdentityDetails identity={identity} errorMessage={null} />);
    expect(html).toContain('验证 应用.exe');
    expect(html).toContain('fixture_&lt;版本&gt;_x64-setup.exe');
    expect(html).toContain(identity.databasePath);
    expect(html).toContain('凭据管理器中的名称');
    expect(html).toContain(identity.credentialService);
    expect(html).not.toMatch(/App Bundle|Bundle ID|钥匙串|\.dmg|访达/);
  });
});
