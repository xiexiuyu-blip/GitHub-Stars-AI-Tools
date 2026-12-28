import { LanguageControl, ReadBar } from '@/features/reading/controls';
import { ReactNode, useEffect, useEffectEvent, useRef, useState } from 'react';
import { ToastDock } from '@/components/kit/toast';
import { desktop, matchesPaletteShortcut } from '@/lib/desktop-platform';
import { BrandIcon } from '@/components/ui/brand-icon';
import { Icon } from '@/components/ui/icon';
import { formatSyncComplete, formatSyncStatus } from '@/lib/automation-view';
import { NAV_ITEMS, SETTINGS_ITEM, navKeyFor, type NavItem } from '@/lib/nav';
import { taskDoingText, taskPercentText } from '@/lib/task-progress-view';
import type { AppPage, GitHubUser, StarSyncSummary, TaskProgressEvent } from '@/types';

type AppLayoutProps = {
  children: ReactNode;
  currentPage: AppPage;
  onNavigate: (page: AppPage) => void;
  user: GitHubUser | null;
  onSyncStars: () => void;
  isSyncing: boolean;
  onFetchReadmes: () => void;
  isFetchingReadmes: boolean;
  onOpenToolbox: () => void;
  syncSummary: StarSyncSummary | null;
  /** 资料库里最近一次同步时间。没有就是还没同步过。 */
  syncedAt: string | null;
  taskProgress: TaskProgressEvent | null;
  onRetryTask: (() => void) | null;
  retryTaskLabel: string | null;
  isRetryingTask: boolean;
  statusMessage: string | null;
  errorMessage: string | null;
  onDismissStatus?: () => void;
  onDismissError?: () => void;
  onDismissTask?: () => void;
  notificationOpenSignal: number;
  updateBadge?: boolean;
  updateNotice?: ReactNode;
  hideReadBarSettingsLink?: boolean;
  onOpenCommandPalette: () => void;
};

