import { LOCAL_HELP } from '@/lib/local-captures';
import { useEffect, useRef, useState } from 'react';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Icon } from '@/components/ui/icon';
import { WelcomeShell, type WelcomeStepId } from '@/components/welcome/welcome-shell';
import {
  CONNECT_SAVING_KEYCHAIN,
  CONNECT_SLOW_WELCOME,
  CONNECT_VERIFYING,
  GITHUB_TOKEN_WILL_SAVE_NOTE,
  WELCOME_COPY,
} from '@/lib/automation-view';
import { taskDoingText, taskPercentText } from '@/lib/task-progress-view';
import type { GitHubUser, TaskProgressEvent } from '@/types';

type WelcomeFlowProps = {
  onCapture?: () => void;
  onComplete: () => void | Promise<void>;
  onConnectGitHub: (token: string) => Promise<GitHubUser>;
  onSyncStars: () => Promise<void>;
  onFetchReadmes: () => Promise<void>;
  taskProgress: TaskProgressEvent | null;
};

type Step = WelcomeStepId;
type GitHubConnectNextStep = 'workspace' | 'sync';

export function WelcomeFlow(props: WelcomeFlowProps) {
  const isMountedRef = useRef(true);
  const [currentStep, setCurrentStep] = useState<Step>('welcome');
  const [token, setToken] = useState('');
  const [isLoading, setIsLoading] = useState(false);
  const [isCompleting, setIsCompleting] = useState(false);
  const [errorMessage, setErrorMessage] = useState<string | null>(null);
  const [successMessage, setSuccessMessage] = useState<string | null>(null);
  const [warningMessage, setWarningMessage] = useState<string | null>(null);
  const [connectStatus, setConnectStatus] = useState<string | null>(null);
  const [isConnectionTakingLonger, setIsConnectionTakingLonger] = useState(false);
  const [connectedUser, setConnectedUser] = useState<GitHubUser | null>(null);

  useEffect(() => {
    return () => {
      isMountedRef.current = false;
    };
  }, []);

  async function completeWelcome(statusMessage?: string) {
    if (isCompleting) {
      return false;
    }

    setIsCompleting(true);
    setErrorMessage(null);
    if (statusMessage) {
      setConnectStatus(statusMessage);
    }

    try {
      await props.onComplete();
      return true;
    } catch {
      setErrorMessage(WELCOME_COPY.enterFailed);
      setIsCompleting(false);
      return false;
    }
  }

  async function handleGitHubConnect(nextStep: GitHubConnectNextStep = 'workspace') {
    if (isLoading || isCompleting) {
      return;
    }
    const trimmedToken = token.trim();
    if (!trimmedToken) {
      setErrorMessage('请输入 GitHub 令牌');
      setSuccessMessage(null);
      setWarningMessage(null);
      setConnectStatus(null);
      setIsConnectionTakingLonger(false);
      return;
    }
    const statusTimers: number[] = [];
    setIsLoading(true);
    setErrorMessage(null);
    setSuccessMessage(null);
    setWarningMessage(null);
    setConnectStatus(CONNECT_VERIFYING);
    setIsConnectionTakingLonger(false);
    let didLeaveWelcome = false;
    try {
      statusTimers.push(window.setTimeout(() => {
        if (!isMountedRef.current) {
          return;
        }
        setConnectStatus(CONNECT_SAVING_KEYCHAIN);
      }, 1200));
      statusTimers.push(window.setTimeout(() => {
        if (!isMountedRef.current) {
          return;
        }
        setIsConnectionTakingLonger(true);
        setConnectStatus(`${CONNECT_SLOW_WELCOME}。`);
      }, 8000));
      const user = await props.onConnectGitHub(trimmedToken);
      if (!isMountedRef.current) {
        return;
      }
      setConnectedUser(user);
      setToken('');
      setSuccessMessage(`GitHub 账号 @${user.login} 已连接。`);
      setConnectStatus(null);
      setIsConnectionTakingLonger(false);
      if (nextStep === 'workspace') {
        didLeaveWelcome = await completeWelcome('连接成功，正在进入工作台…');
        return;
      }
      setCurrentStep('sync');
    } catch (error) {
      if (!isMountedRef.current) {
        return;
      }
      setConnectStatus(null);
      setIsConnectionTakingLonger(false);
      setErrorMessage(toErrorMessage(error));
    } finally {
      statusTimers.forEach(window.clearTimeout);
      if (!didLeaveWelcome && isMountedRef.current) {
        setIsLoading(false);
      }
    }
  }

  async function handleSync() {
    setIsLoading(true);
    setErrorMessage(null);
    setSuccessMessage(null);
    setWarningMessage(null);
    try {
      await props.onSyncStars();
      setSuccessMessage(WELCOME_COPY.syncing);
      try {
        await props.onFetchReadmes();
      } catch {
        setWarningMessage(WELCOME_COPY.syncPartial);
      }
      setCurrentStep('complete');
    } catch (error) {
      setErrorMessage(toErrorMessage(error));
    } finally {
      setIsLoading(false);
    }
  }

  const visibleTaskProgress = getVisibleWelcomeProgress(currentStep, props.taskProgress)
    ?? getFallbackWelcomeProgress(currentStep, isLoading, connectStatus);

  return (
    <WelcomeShell
      currentStep={currentStep}
      onSkip={() => void completeWelcome()}
      isCompleting={isCompleting}
    >
      {currentStep === 'welcome' && (
        <section className="welcome-step-panel welcome-hero grid items-center gap-6 min-[960px]:grid-cols-[minmax(0,1.05fr)_minmax(0,0.9fr)]">
          <div className="welcome-hero-copy min-w-0">
            <StepBadge index={0} />
            <h1 className="welcome-hero-title mt-3 text-on-surface">
              {WELCOME_COPY.titleLines[0]}
              <br className="hidden min-[520px]:block" />
              {WELCOME_COPY.titleLines[1]}
            </h1>
            <p className="welcome-hero-subtitle mt-3 max-w-[520px] text-on-surface-variant">
              {WELCOME_COPY.subtitle}
            </p>
            <p className="mt-2 text-sm text-on-surface-variant">{LOCAL_HELP}
              <button type="button" disabled={isCompleting} className="ml-2 font-semibold text-primary" onClick={async () => {
                if (await completeWelcome()) props.onCapture?.();
              }}>先去收集</button>
            </p>
            <div className="mt-5 grid gap-3 min-[640px]:grid-cols-3">
              <FeatureCard icon="database" title={WELCOME_COPY.features[0].title} description={WELCOME_COPY.features[0].description} />
              <FeatureCard icon="search" title={WELCOME_COPY.features[1].title} description={WELCOME_COPY.features[1].description} />
              <FeatureCard icon="auto_awesome" title={WELCOME_COPY.features[2].title} description={WELCOME_COPY.features[2].description} />
            </div>
            <div className="mt-5 flex flex-col gap-2.5 sm:flex-row">
              <Button
                size="lg"
                className="welcome-cta h-11 rounded-[10px] px-6 text-base"
                type="button"
                onClick={() => setCurrentStep('github')}
              >
                开始设置
                <Icon name="chevron_right" size={18} className="ml-1" />
              </Button>
              <Button
                variant="outline"
                size="lg"
                className="h-11 rounded-[10px] px-6 text-base"
                type="button"
                disabled={isCompleting}
                onClick={() => void completeWelcome()}
              >
                {isCompleting ? '正在进入工作台…' : '先逛逛工作台'}
              </Button>
            </div>
          </div>
          <div className="welcome-hero-art mt-2 flex justify-center max-[959px]:hidden min-[960px]:mt-0 min-[960px]:justify-end">
            <WelcomeHeroArt />
          </div>
        </section>
      )}

      {currentStep === 'github' && (
        <section className="welcome-step-panel mx-auto w-full max-w-2xl">
          <StepBadge index={1} />
          <h2 className="welcome-step-title mt-4 text-on-surface">{WELCOME_COPY.connectTitle}</h2>
          <p className="mt-3 text-on-surface-variant">
            {WELCOME_COPY.connectIntro}
          </p>
          <form
            className="mt-7 grid gap-4 text-left"
            onSubmit={(event) => {
              event.preventDefault();
              if (isLoading) {
                return;
              }
              void handleGitHubConnect('workspace');
            }}
          >
            <div className="rounded-xl border border-card-border bg-surface-container-low/60 p-4">
              <p className="text-sm font-semibold text-on-surface">{WELCOME_COPY.tokenHowTo}</p>
              <ol className="mt-3 space-y-2 text-sm text-on-surface-variant">
                <li>1. 点<a href="https://github.com/settings/tokens/new" target="_blank" rel="noreferrer" className="text-primary hover:underline">这个链接</a></li>
                {WELCOME_COPY.tokenSteps.slice(1).map((step, index) => (
                  <li key={step}>{index + 2}. {step}</li>
                ))}
              </ol>
            </div>
            <Input
              type="password"
              autoComplete="off"
              autoCapitalize="none"
              autoCorrect="off"
              spellCheck={false}
              inputMode="text"
              placeholder={WELCOME_COPY.tokenPlaceholder}
              value={token}
              className="h-12 rounded-lg border-card-border bg-surface-container-lowest shadow-none transition-colors focus-visible:ring-2 focus-visible:ring-primary/30"
              onChange={(e) => setToken(e.target.value)}
            />
            <p className="text-xs text-on-surface-variant">
              {GITHUB_TOKEN_WILL_SAVE_NOTE}
            </p>
            {errorMessage && (
              <p role="alert" className="welcome-message rounded-lg border border-destructive/30 bg-destructive/10 px-3 py-2 text-sm text-destructive">
                {errorMessage}
              </p>
            )}
            {connectStatus && (
              <p id="welcome-connect-status" role="status" aria-live="polite" className="welcome-message rounded-lg border border-primary/20 bg-primary/10 px-3 py-2 text-sm text-primary">
                {connectStatus}
              </p>
            )}
            {isConnectionTakingLonger && (
              <p role="status" aria-live="polite" className="welcome-message rounded-lg border border-warning/30 bg-warning/10 px-3 py-2 text-sm text-warning">
                想先进去看看？点下面的「先进入工作台，后台继续连接」，稍后到「设置 → GitHub 账号与同步」里看连接结果。
              </p>
            )}
            {successMessage && (
              <p role="status" aria-live="polite" className="welcome-message rounded-lg border border-success/30 bg-success/10 px-3 py-2 text-sm text-success">
                {successMessage}
              </p>
            )}
            {visibleTaskProgress && (
              <WelcomeTaskProgress progress={visibleTaskProgress} />
            )}
            <div className="grid gap-2.5 sm:grid-cols-2">
              <Button
                variant="outline"
                size="lg"
                className="rounded-lg"
                type="button"
                disabled={isLoading}
                onClick={() => setCurrentStep('welcome')}
              >
                返回
              </Button>
              <Button
                size="lg"
                className="welcome-cta rounded-lg"
                type="button"
                aria-busy={isLoading}
                aria-describedby={connectStatus ? 'welcome-connect-status' : undefined}
                disabled={!token.trim() || isLoading || isCompleting}
                onClick={() => void handleGitHubConnect('sync')}
              >
                {isCompleting ? '正在进入工作台…' : isLoading ? '正在验证令牌…' : '验证并同步收藏'}
                <Icon name="chevron_right" size={18} className="ml-1" />
              </Button>
              <Button
                variant="outline"
                size="lg"
                className="rounded-lg sm:col-span-2"
                type="submit"
                aria-busy={isLoading}
                aria-describedby={connectStatus ? 'welcome-connect-status' : undefined}
                disabled={!token.trim() || isLoading || isCompleting}
              >
                验证并进入工作台
              </Button>
              <Button
                variant="ghost"
                size="lg"
                className="rounded-lg text-on-surface-variant hover:text-on-surface sm:col-span-2"
                type="button"
                disabled={isCompleting}
                onClick={() => void completeWelcome(isLoading ? '正在进入工作台，GitHub 连接会继续在后台完成。' : undefined)}
              >
                {isCompleting ? '正在进入工作台…' : isLoading ? '先进入工作台，后台继续连接' : '暂不连接，进入工作台'}
              </Button>
            </div>
          </form>
        </section>
      )}

      {currentStep === 'sync' && (
        <section className="welcome-step-panel mx-auto w-full max-w-2xl">
          <StepBadge index={2} />
          <h2 className="welcome-step-title mt-4 text-on-surface">{WELCOME_COPY.syncTitle}</h2>
          <p className="mt-3 text-on-surface-variant">
            {WELCOME_COPY.syncIntro}
          </p>
          <div className="mt-7 rounded-xl border border-card-border bg-surface-container-low/60 p-5">
            <p className="text-sm leading-6 text-on-surface-variant">
              {connectedUser ? `已连接 @${connectedUser.login}。` : ''}
              {WELCOME_COPY.syncBody}
            </p>
          </div>
          {errorMessage && (
            <p role="alert" className="welcome-message mt-4 rounded-lg border border-destructive/30 bg-destructive/10 px-3 py-2 text-sm text-destructive">
              {errorMessage}
            </p>
          )}
          {successMessage && (
            <p role="status" aria-live="polite" className="welcome-message mt-4 rounded-lg border border-success/30 bg-success/10 px-3 py-2 text-sm text-success">
              {successMessage}
            </p>
          )}
          {warningMessage && (
            <p role="status" aria-live="polite" className="welcome-message mt-4 rounded-lg border border-warning/30 bg-warning/10 px-3 py-2 text-sm text-warning">
              {warningMessage}
            </p>
          )}
          {visibleTaskProgress && (
            <WelcomeTaskProgress progress={visibleTaskProgress} />
          )}
          <div className="mt-8 flex flex-col gap-3 sm:flex-row">
            <Button
              variant="outline"
              size="lg"
              className="flex-1 rounded-lg"
              type="button"
              disabled={isLoading || isCompleting}
              onClick={() => void completeWelcome()}
            >
              {isCompleting ? '正在进入工作台…' : '进入工作台'}
            </Button>
            <Button
              size="lg"
              className="welcome-cta flex-1 rounded-lg"
              type="button"
              disabled={isLoading}
              onClick={handleSync}
            >
              {isLoading ? '同步中…' : '开始同步'}
              <Icon name="chevron_right" size={18} className="ml-1" />
            </Button>
          </div>
        </section>
      )}

      {currentStep === 'complete' && (
        <section className="welcome-step-panel mx-auto w-full max-w-2xl">
          <StepBadge index={3} />
          <h2 className="welcome-step-title mt-4 text-on-surface">{WELCOME_COPY.completeTitle}</h2>
          <p className="mt-3 text-on-surface-variant">
            {WELCOME_COPY.completeIntro}
          </p>
          <div className="mt-7 grid gap-3 text-left">
            {WELCOME_COPY.tips.map((tip, index) => (
              <TipItem key={tip} number={String(index + 1)} text={tip} />
            ))}
          </div>
          {warningMessage && (
            <p role="status" aria-live="polite" className="mt-6 rounded-lg border border-warning/30 bg-warning/10 px-3 py-2 text-sm text-warning">
              {warningMessage}
            </p>
          )}
          <Button
            size="lg"
            className="welcome-cta mt-9 h-[52px] rounded-[10px] px-8 text-base"
            type="button"
            disabled={isCompleting}
            onClick={() => void completeWelcome()}
          >
            {isCompleting ? '正在进入工作台…' : '进入工作台'}
          </Button>
        </section>
      )}
    </WelcomeShell>
  );
}

