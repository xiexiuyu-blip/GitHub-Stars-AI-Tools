import { invoke } from '@tauri-apps/api/core';
import { useState } from 'react';
import { useEffect, useLayoutEffect, useRef } from 'react';
import { Button } from '@/components/kit';
import { useToastVisible } from '@/components/kit/toast';
import { useTrialNotice } from '@/providers/trial-notice-provider';
import type { createTrialNotice } from '@/lib/trial-notice';

type State = ReturnType<ReturnType<typeof createTrialNotice>['getSnapshot']>;
type BodyProps = {
  state: State; onCheck: () => void; onAuto: (enabled: boolean) => void; onLater: () => void; onSkip: () => void;
};

const releases='https://github.com/xiexiuyu-blip/GitHub-Stars-AI-Tools/releases';
function ReleaseLink({release}:{release?: State['release']}) {
  const [failed,setFailed]=useState('');
  const tag=release?.tag;
  const valid=tag && /^v?[0-9]+\.[0-9]+\.[0-9]+$/.test(tag) && tag.replace(/^v/,'')===release.version;
  const url=valid ? releases+'/tag/'+tag : releases;
  return <>
    <Button size="sm" variant="text" onClick={()=>void invoke('open_external_url',{url}).then(
      () => setFailed(''), () => setFailed(url),
    )}>
      {valid?'前往下载':'查看全部发布'}
    </Button>
    {failed===url && <p className="break-all select-text" role="alert">未能打开浏览器，请复制网址手动访问 {url}</p>}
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
          <p className="whitespace-pre-line wrap-anywhere">{release.summary}</p>
          <p className="font-medium">{release.tag ? <ReleaseLink release={release} /> : <span>请通过原试用渠道获取新版</span>}<span>安装前请先备份资料。</span></p>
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
  const controller = notice?.controller;
  const version = !covered && notice?.state.prompt ? notice.state.release?.version : undefined;
  useEffect(() => {
    if (!version || !controller) return;
    const presented = () => { if (!document.hidden) controller.presented(version); };
    presented();
    document.addEventListener('visibilitychange', presented);
    return () => document.removeEventListener('visibilitychange', presented);
  }, [controller, version]);
  if (!version || !notice) return null;
  return (
    <aside aria-label="新版提醒" className="fixed right-3 bottom-[72px] z-40 max-w-[calc(100%-1.5rem)] space-y-2 rounded-xl border border-card-border bg-surface p-3 text-sm shadow-lg min-[901px]:bottom-4">
      <div className="flex items-center justify-between gap-3">
        <p role="status">有可领取的新版 <strong>{version}</strong></p>
        <Button variant="text" size="sm" aria-label="关闭本次提示" title="关闭本次提示"
          onClick={notice.controller.dismiss}><span className="text-lg" aria-hidden>×</span></Button>
      </div>
      <div className="flex flex-wrap gap-2">
        {notice.state.release?.tag && <ReleaseLink release={notice.state.release} />}
        <Button size="sm" onClick={() => { notice.openPanel(); onView(); }}>查看更新</Button>
        <Button size="sm" onClick={notice.controller.later}>稍后提醒</Button>
        <Button size="sm" variant="text" onClick={notice.controller.skip}>跳过此版本</Button>
      </div>
    </aside>
  );
}