export function AppLayout(props: AppLayoutProps) {
  const [isNotificationOpen, setIsNotificationOpen] = useState(false);
  const [isQuickActionsOpen, setIsQuickActionsOpen] = useState(false);
  const topbarActionsRef = useRef<HTMLDivElement | null>(null);
  const activeNav = navKeyFor(props.currentPage);

  useEffect(() => {
    if (props.notificationOpenSignal <= 0) {
      return;
    }

    setIsNotificationOpen(true);
    setIsQuickActionsOpen(false);
  }, [props.notificationOpenSignal]);

  useEffect(() => {
    function handleKeyDown(event: KeyboardEvent) {
      if (event.keyCode === 229 || document.querySelector('dialog[open], [role="dialog"], [aria-modal="true"]')) return;
      // 搜索框接回焦点后可以继续查找，正在编辑的词和其他输入区保留给用户。
      if (event.target instanceof Element &&
          event.target.closest('textarea,input:not([data-palette-enabled=true]),select,[contenteditable=true]')) return;
      if (!event.defaultPrevented && matchesPaletteShortcut(event)) {
        event.preventDefault();
        props.onOpenCommandPalette();
      }
    }

    window.addEventListener('keydown', handleKeyDown);
    return () => window.removeEventListener('keydown', handleKeyDown);
  }, [props.onOpenCommandPalette]);

  useEffect(() => {
    if (!isQuickActionsOpen && !isNotificationOpen) {
      return undefined;
    }

    function handlePointerDown(event: PointerEvent) {
      const target = event.target;
      if (!(target instanceof Node)) {
        return;
      }

      if (topbarActionsRef.current?.contains(target)) {
        return;
      }

      setIsQuickActionsOpen(false);
      setIsNotificationOpen(false);
    }

    function closeTop(event: KeyboardEvent) {
      if (event.key !== 'Escape' || event.defaultPrevented || event.isComposing || event.keyCode === 229 || document.querySelector('dialog[open], [role="dialog"], [aria-modal="true"]')) return;
      event.preventDefault();
      topbarActionsRef.current?.querySelector<HTMLButtonElement>('button[aria-expanded=true]')?.focus();
      setIsQuickActionsOpen(false);
      setIsNotificationOpen(false);
    }
    document.addEventListener('pointerdown', handlePointerDown);
    document.addEventListener('keydown', closeTop);
    return () => {
      document.removeEventListener('pointerdown', handlePointerDown);
      document.removeEventListener('keydown', closeTop);
    };
  }, [isQuickActionsOpen, isNotificationOpen]);

  const { statusMessage, onDismissStatus } = props;
  const canDismissStatus = Boolean(onDismissStatus);
  const dismissStatus = useEffectEvent(() => onDismissStatus?.());
  useEffect(() => {
    if (!statusMessage || !canDismissStatus) return undefined;
    const timer = window.setTimeout(dismissStatus, 4500);
    return () => window.clearTimeout(timer);
  }, [statusMessage, canDismissStatus]);

  const syncText = props.isSyncing
    ? '正在同步…'
    : props.user
      ? formatSyncStatus(props.syncedAt)
      : '未连接';
  // 绿点只给「真的有同步时间」：连着账号但还没同步过是灰点
  const syncDotState = props.isSyncing ? 'syncing' : props.user && props.syncedAt ? 'ok' : 'off';
  const syncButtonTitle = props.user
    ? '从 GitHub 同步你最新收藏的工具'
    : '请先连接 GitHub 账号';

  return (
    <div className="app-layout flex h-full min-h-0 min-w-0 flex-col overflow-hidden">
      <header className="app-topbar">
        <div className="app-brand">
          <BrandIcon
            tone="brand"
            title="Fox Stars Lab"
            className="app-brand-icon-compact size-[22px]"
          />
          <h1 className="app-brand-name" title="Fox Stars Lab">Fox Stars Lab</h1>
        </div>
        <button
          type="button"
          className="app-search"
          onClick={props.onOpenCommandPalette}
          title={`打开命令面板（${desktop.paletteShortcut}）`}
          aria-label="打开命令面板"
          aria-keyshortcuts={desktop.paletteAriaShortcut}
        >
          <Icon name="search" size={16} />
          <span className="app-search-label">快速查找或输入命令</span>
          <kbd>{desktop.paletteShortcut}</kbd>
        </button>
        <LanguageControl />
        <div ref={topbarActionsRef} className="app-top-actions">
          <span className="app-sync">
            <span className="app-sync-dot" data-state={syncDotState} aria-hidden="true" />
            <span className="app-sync-text">{syncText}</span>
          </span>
          <button
            type="button"
            className="app-sync-button"
            onClick={() => (props.user ? props.onSyncStars() : props.onNavigate('settings'))}
            disabled={props.isSyncing}
            title={syncButtonTitle}
          >
            <span className="app-sync-dot app-sync-inline-dot" data-state={syncDotState} aria-hidden="true" />
            {props.isSyncing ? '同步中' : '同步'}
          </button>
          <button
            type="button"
            className="app-icon-button"
            onClick={() => {
              setIsQuickActionsOpen((current) => !current);
              setIsNotificationOpen(false);
            }}
            title="快速操作"
            aria-label="快速操作"
            aria-expanded={isQuickActionsOpen}
          >
            <Icon name="bolt" size={18} />
          </button>
          {isQuickActionsOpen && (
            <TopbarQuickActionsMenu
              hasGitHubUser={Boolean(props.user)}
              onOpenSettings={() => {
                setIsQuickActionsOpen(false);
                props.onNavigate('settings');
              }}
              onFetchReadmes={() => {
                setIsQuickActionsOpen(false);
                props.onFetchReadmes();
              }}
              isFetchingReadmes={props.isFetchingReadmes}
              onOpenToolbox={() => {
                setIsQuickActionsOpen(false);
                props.onOpenToolbox();
              }}
            />
          )}
          <button
            type="button"
            className="app-icon-button"
            onClick={() => {
              setIsNotificationOpen((current) => !current);
              setIsQuickActionsOpen(false);
            }}
            title="查看通知和任务状态"
            aria-label="查看通知和任务状态"
            aria-expanded={isNotificationOpen}
          >
            <Icon name="notifications" size={18} />
            {(props.errorMessage || props.taskProgress?.status === 'failed' || props.taskProgress?.status === 'partial') && (
              <span data-testid="task-error-dot" className="absolute right-1.5 top-1.5 size-2 rounded-full border border-card bg-error" />
            )}
          </button>
          {isNotificationOpen && (
            <TopbarNotificationPanel
              syncSummary={props.syncSummary}
              taskProgress={props.taskProgress}
              statusMessage={props.statusMessage}
              errorMessage={props.errorMessage}
              onDismissStatus={props.onDismissStatus}
              onDismissTask={props.taskProgress?.status !== 'running' ? props.onDismissTask : undefined}
            />
          )}
          <button
            type="button"
            className="app-avatar relative"
            onClick={() => props.onNavigate('settings')}
            title={props.user?.login ?? '设置'}
            aria-label="打开设置"
          >
            {props.user?.login ? (
              <>
                <span>{props.user.login[0].toUpperCase()}</span>
                <span className="absolute -right-0.5 -bottom-0.5 size-2 rounded-full border border-card bg-success" aria-hidden="true" />
              </>
            ) : (
              <Icon name="person" size={16} />
            )}
          </button>
        </div>
      </header>

      <div className="app-body">
        <aside className="app-rail">
          <nav className="app-rail-nav" aria-label="主导航">
            {NAV_ITEMS.map((item) => (
              <RailButton
                key={item.key}
                item={item}
                active={activeNav === item.key}
                onClick={() => props.onNavigate(item.key)}
              />
            ))}
            <div className="app-rail-spacer" />
            <RailButton
              item={SETTINGS_ITEM}
              badge={props.updateBadge}
              active={activeNav === SETTINGS_ITEM.key}
              onClick={() => props.onNavigate(SETTINGS_ITEM.key)}
            />
          </nav>
        </aside>
        <div className="app-content">
          {(props.errorMessage || props.statusMessage) && (
            <GlobalStatusBanner
              type={props.errorMessage ? 'error' : 'success'}
              message={props.errorMessage ?? props.statusMessage ?? ''}
              onDismiss={props.errorMessage ? props.onDismissError : props.onDismissStatus}
            />
          )}
          {props.taskProgress && (
            <div className="shrink-0 border-b border-border bg-card px-3 py-1.5 sm:px-4">
              <TaskProgressCard
                progress={props.taskProgress}
                onRetry={props.onRetryTask}
                retryLabel={props.retryTaskLabel}
                isRetrying={props.isRetryingTask}
                onDismiss={props.taskProgress.status !== 'running' ? props.onDismissTask : undefined}
              />
            </div>
          )}
          <ReadBar hideSettingsLink={props.hideReadBarSettingsLink} />
          {props.updateNotice}
          <ToastDock />
          <main className="app-main">{props.children}</main>
        </div>
      </div>
    </div>
  );
}

