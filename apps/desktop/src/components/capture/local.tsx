import type { CaptureEditor } from '@/hooks/use-capture-draft';
import { useState, type ReactNode } from 'react';
import { Button, useToast } from '@/components/kit';
import { archiveLocal, emptyDraft, saveLocal, starLocal, useLocalList, useLocalPreview, type LocalDraft, type Original } from '@/lib/local-captures';
import { describeInvokeError } from '@/lib/api';

const field = 'min-w-0 rounded-md border border-input bg-card px-2 py-1.5 text-sm';
export function LocalCapture({ editor, account, busy, setBusy, children, onEdit, refreshAccount }: {
  editor: CaptureEditor; account?: string;
  busy: boolean; setBusy: (v: boolean) => void; children: ReactNode;
  onEdit: () => void; refreshAccount: () => void;
}) {
  const {draft,change,error}=editor;
  const toast = useToast();
  const active = Boolean(draft.body.trim() || draft.sourceUrl || draft.sourceId);
  const preview = useLocalPreview(draft,active);
  const list = useLocalList(editor.revision);
  const [collapsed, fold] = useState(false);
  const [done, setDone] = useState<Record<string,boolean>>({});
  const [pending, setPending] = useState<Record<string,boolean>>({});
  function update(fields: Partial<LocalDraft>) {
    change({...draft,...fields,requestId:crypto.randomUUID()});
  }
  function edit(row: Original) {
    change({...emptyDraft(),sourceId:row.id,revision:row.revision,title:row.title,body:row.body,
      note:row.note,channel:row.channel,sourceUrl:row.sourceUrl});
    fold(false);
    onEdit();
  }
  const selected = preview.rows.filter(t=>draft.selected.includes(t.id)).map(t=>t.id);
  async function save() {
    if (busy || preview.loading || preview.failed || !editor.begin()) return;
    setBusy(true);
    try {
      await saveLocal({...draft,selected});
      if(!editor.complete())return;
      fold(false);
      list.search('');
      list.toggle(false);
      list.refresh();
      toast.show({title:'已保存到本机'});
    } catch (reason) { editor.fail(reason); }
    finally {setBusy(false);}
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
    {editor.recoverable>0 && <div className="text-sm" role="status">
      有 {editor.recoverable} 份草稿尚未确认保存。
      <Button disabled={active||!!draft.title||!!draft.note} size="sm" onClick={editor.recover}>恢复未保存的草稿</Button>
    </div>}
    {active && <button type="button" className="self-start text-xs text-primary" aria-expanded={!collapsed}
      onClick={()=>fold(!collapsed)}>{collapsed?'展开原文':'折叠原文'}</button>}
    <div hidden={active && collapsed} className="shrink-0">
      {children}
      {active && <div className="mt-2 grid grid-cols-2 gap-2">
        <input disabled={busy} className={field} aria-label="本机标题" placeholder="标题（可选）" value={draft.title} onChange={e=>update({title:e.target.value})}/>
        <input disabled={busy} className={field} aria-label="推荐出处" placeholder="原帖链接（可选）" value={draft.sourceUrl} onChange={e=>update({sourceUrl:e.target.value,manualSource:true,selected:[]})}/>
        {draft.sourceUrl && <label className="col-span-2 text-xs"><input type="checkbox" checked={draft.readLater} disabled={busy}
          onChange={e=>update({readLater:e.target.checked})}/> 将原帖列为「稍后读」候选</label>}
      </div>}
    </div>
    {active && <div className="shrink-0 rounded-lg border border-border bg-card text-sm">
      {preview.failed ? <Button size="sm" onClick={preview.retry}>核对原帖地址，重试提取</Button> :
        <div aria-label="本机候选" className="max-h-[28vh] overflow-auto">
          {preview.rows.map(t=><label key={t.id} className="flex items-center gap-2 border-b border-border p-2 break-all">
            <input type="checkbox" disabled={busy} checked={selected.includes(t.id)}
              onChange={e=>update({selected:e.target.checked?[...selected,t.id]:selected.filter(id=>id!==t.id)})}/>
            {t.kind} · {t.label} {t.origins>0 && ' · 将追加推荐出处'}
          </label>)}
        </div>}
      <div className="sticky bottom-0 flex flex-wrap items-center gap-2 bg-card p-2">
        <Button variant="primary" size="sm" disabled={busy||preview.loading||preview.failed} onClick={()=>void save()}>
          保存到本机（已选 {selected.length} 项）
        </Button>
        <span className="text-xs text-on-surface-variant">{draft.sourceId?'补充原文，保留已有出处':'保留原文，不上传，不调用 AI'}</span>
        {draft.sourceId && <Button size="sm" disabled={busy} onClick={()=>{change(emptyDraft());fold(false);}}>取消补充</Button>}
        {error && <span role="alert" className="text-error">{error}，请重试</span>}
      </div>
    </div>}
    <div className="flex shrink-0 flex-wrap items-center gap-2 text-sm">
      <strong>本机收集箱</strong>
      {list.target ? <>
        <span>推荐出处 · {list.target.label}（含归档）</span>
        <button type="button" onClick={()=>list.origins()}>返回本机列表</button>
      </> : <>
      <input className={field+' flex-1'} aria-label="查找本机资料" placeholder="搜标题、原文、备注或工具" value={list.keyword} onChange={e=>list.search(e.target.value)}/>
      <button type="button" aria-pressed={list.archived} onClick={()=>list.toggle(!list.archived)}>{list.archived?'返回本机列表':'本机归档'}</button>
      </>}
    </div>
    {list.failed && <Button onClick={list.refresh}>重新读取本机资料</Button>}
    {!list.failed && !list.rows.length && (list.keyword||!account||list.archived||list.target) && <p className="text-sm">这里还没有匹配的本机资料。</p>}
    {list.rows.map(row=><article key={row.id} className="shrink-0 rounded-lg border border-border bg-card p-3 text-sm break-words">
      {row.archived && <span className="text-xs">已归档</span>}
      <details><summary className="cursor-pointer font-medium">{row.title||row.body.split('\n')[0].slice(0,80)||row.sourceUrl}</summary>
        <p className="my-2 whitespace-pre-wrap break-all">{row.body}</p>
        <p className="break-all">{row.platform} · {row.channel} · {row.sourceUrl}</p>
        {row.projectUrls.filter(url=>!row.body.includes(url)).map(url=>
          <p className="break-all" key={url}>原项目地址 · {url}</p>)}
        <p className="whitespace-pre-wrap">{row.note}</p>
      </details>
      {row.targets.map(t=><div key={t.id} className="mt-2 flex flex-wrap items-center gap-2">
        <a href={t.url} target="_blank" rel="noreferrer" className="break-all text-primary">{t.kind} · {t.label}</a>
        <button type="button" onClick={()=>list.origins(t)}>推荐出处 {t.origins} 条</button>
        {account && t.kind==='项目' && !row.archived && <Button size="sm" disabled={busy||done[t.id]} onClick={()=>void star(t.id)}>{done[t.id]?'已在 GitHub 收藏':pending[t.id]?'补本机同步':'在 GitHub 收藏'}</Button>}
      </div>)}
      <div className="mt-2 flex gap-3 text-xs text-primary">
        {!row.archived && <button type="button" disabled={active||busy} onClick={()=>edit(row)}>补充正文或备注</button>}
        <button type="button" disabled={busy||!!draft.sourceId} onClick={()=>void archive(row)}>{row.archived?'恢复本机条目':'归档本机条目'}</button>
      </div>
    </article>)}
    {(list.offset>0 || list.rows.length===20) && <div className="flex gap-3 text-sm">
      {list.offset>0 && <button onClick={()=>list.page(list.offset-20)}>上一页本机资料</button>}
      {list.rows.length===20 && <button onClick={()=>list.page(list.offset+20)}>下一页本机资料</button>}
    </div>}
  </>;
}
