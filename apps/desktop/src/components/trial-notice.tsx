import { invoke } from '@tauri-apps/api/core';
import { useEffect, useLayoutEffect, useRef, useState } from 'react';
import { Button } from '@/components/kit';
import { useToastVisible } from '@/components/kit/toast';
import { useTrialNotice } from '@/providers/trial-notice-provider';
import type { createTrialNotice } from '@/lib/trial-notice';

type State = ReturnType<ReturnType<typeof createTrialNotice>['getSnapshot']>;
type BodyProps = {
  state: State; onCheck: () => void; onAuto: (enabled: boolean) => void; onLater: () => void; onSkip: () => void;
};

const MODAL_SELECTOR = 'dialog[open], [role="dialog"], [aria-modal="true"]';
const releases='https://github.com/xiexiuyu-blip/GitHub-Stars-AI-Tools/releases';

/** 线性解析说明里的 **加粗**，不解析 HTML 或链接，避免裸露星号。 */
function renderPlainSummary(text: string): React.ReactNode {
  const parts: React.ReactNode[] = [];
  let cursor = 0;
  let key = 0;
  while (cursor < text.length) {
    const start = text.indexOf('**', cursor);
    if (start < 0) {
      parts.push(text.slice(cursor));
      break;
    }
    const end = text.indexOf('**', start + 2);
    if (end < 0 || end === start + 2) {
      parts.push(text.slice(cursor));
      break;
    }
    if (start > cursor) parts.push(text.slice(cursor, start));
    parts.push(<strong key={key++}>{text.slice(start + 2, end)}</strong>);
    cursor = end + 2;
  }
  return parts;
}

function ReleaseLink({release, primary = false}:{release?: State['release']; primary?: boolean}) {
  const [failed,setFailed]=useState('');
  const [copied,setCopied]=useState(false);
  const tag=release?.tag;
  const valid=tag && /^v?[0-9]+\.[0-9]+\.[0-9]+$/.test(tag) && tag.replace(/^v/,'')===release.version;
  const url=valid ? releases+'/tag/'+tag : releases;
  const copyUrl = () => {
    void navigator.clipboard?.writeText(url).then(() => {
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1800);
    }, () => {});
  };
  return <>
    <Button size="sm" variant={primary ? 'primary' : 'text'} onClick={()=>void invoke('open_external_url',{url}).then(
      () => { setFailed(''); setCopied(false); }, () => { setFailed(url); setCopied(false); },
    )}>
      {valid?'前往下载':'查看全部发布'}
    </Button>
    {failed===url && (
      <div className="flex flex-wrap items-center gap-2 rounded-lg border border-error/40 bg-error/10 px-2.5 py-1.5 text-xs text-error" role="alert">
        <p className="min-w-0 flex-1 break-all select-text">未能打开浏览器，请复制网址手动访问 {url}</p>
        <Button size="sm" variant="default" className="min-h-7 shrink-0 px-2 text-xs" onClick={copyUrl}>
          {copied ? '已复制' : '复制网址'}
        </Button>
      </div>
    )}
  </>;
}
export function TrialNoticeBody({ state, onCheck, onAuto, onLater, onSkip }: BodyProps) {
  const { release, choice } = state;
  const skipped = choice === 'skipped';
  const idleMessage = state.configured ? '每天最多自动检查一次，也可以手动检查。'
    : state.supported ? '暂未配置更新来源' : '这台电脑暂不支持检查新版，可点「查看全部发布」。';
  return (
    <section aria-label="应用更新" className="space-y-3 rounded-xl border border-outline-variant/30 bg-surface-container-low p-4 text-sm">
      <h4 className="font-body-lg font-semibold">应用更新</h4>
      <dl className="flex flex-wrap gap-x-6 gap-y-1 text-on-surface-variant">
        <div className="flex gap-1"><dt>当前版本：</dt><dd>{state.currentVersion || '读取中'}</dd></div>
        <div className="flex gap-1"><dt>最近检查：</dt><dd>{state.lastCheckedAt == null ? '尚未检查' : new Date(state.lastCheckedAt).toLocaleString('zh-CN')}</dd></div>
      </dl>
      <div className="flex flex-wrap items-center gap-3">
        <Button size="sm" disabled={!state.ready} loading={state.busy} onClick={onCheck} aria-label="检查新版">检查新版</Button>
        <ReleaseLink />
        <label className="inline-flex min-h-8 items-center gap-2">
          <input type="checkbox" disabled={!state.configured} checked={state.configured && state.auto} onChange={e => onAuto(e.currentTarget.checked)} />
          自动检查新版
        </label>
      </div>
      <p role="status" className="text-on-surface-variant">{!state.ready ? '正在读取更新设置…' : state.waiting || state.message || idleMessage}</p>
      {release && (
        <article className="space-y-2 rounded-lg border border-outline-variant/35 bg-surface p-3">
          <h5 className="font-semibold">新版本 {release.version}</h5>
          <time dateTime={release.date} className="text-xs text-on-surface-variant">{release.date}</time>
          <p className="whitespace-pre-line wrap-anywhere">{renderPlainSummary(release.summary)}</p>
          <div className="flex flex-wrap items-center gap-2 font-medium">
            {release.tag ? <ReleaseLink release={release} /> : <span>请通过原试用渠道获取新版</span>}
            {!release.tag && <span aria-hidden="true">。</span>}
            <span>安装前请先备份资料。</span>
          </div>
          <div className="flex flex-wrap gap-2">
            <Button size="sm" disabled={choice !== null} onClick={onLater}>稍后提醒</Button>
            <Button size="sm" variant="text" disabled={skipped} onClick={onSkip}>{skipped ? '已跳过此版本' : '跳过此版本'}</Button>
          </div>
        </article>
      )}
    </section>
  );
}