function RailButton(props: { item: NavItem; active: boolean; badge?: boolean; onClick: () => void }) {
  return (
    <button
      type="button"
      className="app-rail-item relative"
      aria-label={props.item.label}
      aria-description={props.badge ? '有可领取的新版' : undefined}
      data-active={props.active ? 'true' : undefined}
      aria-current={props.active ? 'page' : undefined}
      title={props.item.label}
      onClick={props.onClick}
    >
      <Icon name={props.item.icon} size={20} fill={props.active} />
      <span>{props.item.label}</span>
      {props.badge && <span data-update-badge aria-label="有新版" className="absolute top-1 right-2 size-2 rounded-full bg-primary" />}
    </button>
  );
}

function GlobalStatusBanner(props: { type: 'success' | 'error'; message: string; onDismiss?: () => void }) {
  const isError = props.type === 'error';

  return (
    <div className="shrink-0 border-b border-border bg-card px-3 py-1.5 sm:px-4">
      <div
        className={`flex min-w-0 items-center gap-2 rounded-lg border px-3 py-1.5 text-sm ${
          isError
            ? 'border-error/25 bg-error/10 text-error'
            : 'border-success/25 bg-success/10 text-success'
        }`}
        role={isError ? 'alert' : 'status'}
      >
        <Icon name={isError ? 'error' : 'check_circle'} size={17} className="shrink-0" />
        <p className="min-w-0 flex-1 break-words font-body-md leading-snug">{props.message}</p>
        {props.onDismiss && (
          <button
            type="button"
            aria-label="关闭本次提示"
            title="关闭本次提示"
            onClick={props.onDismiss}
            className="grid size-7 shrink-0 place-items-center rounded-md opacity-75 hover:bg-black/5 hover:opacity-100 dark:hover:bg-white/10"
          >
            <Icon name="close" size={16} />
          </button>
        )}
      </div>
    </div>
  );
}