function getVisibleWelcomeProgress(step: Step, progress: TaskProgressEvent | null) {
  if (!progress) {
    return null;
  }

  if (step === 'github') {
    return progress.taskId === 'connect-github' ? progress : null;
  }

  if (step === 'sync') {
    return ['sync-stars', 'fetch-readmes', 'batch-generate-ai-documents'].includes(progress.taskId)
      ? progress
      : null;
  }

  return null;
}

function getFallbackWelcomeProgress(step: Step, isLoading: boolean, connectStatus: string | null): TaskProgressEvent | null {
  if (step !== 'github' || !isLoading) {
    return null;
  }

  return {
    taskId: 'connect-github',
    taskType: 'auth',
    status: 'running',
    stage: 'auth',
    current: 0,
    total: 2,
    message: connectStatus ?? CONNECT_VERIFYING,
    repositoryName: null,
  };
}

function toErrorMessage(reason: unknown) {
  return reason instanceof Error ? reason.message : String(reason);
}

function WelcomeTaskProgress(props: { progress: TaskProgressEvent }) {
  const progress = props.progress;
  const hasKnownProgress = progress.total > 0;
  const safeCurrent = hasKnownProgress ? Math.min(progress.current, progress.total) : progress.current;
  const percentage = hasKnownProgress
    ? Math.min(100, Math.round((safeCurrent / progress.total) * 100))
    : 0;
  const isFailed = progress.status === 'failed';
  const isPartial = progress.status === 'partial';
  const isRunning = progress.status === 'running';
  // 「正在做：读取收藏…（第 3 步，共 12 步）」：和主界面的任务条同一种写法
  const doingText = taskDoingText(progress);

  return (
    <div
      className={`mt-4 rounded-lg border px-4 py-3 text-left text-sm ${
        isFailed
          ? 'border-destructive/30 bg-destructive/10 text-destructive'
          : isPartial
            ? 'border-warning/30 bg-warning/10 text-warning'
            : 'border-primary/20 bg-primary/10 text-primary'
      }`}
    >
      <div className="flex items-start justify-between gap-3">
        <div className="min-w-0">
          <p className="font-medium">
            {isRunning ? '正在处理' : isFailed ? '任务失败' : isPartial ? '任务部分完成' : '任务完成'}
          </p>
          <p className="mt-1 min-h-[2.6em] break-words line-clamp-2 text-current/85">{progress.message}</p>
          {(doingText || progress.repositoryName) && (
            <div className="mt-2 flex min-w-0 flex-wrap gap-1.5 text-xs text-current/80">
              {doingText && (
                <span className="rounded-lg bg-background/60 px-2 py-1">
                  {doingText}
                </span>
              )}
              {progress.repositoryName && (
                <span className="max-w-full truncate rounded-lg bg-background/60 px-2 py-1" title={progress.repositoryName}>
                  当前：{progress.repositoryName}
                </span>
              )}
            </div>
          )}
        </div>
      </div>
      {(hasKnownProgress || isRunning) && (
        <div className="mt-3">
          <div className="h-2 overflow-hidden rounded-lg bg-background/70">
            {hasKnownProgress ? (
              <div className="h-full rounded-lg bg-current transition-all" style={{ width: `${percentage}%` }} />
            ) : (
              <div className="task-progress-indeterminate h-full w-1/3 rounded-lg bg-current" />
            )}
          </div>
          <p className="mt-1 text-right text-xs text-current/75">
            {taskPercentText(progress) ?? '正在处理…'}
          </p>
        </div>
      )}
    </div>
  );
}

