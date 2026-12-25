import { ReadLink, Description } from '@/features/reading/controls';
import { useState } from 'react';
import type { CaptureEditor } from '@/hooks/use-capture-draft';
import { Button, useToast } from '@/components/kit';
import { archiveLocal, displayName, emptyDraft, hasLocalInput, starLocal, type useLocalList, type Original } from '@/lib/local-captures';
import { describeInvokeError } from '@/lib/api';

const searchField = 'min-w-0 rounded-md border border-input bg-card px-2 py-1.5 text-sm';

export function LocalHistory({ editor, list, account, onOpenRepository, busy, setBusy, onEdit, refreshAccount }: {
  editor: CaptureEditor; list: ReturnType<typeof useLocalList>; account?: string;
  onOpenRepository?: (id:string) => void;
  busy: boolean; setBusy: (v: boolean) => void;
  onEdit: () => void; refreshAccount: () => void;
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
    catch(reason){toast.show({title:describeInvokeError(reason)});}
  }
  async function star(id:string) {
    if(!account || busy)return;
    setBusy(true);
    try {
      const state=await starLocal(account,id,!!pending[id]);
      setDone(old=>({...old,[id]:state.done}));
      setPending(old=>({...old,[id]:state.repair}));
      toast.show({title:state.message});
      list.refresh();
      refreshAccount();
    } catch(reason) {toast.show({title:describeInvokeError(reason)});}
    finally {setBusy(false);}
  }
  return <>
    <div className="flex shrink-0 flex-wrap items-center gap-2 text-sm">
      <strong>本机收集箱</strong>
      {list.target ? <>
        <span>推荐出处 · {list.target.label}（含归档）</span>
        <Button size="sm" onClick={()=>list.origins()}>返回本机列表</Button>
      </> : <>
      <input className={searchField+' flex-1'} aria-label="查找本机资料" placeholder="搜标题、原文、备注或工具" value={list.keyword} onChange={e=>list.search(e.target.value)}/>
      <Button size="sm" aria-pressed={list.archived} onClick={()=>list.toggle(!list.archived)}>{list.archived?'返回本机列表':'本机归档'}</Button>
      </>}
    </div>
    {list.failed && <Button onClick={list.refresh}>重新读取本机资料</Button>}
    {!list.failed && !list.rows.length && (list.keyword||!account||list.archived||list.target) && <p className="text-sm">这里还没有匹配的本机资料。</p>}
    {list.rows.map(row=><article key={row.id} className="shrink-0 rounded-lg border border-border bg-card p-3 text-sm break-words">
      {row.archived && <span className="text-xs">已归档</span>}
      <details onToggle={event=>{const open=event.currentTarget.open;expand(state=>({...state,[row.id]:open}));}}><summary className="cursor-pointer font-medium">{displayName(row)}</summary>
        <p className="my-2 whitespace-pre-wrap break-all">{row.body}</p>
        <p className="break-all">{row.platform} · {row.channel} · {row.sourceUrl}</p>
        {row.projectUrls.filter(url=>!row.body.includes(url)).map(url=>
          <p className="break-all" key={url}>原项目地址 · {url}</p>)}
        <p className="whitespace-pre-wrap">{row.note}</p>
        {expanded[row.id] && (!account ? <p className="mt-2 text-xs text-on-surface-variant">本机收集项：这里保存原帖与收集备注。连接 GitHub 并收藏同步进「资料库」后，可标记试用状态、写试用结论和加个人标签。</p>
          : row.targets.some(t => t.kind === '项目' && !t.repositoryId) && <p className="mt-2 text-xs text-on-surface-variant">仅存本机：还未同步进当前账号的「资料库」，暂不能记试用结论和个人标签；想长期跟进可点「在 GitHub 收藏」，或点「补充正文或备注」更新本机记录。</p>)}
      </details>
      {row.targets.map(t=><div key={t.id} className="mt-2 flex flex-wrap items-center gap-2">
        <a href={t.url} target="_blank" rel="noreferrer" className="break-all text-primary">{t.kind} · {t.label}</a>
        <Button size="sm" variant="text" onClick={()=>list.origins(t)}>推荐出处 {t.origins} 条</Button>
        {t.kind==='项目'&&!row.archived&&<ReadLink name={t.label} id={t.repositoryId}/>}
        {account && t.repositoryId && !row.archived && onOpenRepository && <Button variant="text" size="sm" onClick={() => t.repositoryId && onOpenRepository(t.repositoryId)}>查看资料库详情</Button>}
        {account && t.kind==='项目' && !row.archived && <Button size="sm" disabled={busy||done[t.id]} onClick={()=>void star(t.id)}>{done[t.id]?'已在 GitHub 收藏':pending[t.id]?'补本机同步':'在 GitHub 收藏'}</Button>}
      </div>)}
      <div className="mt-2 flex flex-wrap gap-2">
        {!row.archived && <Button size="sm" disabled={active||busy} onClick={()=>edit(row)}>补充正文或备注</Button>}
        <Button size="sm" disabled={busy||!!draft.sourceId} onClick={()=>void archive(row)}>{row.archived?'恢复本机条目':'归档本机条目'}</Button>
      </div>
    </article>)}
    {(list.offset>0 || list.rows.length===20) && <div className="flex gap-3 text-sm">
      {list.offset>0 && <Button size="sm" onClick={()=>list.page(list.offset-20)}>上一页本机资料</Button>}
      {list.rows.length===20 && <Button size="sm" onClick={()=>list.page(list.offset+20)}>下一页本机资料</Button>}
    </div>}
  </>;
}