function TopbarQuickActionsMenu(props: {
  hasGitHubUser: boolean;
  onOpenSettings: () => void;
  onFetchReadmes: () => void;
  isFetchingReadmes: boolean;
  onOpenToolbox: () => void;
}) {
  const needsGitHub = !props.hasGitHubUser;

  return (
    <div className="fixed right-3 top-[46px] max-h-[calc(100dvh-58px)] overflow-y-auto z-50 w-[calc(100vw-1.5rem)] max-w-[360px] rounded-lg border border-border bg-card p-2 shadow-lg sm:right-4">
      <div className="px-2 pb-2 pt-1">
        <p className="font-body-md text-sm font-semibold text-on-surface">快速操作</p>
        <p className="mt-0.5 text-xs text-on-surface-variant">常用维护与整理入口。</p>
      </div>
      <div className="space-y-1">
        <QuickActionMenuItem
          icon="description"
          label="下载项目说明"
          description={props.hasGitHubUser ? '补齐还没有或有变化的项目说明。' : '先连接 GitHub 账号。'}
          disabled={needsGitHub || props.isFetchingReadmes}
          loading={props.isFetchingReadmes}
          onClick={props.onFetchReadmes}
        />
        <QuickActionMenuItem
          icon="auto_awesome"
          label="额度与自动整理"
          description="管理按需 AI 额度、后台整理开关与单次补齐。"
          disabled={false}
          loading={false}
          onClick={props.onOpenToolbox}
        />
      </div>
      {needsGitHub && (
        <button
          type="button"
          onClick={props.onOpenSettings}
          className="mt-2 flex w-full items-center justify-center gap-1.5 rounded-lg border border-primary/25 bg-primary/10 px-3 py-2 text-xs font-medium text-primary transition-colors hover:bg-primary/15"
        >
          <Icon name="settings" size={15} />
          去设置连接 GitHub
        </button>
      )}
    </div>
  );
}

function QuickActionMenuItem(props: {
  icon: string;
  label: string;
  description: string;
  disabled: boolean;
  loading: boolean;
  onClick: () => void;
}) {
  return (
    <button
      type="button"
      onClick={props.onClick}
      disabled={props.disabled}
      className="flex w-full items-start gap-3 rounded-lg px-2.5 py-2 text-left transition-colors hover:bg-surface-container-low disabled:cursor-not-allowed disabled:opacity-55"
    >
      <span className="mt-0.5 flex size-8 shrink-0 items-center justify-center rounded-lg bg-primary/10 text-primary">
        <Icon name={props.loading ? 'progress_activity' : props.icon} size={17} className={props.loading ? 'animate-spin' : ''} />
      </span>
      <span className="min-w-0 flex-1">
        <span className="block text-sm font-medium text-on-surface">{props.loading ? `${props.label}…` : props.label}</span>
        <span className="mt-0.5 block text-xs leading-relaxed text-on-surface-variant">{props.description}</span>
      </span>
    </button>
  );
}