function StepBadge(props: { index: number }) {
  return (
    <span className="welcome-step-badge inline-flex items-center rounded-full px-3 py-1 text-sm font-semibold">
      步骤 {props.index + 1} / {4}
    </span>
  );
}

function FeatureCard(props: { icon: string; title: string; description: string }) {
  return (
    <div className="welcome-feature-card group flex flex-col gap-2.5 rounded-xl border border-card-border bg-surface-container-lowest p-3.5 text-left transition-colors duration-200">
      <span className="welcome-feature-icon grid size-10 shrink-0 place-items-center rounded-xl bg-primary/10 text-primary transition-colors">
        <Icon name={props.icon} size={20} />
      </span>
      <div className="min-w-0">
        <p className="font-semibold text-on-surface">{props.title}</p>
        <p className="mt-0.5 text-xs leading-snug text-on-surface-variant">{props.description}</p>
      </div>
    </div>
  );
}

function WelcomeHeroArt() {
  return (
    <svg
      viewBox="0 0 420 300"
      className="w-full max-w-[420px] select-none"
      role="img"
      aria-label="从 GitHub 收藏到中文资料库与 AI 交接单的工作流示意图"
    >
      <defs>
        <linearGradient id="wh-line" x1="0" y1="0" x2="1" y2="1">
          <stop offset="0%" stopColor="var(--color-primary)" stopOpacity="0.45" />
          <stop offset="100%" stopColor="var(--color-accent-foreground)" stopOpacity="0.85" />
        </linearGradient>
        <linearGradient id="wh-fox" x1="0" y1="0" x2="1" y2="1">
          <stop offset="0%" stopColor="#173EB5" />
          <stop offset="100%" stopColor="#3B82F6" />
        </linearGradient>
        <linearGradient id="wh-star" x1="0" y1="0" x2="1" y2="1">
          <stop offset="0%" stopColor="#FFE082" />
          <stop offset="100%" stopColor="#F59E0B" />
        </linearGradient>
      </defs>
      <circle cx="210" cy="150" r="126" fill="var(--color-accent)" opacity="0.38" />
      <circle cx="210" cy="150" r="88" fill="none" stroke="var(--color-border)" strokeDasharray="4 6" strokeWidth="1.5" />
      <path d="M108 82 Q160 112 184 134" fill="none" stroke="url(#wh-line)" strokeWidth="2.2" />
      <path d="M312 82 Q260 112 236 134" fill="none" stroke="url(#wh-line)" strokeWidth="2.2" />
      <path d="M108 218 Q160 188 184 166" fill="none" stroke="url(#wh-line)" strokeWidth="2.2" />
      <path d="M312 218 Q260 188 236 166" fill="none" stroke="url(#wh-line)" strokeWidth="2.2" />

      <g transform="translate(166 106)">
        <rect width="88" height="88" rx="22" fill="url(#wh-fox)" />
        <path d="M22 36 L34 45 L44 39 L54 45 L66 36 L60 63 L44 71 L28 63 Z" fill="#FFFFFF" />
        <path d="M44 39 L54 45 L66 36 L60 63 L44 71 Z" fill="#DCE8FF" opacity="0.88" />
        <path d="M41 62 L47 62 L44 66 Z" fill="#173EB5" />
        <path d="M61 16 L63.5 23 L70.5 25.5 L63.5 28 L61 35 L58.5 28 L51.5 25.5 L58.5 23 Z" fill="url(#wh-star)" />
      </g>

      <g transform="translate(28 52)">
        <rect width="112" height="44" rx="12" fill="var(--color-card)" stroke="var(--color-border)" strokeWidth="1.2" />
        <circle cx="20" cy="22" r="6" fill="var(--color-primary)" opacity="0.8" />
        <text x="34" y="27" fontSize="13" fontWeight="600" fill="var(--color-foreground)">GitHub 收藏</text>
      </g>
      <g transform="translate(280 52)">
        <rect width="112" height="44" rx="12" fill="var(--color-card)" stroke="var(--color-border)" strokeWidth="1.2" />
        <circle cx="20" cy="22" r="6" fill="#F59E0B" opacity="0.9" />
        <text x="34" y="27" fontSize="13" fontWeight="600" fill="var(--color-foreground)">中文说明</text>
      </g>
      <g transform="translate(28 204)">
        <rect width="112" height="44" rx="12" fill="var(--color-card)" stroke="var(--color-border)" strokeWidth="1.2" />
        <circle cx="20" cy="22" r="6" fill="#219568" opacity="0.9" />
        <text x="34" y="27" fontSize="13" fontWeight="600" fill="var(--color-foreground)">本机资料库</text>
      </g>
      <g transform="translate(280 204)">
        <rect width="112" height="44" rx="12" fill="var(--color-card)" stroke="var(--color-border)" strokeWidth="1.2" />
        <circle cx="20" cy="22" r="6" fill="#8950CF" opacity="0.88" />
        <text x="34" y="27" fontSize="13" fontWeight="600" fill="var(--color-foreground)">AI 交接单</text>
      </g>
    </svg>
  );
}

function TipItem(props: { number: string; text: string }) {
  return (
    <div className="flex items-start gap-3 rounded-lg border border-card-border bg-surface-container-low/50 p-3">
      <span className="grid size-6 shrink-0 place-items-center rounded-lg bg-primary text-xs font-bold text-white">
        {props.number}
      </span>
      <p className="text-sm text-on-surface-variant">{props.text}</p>
    </div>
  );
}
