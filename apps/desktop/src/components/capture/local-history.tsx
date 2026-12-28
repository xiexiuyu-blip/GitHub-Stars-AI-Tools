import { ReadLink } from '@/features/reading/controls';
import { useState } from 'react';
import type { CaptureEditor } from '@/hooks/use-capture-draft';
import { Button, useToast } from '@/components/kit';
import { Icon } from '@/components/ui/icon';
import { archiveLocal, displayName, emptyDraft, hasLocalInput, starLocal, type useLocalList, type Original } from '@/lib/local-captures';
import { describeInvokeError } from '@/lib/api';
import { cn } from '@/lib/utils';

const searchField = 'min-w-0 rounded-md border border-input bg-card px-2.5 py-1.5 text-sm text-foreground';

function conciseTargetName(label: string): string {
  const idx = label.indexOf('/blob/');
  if (idx < 0) return label;
  const repo = label.slice(0, idx);
  const tail = label.slice(idx + 6).split('/').pop();
  return tail ? `${repo} · ${tail}` : label;
}

export function LocalHistory({ editor, list, account, onOpenRepository, busy, setBusy, onEdit, refreshAccount, hideHeader = false, hideArchiveToggle = false }: {
  editor: CaptureEditor; list: ReturnType<typeof useLocalList>; account?: string;
  onOpenRepository?: (id:string) => void;
  busy: boolean; setBusy: (v: boolean) => void;
  onEdit: () => void; refreshAccount: () => void;
  hideHeader?: boolean;
  hideArchiveToggle?: boolean;
}) {
  const {draft,change}=editor;
  const active=hasLocalInput(draft);
  const toast=useToast();
  const [expanded,expand]=useState<Record<string,boolean>>({});
  const [done, setDone] = useState<Record<string,boolean>>({});
  const [pending, setPending] = useState<Record<string,boolean>>({});
  function edit(row: Original) {
    change({...emptyDraft(),supplement:{name:displayName(row),targets:row.targets},
      sourceId:row.id,revision:row.revision,title:row.title,body:row.body,
      note:row.note,channel:row.channel,sourceUrl:row.sourceUrl});
    onEdit();
  }
  async function archive(row:Original) {
    try {await archiveLocal(row.id,!row.archived); list.refresh();}
    catch(reason){toast.show({tone:'error', title:describeInvokeError(reason)});}
  }
  async function star(id:string) {
    if(!account || busy)return;
    setBusy(true);
    try {
      const state=await starLocal(account,id,!!pending[id]);
      setDone(old=>({...old,[id]:state.done}));
      setPending(old=>({...old,[id]:state.repair}));
      toast.show({title:state.message, tone:state.done?'success':state.repair?'warning':'error'});
      list.refresh();
      refreshAccount();
    } catch(reason) {toast.show({tone:'error', title:describeInvokeError(reason)});}
    finally {setBusy(false);}
  }
  return <>
    {!hideHeader ? (
      <div className="flex shrink-0 flex-wrap items-center gap-2 text-sm">
        <strong>本机收集箱</strong>
        {list.target ? <>
          <span>推荐出处 · {list.target.label}（含归档）</span>
          <Button size="sm" onClick={()=>list.origins()}>返回本机列表</Button>
        </> : <>
        <input className={searchField+' flex-1'} aria-label="查找本机资料" placeholder="搜标题、原文、备注或工具" value={list.keyword} onChange={e=>list.search(e.target.value)}/>
        {!hideArchiveToggle && <Button size="sm" aria-pressed={list.archived} onClick={()=>list.toggle(!list.archived)}>{list.archived?'返回本机列表':'已归档'}</Button>}
        </>}
      </div>
    ) : list.target ? (
      <div className="flex shrink-0 flex-wrap items-center gap-2 border-b border-muted bg-surface-container-low px-4 py-2 text-sm">
        <span>推荐出处 · {list.target.label}（含归档）</span>
        <Button size="sm" onClick={()=>list.origins()}>返回本机列表</Button>
      </div>
    ) : null}
    {list.failed && <div className="px-4 py-2"><Button size="sm" onClick={list.refresh}>重新读取本机资料</Button></div>}
    {!list.failed && !list.rows.length && (list.keyword||!account||list.archived||list.target) && <p className="px-4 py-6 text-center text-sm text-on-surface-variant">这里还没有匹配的本机资料。</p>}
    <div className="divide-y divide-muted">
    {list.rows.map(row=>{
      const editingThis = draft.sourceId === row.id;
      const meta = [row.platform, row.channel, row.sourceUrl].filter(Boolean).join(' · ');
      return <article key={row.id} className={cn('shrink-0 bg-card px-4 py-3 text-sm break-words transition-colors', editingThis && 'border-l-2 border-l-primary bg-accent/25')}>
        <div className="flex flex-wrap items-start gap-2">
          <Icon name={expanded[row.id] ? 'expand_more' : 'chevron_right'} size={15} className="mt-1 shrink-0 text-on-surface-variant" />
          <details className="min-w-0 flex-1" onToggle={event=>{const open=event.currentTarget.open;expand(state=>({...state,[row.id]:open}));}}>
            <summary className="cursor-pointer list-none truncate font-medium text-foreground [&::-webkit-details-marker]:hidden">{displayName(row)}</summary>
            {row.body ? <p className="my-2 whitespace-pre-wrap break-words rounded-md bg-surface-container-low p-2.5 text-[13px] leading-relaxed">{row.body}</p> : null}
            {meta ? <p className="break-words text-xs text-on-surface-variant">{meta}</p> : null}
            {row.projectUrls.filter(url=>!row.body.includes(url)).map(url=>
              <p className="break-words text-xs text-on-surface-variant" key={url}>原项目地址 · {url}</p>)}
            {row.note ? <p className="mt-1 whitespace-pre-wrap text-xs text-foreground">{row.note}</p> : null}
            {expanded[row.id] && (!account ? <p className="mt-2 text-xs text-on-surface-variant">本机收集项：这里保存原帖与收集备注。连接 GitHub 并收藏同步进「资料库」后，可标记试用状态、写试用结论和加个人标签。</p>
              : row.targets.some(t => t.kind === '项目' && !t.repositoryId) && <p className="mt-2 text-xs text-on-surface-variant">仅存本机：还未同步进当前账号的「资料库」，暂不能记试用结论和个人标签；想长期跟进可点「在 GitHub 收藏」，或点「编辑备注」更新本机记录。</p>)}
          </details>
          {row.archived && <span className="shrink-0 rounded bg-muted px-1.5 py-0.5 text-[11px] font-normal text-on-surface-variant">已归档</span>}
          {editingThis && <span className="shrink-0 rounded bg-accent px-1.5 py-0.5 text-[11px] font-medium text-accent-foreground">正在编辑</span>}
          <div className="flex shrink-0 flex-wrap items-center gap-1.5">
            {!row.archived && <Button size="sm" disabled={active||busy} onClick={()=>edit(row)}>编辑备注</Button>}
            <Button size="sm" className="border-input text-foreground hover:bg-surface-container" disabled={busy||!!draft.sourceId} onClick={()=>void archive(row)}>{row.archived?'恢复':'归档'}</Button>
          </div>
        </div>
        {row.targets.map(t=><div key={t.id} className="mt-2 flex flex-wrap items-center gap-2 text-xs">
          <a href={t.url} target="_blank" rel="noreferrer" title={t.label} className="break-words text-primary hover:underline">{t.kind} · {conciseTargetName(t.label)}</a>
          <Button size="sm" variant="text" className="h-7 px-1.5 text-xs" onClick={()=>list.origins(t)}>推荐出处 {t.origins} 条</Button>
          {t.kind==='项目'&&!row.archived&&<ReadLink name={t.label} id={t.repositoryId}/>}
          {account && t.repositoryId && !row.archived && onOpenRepository && <Button variant="text" size="sm" className="h-7 px-1.5 text-xs" onClick={() => t.repositoryId && onOpenRepository(t.repositoryId)}>查看资料库详情</Button>}
          {account && t.kind==='项目' && !row.archived && <Button size="sm" disabled={busy||done[t.id]} onClick={()=>void star(t.id)}>{done[t.id]?'已在 GitHub 收藏':pending[t.id]?'补本机同步':'在 GitHub 收藏'}</Button>}
        </div>)}
      </article>;
    })}
    </div>
    {(list.offset>0 || list.rows.length===20) && <div className="flex gap-3 border-t border-muted px-4 py-2.5 text-sm">
      {list.offset>0 && <Button size="sm" onClick={()=>list.page(list.offset-20)}>上一页本机资料</Button>}
      {list.rows.length===20 && <Button size="sm" onClick={()=>list.page(list.offset+20)}>下一页本机资料</Button>}
    </div>}
  </>;
}