function TopbarNotificationPanel(props: {
  syncSummary: StarSyncSummary | null;
  taskProgress: TaskProgressEvent | null;
  statusMessage: string | null;
  errorMessage: string | null;
  onDismissStatus?: () => void;
  onDismissTask?: () => void;
}) {
  const hasContent = props.syncSummary || props.taskProgress || props.statusMessage || props.errorMessage;
  const canClear = Boolean((props.statusMessage && props.onDismissStatus) || (props.taskProgress && props.onDismissTask));

  return (
    <div className="fixed right-3 top-[46px] max-h-[calc(100dvh-58px)] overflow-y-auto z-50 w-[calc(100vw-1.5rem)] max-w-sm rounded-lg border border-border bg-card p-3 shadow-lg sm:right-4">
      <div className="mb-2 flex items-center justify-between gap-3">
        <p className="font-body-md text-sm font-semibold text-on-surface">通知和任务</p>
        {canClear && (
          <button
            type="button"
            className="min-h-7 rounded px-2 text-xs text-on-surface-variant hover:bg-surface-container hover:text-on-surface"
            onClick={() => {
              props.onDismissStatus?.();
              props.onDismissTask?.();
            }}
          >
            全部清空
          </button>
        )}
      </div>
      {!hasContent && (
        <div className="rounded-lg border border-outline-variant/25 bg-surface-container-low px-3 py-4 text-center text-sm text-on-surface-variant">
          暂无新的通知。
        </div>
      )}
      <div className="space-y-2">
        {props.errorMessage && (
          <TopbarNoticeItem
            icon="error"
            tone="error"
            title="需要处理"
            message={props.errorMessage}
          />
        )}
        {!props.errorMessage && props.statusMessage && (
          <TopbarNoticeItem
            icon="check_circle"
            tone="success"
            title="操作完成"
            message={props.statusMessage}
          />
        )}
        {props.taskProgress && (
          <TopbarNoticeItem
            icon={props.taskProgress.status === 'running' ? 'progress_activity' : props.taskProgress.status === 'failed' ? 'error' : props.taskProgress.status === 'partial' ? 'warning' : 'task_alt'}
            tone={props.taskProgress.status === 'failed' ? 'error' : props.taskProgress.status === 'partial' ? 'warning' : 'primary'}
            title={props.taskProgress.status === 'running' ? '任务执行中' : '最近任务'}
            message={props.taskProgress.message}
            spinning={props.taskProgress.status === 'running'}
          />
        )}
        {props.syncSummary && (
          <TopbarNoticeItem
            icon="sync_saved_locally"
            tone="primary"
            title="最近同步"
            message={formatSyncComplete(props.syncSummary)}
          />
        )}
      </div>
    </div>
  );
}

function TopbarNoticeItem(props: {
  icon: string;
  tone: 'primary' | 'success' | 'warning' | 'error';
  title: string;
  message: string;
  spinning?: boolean;
}) {
  const toneClass = {
    primary: 'bg-primary/10 text-primary',
    success: 'bg-success/10 text-success',
    warning: 'bg-warning/10 text-warning',
    error: 'bg-error/10 text-error',
  }[props.tone];

  return (
    <div className="flex min-w-0 gap-2 rounded-lg border border-outline-variant/25 bg-surface-container-low px-3 py-2">
      <span className={`mt-0.5 flex size-7 shrink-0 items-center justify-center rounded-lg ${toneClass}`}>
        <Icon name={props.icon} size={16} className={props.spinning ? 'animate-spin' : ''} />
      </span>
      <div className="min-w-0 flex-1">
        <p className="text-xs font-semibold text-on-surface">{props.title}</p>
        <p className="mt-0.5 line-clamp-3 text-xs leading-relaxed text-on-surface-variant">{props.message}</p>
      </div>
    </div>
  );
}

