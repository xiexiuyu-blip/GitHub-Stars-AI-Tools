import { useEffect, useLayoutEffect, useRef, useState } from 'react';
import { useWorkspace } from '@/providers/workspace-provider';
import { useAppSettings } from '@/providers/settings-provider';
import { Icon } from '@/components/ui/icon';
import { GitHubSettings } from './github-section';
import { AISettings } from './ai-section';
import { OrganizeSection } from './organize-section';
import { BackupSection } from './backup-section';
import { ConnectSection } from './connect-section';
import { GeneralAboutSection } from './general-about-section';

export type SettingsTab = 'github' | 'ai' | 'organize' | 'backup' | 'connect' | 'general';

const TABS: Array<{ key: SettingsTab; icon: string; label: string }> = [
  { key: 'github', icon: 'code', label: 'GitHub 账号与同步' },
  { key: 'ai', icon: 'smart_toy', label: 'AI 接口与模型' },
  { key: 'organize', icon: 'auto_awesome', label: '额度与自动整理' },
  { key: 'backup', icon: 'backup', label: '备份、恢复与导出' },
  { key: 'connect', icon: 'hub', label: 'MCP 与外部助手' },
  { key: 'general', icon: 'tune', label: '外观与关于' },
];

export function SettingsPage({ initialTab = 'github' }: { initialTab?: SettingsTab } = {}) {
  const workspace = useWorkspace();
  const settingsHook = useAppSettings();
  const [activeTab, setActiveTab] = useState<SettingsTab>(initialTab);
  useEffect(() => setActiveTab(initialTab), [initialTab]);

  const pageRef = useRef<HTMLDivElement>(null);
  // 外部入口首次挂载时也把焦点交给目的分类；纯鼠标点击切 tab 不滞留蓝框。
  const clickedTab = useRef(false);
  const previousTab = useRef<SettingsTab | null>(initialTab === 'github' ? activeTab : null);
  useLayoutEffect(() => {
    if (previousTab.current === activeTab) return;
    previousTab.current = activeTab;
    const page = pageRef.current;
    if (!page) return;
    page.scrollTop = 0;
    if (clickedTab.current) {
      clickedTab.current = false;
      return;
    }
    page.querySelector<HTMLButtonElement>('nav button[aria-current="page"]')?.focus({ preventScroll: true });
  }, [activeTab]);

  const activeTabLabel = TABS.find((tab) => tab.key === activeTab)?.label ?? '设置';

  return (
    <div ref={pageRef} className="settings-page flex h-full min-h-0 flex-col overflow-y-auto p-4 max-[899px]:pb-10 sm:p-5 lg:p-margin-page">
      <header className="mx-auto mb-5 flex w-full max-w-6xl items-baseline justify-between gap-4">
        <div>
          <h2 className="font-headline-md text-headline-md text-on-surface">设置</h2>
          <p className="font-body-md mt-1 text-sm text-on-surface-variant">{activeTabLabel}</p>
        </div>
      </header>

      <div className="mx-auto grid w-full max-w-6xl min-w-0 flex-1 gap-6 lg:grid-cols-[200px_minmax(0,1fr)] lg:items-start">
        <nav
          className="grid grid-cols-2 gap-1 rounded-xl border border-card-border bg-surface-container-lowest p-1.5 sm:grid-cols-3 lg:sticky lg:top-0 lg:grid-cols-1"
          aria-label="设置分类"
        >
          {TABS.map((tab) => (
            <button
              key={tab.key}
              type="button"
              onClick={(event) => {
                if (event.detail > 0) clickedTab.current = true;
                setActiveTab(tab.key);
              }}
              title={tab.label}
              aria-label={tab.label}
              aria-current={activeTab === tab.key ? 'page' : undefined}
              className={`flex min-h-10 min-w-0 items-center justify-center gap-1 rounded-lg px-1 py-2 lg:gap-2.5 lg:px-3 text-left transition-colors focus-visible:outline-2 focus-visible:outline-offset-1 focus-visible:outline-primary lg:justify-start ${
                activeTab === tab.key
                  ? 'bg-primary/15 font-semibold text-primary'
                  : 'font-medium text-on-surface-variant hover:bg-surface-container-low hover:text-on-surface'
              }`}
            >
              <Icon name={tab.icon} size={18} className="shrink-0" />
              <span className="font-body-md min-w-0 break-words text-xs lg:text-sm">{tab.label}</span>
            </button>
          ))}
        </nav>

        <div className="min-w-0 flex-1 space-y-6">
          {settingsHook.settingsError && (
            <div className="font-body-md rounded-lg border border-error/20 bg-error/10 px-4 py-3 text-sm text-error">
              {settingsHook.settingsError}
            </div>
          )}
          {activeTab === 'github' && (
            <GitHubSettings
              workspace={workspace}
              settingsHook={settingsHook}
              onOpenAiSettings={() => setActiveTab('ai')}
              onOpenOrganize={() => setActiveTab('organize')}
            />
          )}
          {activeTab === 'ai' && (
            <AISettings
              settingsHook={settingsHook}
              onOpenOrganize={() => setActiveTab('organize')}
            />
          )}
          {activeTab === 'organize' && (
            <OrganizeSection onOpenAiSettings={() => setActiveTab('ai')} />
          )}
          {activeTab === 'backup' && <BackupSection workspace={workspace} />}
          {activeTab === 'connect' && <ConnectSection connected={Boolean(workspace.authState.hasToken && workspace.authState.user)} />}
          {activeTab === 'general' && (
            <GeneralAboutSection
              settingsHook={settingsHook}
              workspace={workspace}
              onOpenBackup={() => setActiveTab('backup')}
            />
          )}
        </div>
      </div>
    </div>
  );
}
