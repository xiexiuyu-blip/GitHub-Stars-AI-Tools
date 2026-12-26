import { LocalClearBoundary } from '@/providers/local-clear-boundary';
import { ClearLocalDialog } from '@/pages/settings/clear-local-dialog';
import { useCaptureDraft } from '@/hooks/use-capture-draft';
import { lazy, Suspense, useEffect, useRef, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { TrialNoticeProvider, useTrialNotice } from '@/providers/trial-notice-provider';
import { TrialNoticeToast } from '@/components/trial-notice';
import { TrialDraftProvider } from '@/components/library/trial-drafts';
import { ReadingProvider } from '@/features/reading/provider';
import { getAiConfigMessage as readingConfig } from '@/lib/ai-config';
import { AppLayout } from '@/components/app-layout';
import { CommandPalette } from '@/components/command-palette';
import { SubTabs } from '@/components/sub-tabs';
import { subTabsFor } from '@/lib/nav';
import { useInboxSession } from '@/hooks/use-inbox-session';
import { useLibraryNavigation } from '@/hooks/use-library-navigation';
import { WelcomeFlow } from '@/components/welcome-flow';
import { WorkspaceProvider, useWorkspace } from '@/providers/workspace-provider';
import { SettingsProvider, useAppSettings } from '@/providers/settings-provider';
import { getAiConfigMessage, shouldFlushAiApiKey } from '@/lib/ai-config';
import type { SettingsTab } from '@/pages/settings';
import type { AppPage } from '@/types';

const SettingsPage = lazy(() => import('@/pages/settings').then((module) => ({ default: module.SettingsPage })));
const TodayPage = lazy(() => import('@/pages/v2/today').then((module) => ({ default: module.TodayPage })));
const V2LibraryPage = lazy(() => import('@/pages/v2/library').then((module) => ({ default: module.LibraryPage })));
const CapturePage = lazy(() => import('@/pages/v2/capture').then((module) => ({ default: module.CapturePage })));
const SolvePage = lazy(() => import('@/pages/v2/solve').then((module) => ({ default: module.SolvePage })));
const DiscoverPage = lazy(() => import('@/pages/v2/discover').then((module) => ({ default: module.DiscoverPage })));

function AppContent() {
  const workspace = useWorkspace();
  const settingsHook = useAppSettings();
  const trialNotice = useTrialNotice();
  const [currentPage, setCurrentPage] = useState<AppPage>('today');
  const [settingsTab, setSettingsTab] = useState<SettingsTab>('github');
  const [clearVisit, setClearVisit] = useState(0);
  const [commandPaletteOpen, setCommandPaletteOpen] = useState(false);
  const { revision, drafts, question: solveQuestion, setQuestion: setSolveQuestion } = workspace.solveSession;
  const [visited,visit]=useState(false);
  useEffect(()=>{if(currentPage==='discover')visit(true)},[currentPage]);
  const [discoverScenario, setDiscoverScenario] = useState<string | null>(null);
  const captureEditor = useCaptureDraft();
  function openLocal(id: string) {
    captureEditor.inspect({id,kind:'local'});
    setCurrentPage('capture');
  }
  const [fromPreview,markPreview] = useState(false);
  const connectedUser = workspace.authState.hasToken ? workspace.authState.user : null;
  const inboxSession = useInboxSession(revision, connectedUser?.id);
  const library = useLibraryNavigation(revision, connectedUser?.id, currentPage === 'library', () => setCurrentPage('library'), () => setCurrentPage('capture'));
  useEffect(() => {
    if (currentPage !== 'settings') setSettingsTab('github');
  }, [currentPage]);
  const [showWelcome, setShowWelcome] = useState(false);
  const [hasDismissedWelcome, setHasDismissedWelcome] = useState(false);
  const isWelcomeDecisionPending = settingsHook.isLoading || workspace.isLoadingAuth;
  const shouldShowWelcome = showWelcome || (
    !isWelcomeDecisionPending &&
    !hasDismissedWelcome &&
    !workspace.authState.user &&
    settingsHook.settings.general.showWelcomeOnStartup
  );
  const hasTriggeredAutoSyncRef = useRef(false);
  const autoSyncAccountIdRef = useRef<string | null>(null);
  const isSyncingStarsRef = useRef(false);

  useEffect(() => {
    isSyncingStarsRef.current = workspace.isSyncingStars;
  }, [workspace.isSyncingStars]);

  useEffect(() => {
    function handleExternalLinkClick(event: MouseEvent) {
      if (
        event.defaultPrevented ||
        event.button !== 0 ||
        event.metaKey ||
        event.ctrlKey ||
        event.shiftKey ||
        event.altKey
      ) {
        return;
      }

      const target = event.target;
      if (!(target instanceof Element)) {
        return;
      }

      const anchor = target.closest<HTMLAnchorElement>('a[href]');
      if (!anchor || anchor.hasAttribute('download')) {
        return;
      }

      const rawHref = anchor.getAttribute('href')?.trim() ?? '';
      const url = anchor.href;
      if (rawHref.startsWith('#') || isSameDocumentHashLink(url)) {
        return;
      }

      if (!/^https?:\/\//i.test(url)) {
        return;
      }

      event.preventDefault();
      void invoke('open_external_url', { url }).catch(() => {
        window.open(url, '_blank', 'noopener,noreferrer');
      });
    }

    document.addEventListener('click', handleExternalLinkClick);
    return () => document.removeEventListener('click', handleExternalLinkClick);
  }, []);

  // 检查是否需要显示欢迎流程
  useEffect(() => {
    if (isWelcomeDecisionPending || showWelcome || hasDismissedWelcome) {
      return;
    }

    if (!workspace.authState.user && settingsHook.settings.general.showWelcomeOnStartup) {
      setShowWelcome(true);
    }
  }, [isWelcomeDecisionPending, showWelcome, hasDismissedWelcome, workspace.authState.user, settingsHook.settings.general.showWelcomeOnStartup]);

  useEffect(() => {
    const accountId = workspace.authState.user ? String(workspace.authState.user.id) : null;
    if (autoSyncAccountIdRef.current !== accountId) {
      autoSyncAccountIdRef.current = accountId;
      hasTriggeredAutoSyncRef.current = false;
    }

    if (
      settingsHook.isLoading ||
      workspace.isLoadingAuth ||
      shouldShowWelcome ||
      !settingsHook.settings.sync.enableAutoSync ||
      !accountId
    ) {
      return;
    }

    const runAutoSync = () => {
      if (isSyncingStarsRef.current) {
        return;
      }

      void workspace.handleSyncStars();
    };

    if (!hasTriggeredAutoSyncRef.current) {
      hasTriggeredAutoSyncRef.current = true;
      runAutoSync();
    }

    const intervalMinutes = normalizeAutoSyncInterval(settingsHook.settings.sync.autoSyncInterval);
    const timer = window.setInterval(runAutoSync, intervalMinutes * 60_000);

    return () => window.clearInterval(timer);
  }, [
    settingsHook.isLoading,
    settingsHook.settings.sync.enableAutoSync,
    settingsHook.settings.sync.autoSyncInterval,
    workspace.isLoadingAuth,
    workspace.authState.user?.id,
    shouldShowWelcome,
  ]);

  async function handleWelcomeComplete() {
    await settingsHook.updateGeneral({ showWelcomeOnStartup: false });
    setHasDismissedWelcome(true);
    setShowWelcome(false);
  }

  async function handleWelcomeConnect(token: string) {
    return workspace.connectWithToken(token);
  }

  function handleOpenAiSettings() {
    setSettingsTab('ai');
    setCurrentPage('settings');
  }

  function handleOpenOrganize() {
    setSettingsTab('organize');
    setCurrentPage('settings');
  }

  const failedTaskRetry = getFailedTaskRetry({
    taskId: workspace.taskProgress?.status === 'failed' || workspace.taskProgress?.status === 'partial'
      ? workspace.taskProgress.taskId
      : null,
    workspace,
    aiSettings: settingsHook.settings.ai,
    flushAIKey: settingsHook.flushAIKey,
    openSettings: () => setCurrentPage('settings'),
    openOrganize: handleOpenOrganize,
  });

  if (settingsHook.isLoading) {
    return (
      <div className="flex h-full items-center justify-center bg-background text-sm text-muted-foreground">
        正在加载本地配置…
      </div>
    );
  }

  if (workspace.isLoadingAuth) {
    return (
      <div className="flex h-full items-center justify-center bg-background text-sm text-muted-foreground">
        正在检查 GitHub 连接…
      </div>
    );
  }

  if (shouldShowWelcome) {
    return (
      <WelcomeFlow
        onCapture={() => setCurrentPage('capture')}
        onComplete={handleWelcomeComplete}
        onConnectGitHub={handleWelcomeConnect}
        onSyncStars={() => workspace.handleSyncStars({ throwOnError: true })}
        onFetchReadmes={async () => {
          const summary = await workspace.handleFetchReadmes({
            onlyMissing: true,
            throwOnFailure: true,
          });
          if (!summary) {
            throw new Error('项目说明没读出来。你的资料都还在。');
          }
        }}
        taskProgress={workspace.taskProgress}
      />
    );
  }

  function renderTodayPage() {
    return (
      <TodayPage disconnected={!connectedUser}
        key={revision}
        drafts={drafts}
        starsRevision={workspace.starsRevision}
        reading={library.reading}
        onOpenLibrary={library.openPreset}
        onOpenCapture={() => setCurrentPage('capture')}
        onOpenSolve={() => setCurrentPage('solve')}
        onOpenToolbox={handleOpenOrganize}
        onOpenAiSettings={handleOpenAiSettings}
      />
    );
  }

  function renderCurrentPage() {
    switch (currentPage) {
      case 'today':
        return renderTodayPage();
      case 'capture':
        return null;
      case 'library':
        return (
          <V2LibraryPage
            accountId={workspace.authState.user ? String(workspace.authState.user.id) : null}
            onOpenLocal={openLocal}
            key={library.key + String(workspace.authState.hasToken)}
            drafts={drafts}
            starsRevision={workspace.starsRevision}
            entry={library.entry}
            reading={library.reading}
            onReturn={library.returnToInbox ?? library.returnToList}
            returnLabel={library.viewingInbox ? (fromPreview ? '返回收集预览' : '返回收集箱') : undefined}
            onOpenSolve={(query) => {
              setSolveQuestion(query);
              setCurrentPage('solve');
            }}
            onOpenToolbox={handleOpenOrganize}
            onOpenAiSettings={handleOpenAiSettings}
          />
        );
      case 'solve':
        return (
          <SolvePage
            key={revision}
            drafts={drafts}
            reading={library.reading}
            providerConfigured={getAiConfigMessage(settingsHook.settings.ai) === null}
            initialQuestion={solveQuestion}
            onInitialQuestionConsumed={() => setSolveQuestion('')}
            onOpenDiscover={(scenarioId) => { setDiscoverScenario(scenarioId ?? null); setCurrentPage('discover'); }}
            onOpenToolbox={handleOpenOrganize}
            onOpenAiSettings={handleOpenAiSettings}
          />
        );
      case 'discover':
        return null;
      case 'settings':
        return <div className="contents" key={`${trialNotice?.visit}-${clearVisit}`}><SettingsPage initialTab={settingsTab} /></div>;
      default:
        return renderTodayPage();
    }
  }

  function renderPage() {
    const page = renderCurrentPage();
    // 二级页签的名字以 lib/nav.ts 为准，这里不再改名
    const tabs = subTabsFor(currentPage);
    if (!tabs) {
      return page;
    }
    return (
      <div className="app-subtabs-frame">
        <div className="app-subtabs-bar">
          <SubTabs tabs={tabs} active={currentPage} onSelect={setCurrentPage} />
        </div>
        <div className="app-subtabs-page">{page}</div>
      </div>
    );
  }

  return (
    <>
      {workspace.clearDialogOpen && <ClearLocalDialog navigate={tab => {
        setClearVisit(visit => visit + 1);
        setSettingsTab(tab);
        setCurrentPage('settings');
      }} />}
      <TrialDraftProvider revision={revision} account={workspace.authState.user?.id} connected={workspace.authState.hasToken}>
      <ReadingProvider onOpenLocal={openLocal} account={inboxSession.accountId} page={currentPage} configured={!readingConfig(settingsHook.settings.ai)}
        settings={ai=>ai?handleOpenAiSettings():handleOpenOrganize()}>
      <AppLayout
        currentPage={currentPage}
        onNavigate={setCurrentPage}
        user={workspace.authState.user}
        onSyncStars={workspace.handleSyncStars}
        isSyncing={workspace.isSyncingStars}
        onFetchReadmes={() => void workspace.handleFetchReadmes({ onlyMissing: true })}
        isFetchingReadmes={workspace.isFetchingReadmes}
        onOpenToolbox={handleOpenOrganize}
        syncSummary={workspace.syncSummary}
        syncedAt={workspace.lastSyncedAt}
        taskProgress={workspace.clearDialogOpen && workspace.taskProgress?.taskId === 'clear-local-data'
          ? null : workspace.taskProgress}
        onRetryTask={failedTaskRetry?.onRetry ?? null}
        retryTaskLabel={failedTaskRetry?.label ?? null}
        isRetryingTask={failedTaskRetry?.isRetrying ?? false}
        statusMessage={workspace.authMessage}
        errorMessage={workspace.error ?? settingsHook.settingsError}
        onDismissStatus={() => workspace.setAuthMessage(null)}
        onDismissError={workspace.error != null ? () => workspace.setError(null) : settingsHook.dismissSettingsError}
        onDismissTask={() => workspace.setTaskProgress(null)}
        updateBadge={trialNotice?.state.badge}
        updateNotice={<TrialNoticeToast onView={() => { setSettingsTab('general'); setCurrentPage('settings'); }} />}
        hideReadBarSettingsLink={currentPage === 'settings' && settingsTab === 'organize'}
        notificationOpenSignal={0}
        onOpenCommandPalette={() => setCommandPaletteOpen(true)}
      >
        {(currentPage==='discover'||visited)&&<div className="h-full min-h-0" hidden={currentPage!=='discover'}>
         <Suspense fallback={<PageLoadingFallback />}>
          <DiscoverPage account={inboxSession.accountId} active={currentPage==='discover'} key={revision+'-'+inboxSession.accountId}
           initialScenarioId={discoverScenario} onOpenCapture={(id?: string)=>id ? openLocal(id) : setCurrentPage('capture')} onLibrary={library.search}/>
         </Suspense>
        </div>}
        {(currentPage === 'capture' || library.viewingInbox) && (
          <div className="h-full min-h-0" hidden={currentPage !== 'capture'}>
            <Suspense fallback={<PageLoadingFallback />}>
              <CapturePage editor={captureEditor} key={revision} session={inboxSession} accountLogin={workspace.authState.user?.login}
                viewingLibrary={library.viewingInbox}
                onPreviewRepository={id=>{markPreview(true);library.openInboxRepository(id);}}
                onOpenRepository={(id,item)=>{markPreview(false);library.openInboxRepository(id,item);}} />
            </Suspense>
          </div>
        )}
        <Suspense fallback={<PageLoadingFallback />}>
          {renderPage()}
        </Suspense>
      </AppLayout>
      </ReadingProvider>
      </TrialDraftProvider>
      <CommandPalette
        key={revision}
        onCollect={body=>{captureEditor.paste(body);setCurrentPage('capture');}}
        open={commandPaletteOpen}
        onClose={() => setCommandPaletteOpen(false)}
        onOpenSolve={(query) => {
          setSolveQuestion(query || solveQuestion);
          setCurrentPage('solve');
        }}
        onOpenLibrary={library.search}
        onSync={() => void workspace.handleSyncStars()}
      />
    </>
  );
}

function PageLoadingFallback() {
  return (
    <div className="flex h-full min-h-[320px] items-center justify-center bg-background text-sm text-muted-foreground">
      正在加载页面…
    </div>
  );
}

function normalizeAutoSyncInterval(value: number) {
  if (!Number.isFinite(value)) {
    return 30;
  }

  return Math.min(Math.max(Math.trunc(value), 5), 1440);
}

function isSameDocumentHashLink(url: string) {
  try {
    const targetUrl = new URL(url);
    const currentUrl = new URL(window.location.href);
    return (
      targetUrl.origin === currentUrl.origin &&
      targetUrl.pathname === currentUrl.pathname &&
      targetUrl.search === currentUrl.search &&
      targetUrl.hash.length > 0
    );
  } catch {
    return false;
  }
}

type WorkspaceController = ReturnType<typeof useWorkspace>;
type AiSettings = ReturnType<typeof useAppSettings>['settings']['ai'];

function getFailedTaskRetry(options: {
  taskId: string | null;
  workspace: WorkspaceController;
  aiSettings: AiSettings;
  flushAIKey: (apiKey?: string) => Promise<void>;
  openSettings: () => void;
  openOrganize: () => void;
}): { label: string; isRetrying: boolean; onRetry: () => void } | null {
  switch (options.taskId) {
    case 'connect-github':
      return {
        label: '重新输入令牌',
        isRetrying: options.workspace.isSavingToken,
        onRetry: options.openSettings,
      };
    case 'clear-local-data':
      return {
        label: '重试清空本机数据',
        isRetrying: false,
        onRetry: () => options.workspace.setClearDialogOpen(true),
      };
    case 'sync-stars':
      return {
        label: '重试同步',
        isRetrying: options.workspace.isSyncingStars,
        onRetry: () => void options.workspace.handleSyncStars(),
      };
    case 'fetch-readmes': {
      const failedReadmeRepositoryIds = getFailureRepositoryIds(options.workspace.readmeSummary?.failures);
      return {
        label: failedReadmeRepositoryIds.length > 0 ? '重试没读到的项目说明' : '重试项目说明',
        isRetrying: options.workspace.isFetchingReadmes,
        onRetry: () => {
          void options.workspace.handleFetchReadmes({
            onlyMissing: true,
            repositoryIds: failedReadmeRepositoryIds.length > 0 ? failedReadmeRepositoryIds : undefined,
          }).catch(() => undefined);
        },
      };
    }
    case 'fetch-repository-readme':
      if (!options.workspace.authState.user || !options.workspace.taskProgress?.repositoryName) {
        return null;
      }
      return {
        label: '重试当前项目说明',
        isRetrying: options.workspace.isFetchingRepositoryReadme,
        onRetry: () => void options.workspace.handleFetchRepositoryReadme().catch(() => undefined),
      };
    case 'generate-ai-document':
    case 'batch-generate-ai-documents':
      return { label: '去自动整理', isRetrying: false, onRetry: options.openOrganize };
    case 'ai-search':
      return {
        label: '重试搜索',
        isRetrying: options.workspace.isRetryingAiSearch,
        onRetry: () => void options.workspace.retryLastAiSearch().catch(() => undefined),
      };
    case 'recommend-github-repositories':
      if (options.workspace.lastGithubRecommendationRepositoryIds.length === 0) {
        return null;
      }
      return {
        label: '重试相似发现',
        isRetrying: options.workspace.isFindingSimilarRepositories,
        onRetry: () => {
          void (async () => {
            if (shouldFlushAiApiKey(options.aiSettings)) {
              await options.flushAIKey(options.aiSettings.apiKey);
            }
            await options.workspace.handleFindSimilarRepositories(options.aiSettings, options.workspace.lastGithubRecommendationRepositoryIds);
          })().catch(() => undefined);
        },
      };
    case 'star-github-recommendation-candidate':
      if (!options.workspace.lastStarRecommendationCandidateFullName) {
        return null;
      }
      return {
        label: '重试收藏',
        isRetrying: options.workspace.isStarringRecommendationCandidate,
        onRetry: () => {
          void options.workspace
            .handleStarRecommendationCandidate(options.workspace.lastStarRecommendationCandidateFullName!)
            .catch(() => undefined);
        },
      };
    case 'export-annotation-gist':
      return {
        label: '重试上传备份',
        isRetrying: options.workspace.isExportingAnnotations,
        onRetry: () => void options.workspace.handleExportAnnotations(),
      };
    case 'import-annotation-gist':
      return {
        label: '重试导入备份',
        isRetrying: options.workspace.isImportingAnnotations,
        onRetry: () => void options.workspace.runImportAnnotations(),
      };
    case 'export-repository-library-gist':
      return {
        label: '重试上传备份',
        isRetrying: options.workspace.isExportingRepositoryLibrary,
        onRetry: () => void options.workspace.handleExportRepositoryLibrary(),
      };
    case 'import-repository-library-gist':
      return {
        label: '重试导入备份',
        isRetrying: options.workspace.isImportingRepositoryLibrary,
        onRetry: () => void options.workspace.handleImportRepositoryLibrary(),
      };
    default:
      return null;
  }
}

function getFailureRepositoryIds(failures: { repositoryId: string }[] | undefined) {
  const ids = new Set<string>();
  for (const failure of failures ?? []) {
    const repositoryId = failure.repositoryId.trim();
    if (repositoryId) {
      ids.add(repositoryId);
    }
  }
  return Array.from(ids);
}

export function App() {
  return (
    <LocalClearBoundary>
      <SettingsProvider>
        <TrialNoticeProvider>
          <WorkspaceProvider>
            <div className="flex h-dvh min-w-0 flex-col overflow-hidden bg-background">
              <AppContent />
            </div>
          </WorkspaceProvider>
        </TrialNoticeProvider>
      </SettingsProvider>
    </LocalClearBoundary>
  );
}