export function TaskProgressCard(props: {
  progress: TaskProgressEvent;
  onRetry: (() => void) | null;
  retryLabel: string | null;
  isRetrying: boolean;
  onDismiss?: () => void;
}) {
  const progress = props.progress;
  const hasKnownProgress = progress.total > 0;
  const safeCurrent = hasKnownProgress ? Math.min(progress.current, progress.total) : progress.current;
  const percentage = hasKnownProgress ? Math.min(100, Math.round((safeCurrent / progress.total) * 100)) : 0;
  const isRunning = progress.status === 'running';
  const isFailed = progress.status === 'failed';
  const isPartial = progress.status === 'partial';
  const isSucceeded = progress.status === 'succeeded';
  const canRetry = (isFailed || isPartial) && Boolean(props.onRetry);
  const doingText = taskDoingText(progress);
  const iconName = progress.taskType === 'ai'
    ? 'auto_awesome'
    : progress.taskType === 'readme'
      ? 'description'
      : progress.taskType === 'backup'
        ? 'backup'
        : 'sync';

  return (
    <div className={`rounded-lg border border-border bg-card ${isSucceeded ? 'px-3 py-1.5' : 'px-3 py-2'}`}>
      <div className={`flex gap-2 ${isSucceeded ? 'items-center' : 'items-start'}`}>
        <span
          className={`flex size-6 shrink-0 items-center justify-center rounded-md ${
            isFailed
              ? 'bg-error/10 text-error'
              : isPartial
                ? 'bg-warning/10 text-warning'
                : isRunning
                  ? 'bg-primary/10 text-primary'
                  : 'bg-success/10 text-success'
          }`}
        >
          <Icon name={isRunning ? 'progress_activity' : isFailed ? 'error' : isPartial ? 'warning' : iconName} size={15} className={isRunning ? 'animate-spin' : ''} />
        </span>
        <div className={`min-w-0 flex-1 ${isSucceeded ? 'flex items-center gap-2' : ''}`}>
          <p className="shrink-0 truncate text-xs font-semibold text-on-surface">
            {isRunning ? '任务执行中' : isFailed ? '任务失败' : isPartial ? '任务部分完成' : '任务完成'}
          </p>
          <p className={`${isSucceeded ? 'min-w-0 flex-1 truncate' : 'mt-0.5'} text-xs leading-snug text-on-surface-variant ${isFailed || isPartial ? 'whitespace-pre-wrap break-words' : 'line-clamp-1'}`}>
            {progress.message}
          </p>
          {!isSucceeded && (doingText || progress.repositoryName) && (
            <div className="mt-1.5 flex min-w-0 flex-wrap gap-1.5 text-[11px] leading-none text-on-surface-variant/90">
              {doingText && (
                <span className="max-w-full rounded-full border border-outline-variant/35 bg-surface-container-low px-2 py-0.5">
                  {doingText}
                </span>
              )}
              {progress.repositoryName && (
                <span className="max-w-full truncate rounded-full border border-outline-variant/35 bg-surface-container-low px-2 py-0.5" title={progress.repositoryName}>
                  当前：{progress.repositoryName}
                </span>
              )}
            </div>
          )}
        </div>
        {props.onDismiss && !isRunning && (
          <button
            type="button"
            aria-label="关闭任务提示"
            className="grid size-7 shrink-0 place-items-center rounded-md text-on-surface-variant hover:bg-surface-container hover:text-on-surface"
            onClick={props.onDismiss}
          >
            <Icon name="close" size={15} />
          </button>
        )}
      </div>
      {isRunning && (
        <div className="mt-2 flex items-center gap-2">
          <div className="h-1.5 flex-1 overflow-hidden rounded-full bg-surface-container-high">
            {hasKnownProgress ? (
              <div className="h-full rounded-full bg-primary transition-all" style={{ width: `${percentage}%` }} />
            ) : (
              <div className="task-progress-indeterminate h-full w-1/3 rounded-full bg-primary" />
            )}
          </div>
          <p className="shrink-0 text-[11px] text-on-surface-variant tabular-nums">
            {taskPercentText(progress) ?? '正在处理…'}
          </p>
        </div>
      )}
      {canRetry && (
        <button
          type="button"
          onClick={props.onRetry ?? undefined}
          disabled={props.isRetrying}
          className="mt-2 inline-flex min-h-8 w-full items-center justify-center gap-1.5 rounded-lg border border-primary/25 bg-primary/10 px-2.5 py-1 text-xs font-medium text-primary transition-colors hover:bg-primary/15 disabled:cursor-not-allowed disabled:opacity-60"
        >
          <Icon name={props.isRetrying ? 'progress_activity' : 'refresh'} size={14} className={props.isRetrying ? 'animate-spin' : ''} />
          {props.isRetrying ? '重试中' : props.retryLabel ?? '重试任务'}
        </button>
      )}
    </div>
  );
}