export function TrialNoticePanel({ fallbackVersion }: { fallbackVersion: string }) {
  const notice = useTrialNotice();
  const ref = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    if (notice?.takeFocus()) {
      ref.current?.scrollIntoView({ block: 'center' });
      ref.current?.focus({ preventScroll: true });
    }
  }, [notice?.visit]);
  if (!notice) return null;
  const { state, controller } = notice;
  return <div tabIndex={-1} ref={ref} aria-label="新版提醒设置">
    <TrialNoticeBody state={state.currentVersion ? state : { ...state, currentVersion: fallbackVersion }} onAuto={controller.setAuto} onCheck={() => void controller.check()}
      onLater={controller.later} onSkip={controller.skip} />
  </div>;
}

export function TrialNoticeToast({ onView }: { onView: () => void }) {
  const notice = useTrialNotice();
  const covered = useToastVisible();
  const [modalOpen, setModalOpen] = useState(false);
  useEffect(() => {
    const syncModal = () => setModalOpen(Boolean(document.querySelector(MODAL_SELECTOR)));
    syncModal();
    const observer = new MutationObserver(syncModal);
    observer.observe(document.body, { childList: true, subtree: true, attributes: true, attributeFilter: ['open', 'role', 'aria-modal'] });
    return () => observer.disconnect();
  }, []);
  const controller = notice?.controller;
  const version = !covered && !modalOpen && notice?.state.prompt ? notice.state.release?.version : undefined;
  useEffect(() => {
    if (!version || !controller) return;
    const presented = () => { if (!document.hidden) controller.presented(version); };
    presented();
    document.addEventListener('visibilitychange', presented);
    return () => document.removeEventListener('visibilitychange', presented);
  }, [controller, version]);
  if (!version || !notice) return null;
  return (
    <aside aria-label="新版提醒" className="shrink-0 border-b border-primary/25 bg-accent/90 px-3 py-1.5 text-sm text-foreground min-[901px]:px-4">
      <div className="flex flex-wrap items-center gap-x-3 gap-y-1.5">
        <p role="status" className="m-0 min-w-0 flex-1 text-xs font-medium text-accent-foreground sm:text-sm">
          发现新版本 <strong>{version}</strong>
        </p>
        <div className="flex flex-wrap items-center gap-1.5">
          {notice.state.release?.tag && <ReleaseLink release={notice.state.release} primary />}
          <Button size="sm" className="min-h-7" onClick={() => { notice.openPanel(); onView(); }}>查看更新</Button>
          <Button size="sm" className="min-h-7" onClick={notice.controller.later}>稍后提醒</Button>
          <Button size="sm" variant="text" className="min-h-7" onClick={notice.controller.skip}>跳过此版本</Button>
          <Button variant="text" size="sm" className="min-h-7 min-w-7 px-1" aria-label="关闭本次提示" title="关闭本次提示"
            onClick={notice.controller.dismiss}><span className="text-base leading-none" aria-hidden>×</span></Button>
        </div>
      </div>
    </aside>
  );
}
