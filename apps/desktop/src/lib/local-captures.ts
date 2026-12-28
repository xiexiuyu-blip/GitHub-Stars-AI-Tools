import { invoke } from '@tauri-apps/api/core';
import { useEffect, useState } from 'react';

export const LOCAL_HELP = '不连账号也能在「收集」粘贴链接或推荐帖，提取项目并留住出处；连接 GitHub 后还能同步收藏到「资料库」。';
export type Target = import('./contracts').CaptureMatch & { blockedReason?:string; repositoryId?:string; id: string; label: string; kind: string; url: string; origins: number };
export type Original = {
  id: string; revision: number; title: string; body: string; sourceUrl: string;
  archived: boolean; platform: string; channel: string; note: string; targets: Target[]; projectUrls: string[];
};
export type LocalDraft = {
  examplePending?: boolean; manualPick?:boolean; accountPick?:string[]; previewStamps?: Record<string,string>;
  supplement?: { name: string; targets: Target[] };
  manualSource?: boolean; title: string; sourceUrl: string; sourceId?: string; revision?: number;
  body: string; channel: string; note: string; readLater: boolean; selected: string[]; requestId: string;
};
export function emptyDraft(): LocalDraft {
  return { title: '', sourceUrl: '', body: '', channel: '其他', note: '', readLater: false, selected: [], requestId: crypto.randomUUID() };
}
export function displayName(row: Original) {
  return row.title || row.body.trim().split('\n')[0].slice(0,80) || row.sourceUrl;
}
export function hasLocalInput(draft: LocalDraft) {
  return Boolean(draft.body.trim() || draft.sourceUrl || draft.sourceId);
}
export type CaptureReceipt={id:string;archived:boolean;duplicate:boolean};
export function saveLocal(draft: LocalDraft) {
  // 原关联只是界面快照，保存时只发送本次新增的候选 ID。
  const { examplePending: _example, supplement: _supplement, manualSource: _manual, ...request } = draft;
  return invoke<CaptureReceipt>('save_local_capture', { request });
}
const preview = (request: LocalDraft) => invoke<Target[]>('preview_local_capture', { request });
export function archiveLocal(id: string, archived: boolean) {
  return invoke<void>('archive_local_capture', { id, archived });
}
export async function saveDiscovery(fullName: string, htmlUrl: string, githubRepositoryId?: string) {
  if (githubRepositoryId != null && !/^[1-9][0-9]*$/.test(githubRepositoryId)) throw Error('请核对项目身份。');
  const request = { ...emptyDraft(), ...(githubRepositoryId ? {githubRepositoryId} : {}), title: fullName, body: htmlUrl || 'https://github.com/' + fullName, channel: '发现' };
  const [repo] = await preview(request);
  if (repo?.kind !== '项目' || repo.label.toLowerCase() !== fullName.toLowerCase()) throw Error('请核对项目地址。');
  if (githubRepositoryId && repo.repositoryId && repo.repositoryId.split(':').at(-1) !== githubRepositoryId)
    throw Error('项目身份已变化，请重新打开项目。');
  const receipt=await saveLocal({...request, requestId:'discover-'+repo.id, selected:[repo.id]});
  if (!receipt?.id || typeof receipt.archived!=='boolean' || typeof receipt.duplicate!=='boolean')
    throw Error('未能确认收集结果，请查看本机收集箱。');
  return {...repo,receipt};
}
export async function starLocal(accountId: string, targetId: string, repair: boolean) {
  const reply = await invoke<{status: string; error?: string; githubStarred: boolean}>('star_local_repository', {accountId, targetId, repair});
  if (reply.status === 'imported') return {message: '已在 GitHub 收藏，已入资料库', repair: false, done: true};
  if (reply.status === 'unstarred') return {message: 'GitHub 已取消收藏，本机原文仍保留', repair: false, done: false};
  if (reply.status === 'starred_pending_sync' || reply.githubStarred) return {message: '已收藏，请补本机同步', repair: true, done: false};
  return {message: reply.error || '请核对收藏状态后重试', repair, done: false};
}

export function useLocalPreview(draft: LocalDraft, active: boolean) {
  const [retry, setRetry] = useState(0);
  const [state, set] = useState<{key: string; rows: Target[]; failed?: boolean}>();
  const { body, sourceUrl, sourceId, readLater } = draft;
  const key = JSON.stringify([body, sourceUrl, sourceId, readLater, retry]);
  useEffect(() => {
    if (!active) return;
    let current = true;
    const timer = setTimeout(() => {
      preview({...emptyDraft(), body, sourceId, sourceUrl, readLater}).then(rows => {
        if (current) set({key, rows: rows ?? []});
      }).catch(() => { if (current) set({key, rows: [], failed: true}); });
    }, 150);
    return () => { current = false; clearTimeout(timer); };
  }, [active, body, sourceUrl, sourceId, readLater, key]);
  return { rows: state?.key === key ? state.rows : [], failed: state?.key === key && state.failed,
    loading: state?.key !== key, retry: () => setRetry(n => n + 1) };
}
export function useLocalList(revision:number) {
  const [target,selectTarget]=useState<Target>();
  const targetId=target?.id;
  const [keyword, search] = useState('');
  const [archived, toggle] = useState(false);
  const [offset, page] = useState(0);
  const [reload, refresh] = useState(0);
  const [rows, set] = useState<Original[]>([]);
  const [failed, fail] = useState(false);
  useEffect(() => {
    let current = true;
    fail(false);
    set([]);
    const timer = setTimeout(() => {
      invoke<Original[]>('list_local_captures', { keyword, archived, offset, targetId }).then(items => {
        if (current) set(items);
      }).catch(() => { if (current) fail(true); });
    }, 100);
    return () => { current = false; clearTimeout(timer); };
  }, [keyword, archived, offset, reload, targetId, revision]);
  return {keyword, archived, offset, page, rows, failed,target,
    origins: (t?:Target)=>{page(0);search('');toggle(false);selectTarget(t);},
    search: (s:string) => {page(0); selectTarget(undefined); search(s);},
    toggle: (v:boolean) => {page(0); toggle(v);},
    refresh: () => refresh(n => n+1)};
}
