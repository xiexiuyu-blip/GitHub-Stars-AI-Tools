import {useEffect,useEffectEvent,useLayoutEffect,useRef,useState,type RefObject} from 'react';
import {invoke} from '@tauri-apps/api/core';
import {useReader} from '@/hooks/use-reading-language';
import {ToastDock} from '@/components/kit/toast';
import {Button,CoverImage} from '@/components/kit';
import {LocalSources,TrialRecord} from '@/components/library/trial-record';
import {ReadingSegmented} from '@/components/library/reading-segmented';
import {ReadmeRenderer} from '@/components/readme-renderer';
import {describeInvokeError,getLibraryDetail,setLibraryReading} from '@/lib/api';
import type {LibraryDetail,ReadingGroup} from '@/lib/contracts';
import {ReadingCollect} from './reading-collect';
import {onWithdrawal,withdrawn,openDocument,type ReadingDocument,type Ref} from './types';
import {Patches} from './markdown';
import {coverAsset} from './media';
import {useTranslation} from './use-translation';
import {LanguageControl} from './controls';

const position=new Map<string,number>();
export function forgetPositions(){position.clear()}
export function ReadingDialog({source,close}:{source:Ref;close:()=>void}){
  const dialog=useRef<HTMLDialogElement>(null);
  const [doc,set]=useState<ReadingDocument>();
  const [error,warn]=useState('');
  const [attempt,retry]=useState(0);
  const dismiss=useEffectEvent(close);
  useLayoutEffect(()=>{
    const el=dialog.current!;
    const trigger=document.activeElement;
    el.showModal();
    // 提示、编辑按钮消失后焦点可能落到 body。只接管顶层阅读窗的导航键。
    function navigate(event:KeyboardEvent){
      if(event.defaultPrevented||!el.open||!el.matches(':modal'))return;
      const target=event.target;
      if(target!==document.body&&target!==document&&!(target instanceof Node&&el.contains(target)))return;
      if(target instanceof Element&&target.closest('dialog:modal')!==el&&target!==document.body)return;
      if(event.key==='Escape'){
        event.preventDefault();
        if(!event.isComposing&&event.keyCode!==229&&!event.repeat)dismiss();
      }else if(event.key==='Tab'&&!event.isComposing){
        const items=Array.from(el.querySelectorAll<HTMLElement>('button,a[href],input,select,textarea,[tabindex]'))
          .filter(node=>node.tabIndex>=0&&!node.matches(':disabled')&&node.getClientRects().length>0);
        const first=items[0],last=items.at(-1);
        if(!first||!last)return;
        if(!items.includes(document.activeElement as HTMLElement)||document.activeElement===(event.shiftKey?first:last)){
          event.preventDefault();
          (event.shiftKey?last:first).focus();
        }
      }
    }
    window.addEventListener('keydown',navigate);
    return ()=>{
      window.removeEventListener('keydown',navigate);
      el.close();
      if(trigger instanceof HTMLElement&&trigger.isConnected&&!trigger.matches(':disabled')&&trigger.getClientRects().length)
        trigger.focus({preventScroll:true});
    };
  },[]);
  useEffect(()=>{
    let live=true;
    warn('');
    void openDocument(source).then(v=>{if(live)set(v)},e=>{if(live)warn(String(e))});
    return ()=>{live=false}
  },[source,attempt]);
  useEffect(()=>onWithdrawal(ref=>{
    if(withdrawn(ref,source)){
      set(undefined);
      warn('项目公开身份已失效，已停止显示原文和译文。');
    }
  }),[source]);
  return <dialog ref={dialog} className="reader-dialog" aria-modal="true" aria-label="站内项目说明"
    onCancel={e=>{e.preventDefault();close()}}>
    <ToastDock position="dialog"/>
    <header className="reader-heading">
      <Button size="sm" variant="text" onClick={close}>返回列表</Button>
      <strong className="truncate flex-1">{source.fullName}</strong>
      <LanguageControl/>
      <button
        type="button"
        aria-label="关闭"
        title="关闭（Esc）"
        onClick={close}
        className="grid size-8 shrink-0 place-items-center rounded-md text-on-surface-variant hover:bg-surface-container hover:text-foreground"
      >×</button>
    </header>
    {doc?<DocumentView key={doc.documentId} doc={doc}/>:<div className="p-6 text-sm">{error||'正在读取公开项目说明…'}
      {error&&<Button size="sm" onClick={()=>retry(n=>n+1)}>重新读取</Button>}</div>}
  </dialog>;
}

function DocumentView({doc}:{doc:ReadingDocument}){
  const r=useReader()!;
  const content=useRef<HTMLDivElement>(null);
  const plan=useTranslation(doc,content);
  const [library,setLibrary]=useState(doc.libraryId);
  const [detail,setDetail]=useState<LibraryDetail>();
  const [star,state]=useState<'ready'|'confirm'|'pending'|'uncertain'>('ready');
  const [busy,working]=useState(false);
  const repair=star==='pending'||star==='uncertain';
  const [message,say]=useState('');
  const request=useRef(0);
  const href='https://github.com/'+doc.fullName;
  const key=(r.account||'')+'|'+doc.revision;
  useLayoutEffect(()=>{
    const el=content.current!;
    el.scrollTop=position.get(key)??0;
    return ()=>{
      request.current++;
      if(position.size>48)position.clear();
      if(el.isConnected&&el.clientHeight)position.set(key,el.scrollTop)
    }
  },[key]);
  useEffect(()=>{
    if(!library)return;
    let live=true;
    void getLibraryDetail(library).then(v=>{
      if(live&&v.id===library&&v.fullName.toLowerCase()===doc.fullName.toLowerCase()&&v.trial?.accountId===r.account&&v.trial?.repoId===library)setDetail(v)
    }).catch(()=>{if(live)say('本机详情暂未读取，请重新打开项目。')});
    return ()=>{live=false}
  },[library,r.account,doc.fullName]);
  async function save(){
    if(busy||!r.account)return;
    const id=++request.current;
    working(true);say('');
    try{
      const result=await invoke<{status:string;githubStarred:boolean;githubRepositoryId:string;repositoryId?:string;error?:string}>('star_reading_project',{
        documentId:doc.documentId,revision:doc.revision,accountId:r.account,confirmed:true,repair
      });
      if(request.current!==id)return;
      if(result.githubStarred&&result.githubRepositoryId===doc.repoId){
        if(result.status==='imported'&&result.repositoryId===r.account+':'+doc.repoId){
          setLibrary(result.repositoryId);window.dispatchEvent(new Event('discovery-marks'));state('ready')
        }else{
          state('pending');
          if(result.error)say(describeInvokeError(result.error))
        }
      }else{
        if(!repair||result.status==='unstarred')state('ready');
        say(result.error?describeInvokeError(result.error):result.status==='unstarred'?'已核实，当前账号尚未收藏这个项目。':'收藏未完成，请重试。')
      }
    }catch(e){
      if(request.current!==id)return;
      const error=describeInvokeError(e);
      // 首次写入可能已生效。只提供只读核对，不能提前将远端标成已收藏。
      if(!repair)state(error.includes('补本机同步')?'uncertain':'ready');
      say(error)
    }finally{
      if(request.current===id)working(false)
    }
  }
  async function change(group:ReadingGroup){
    if(!detail)return;
    try{await setLibraryReading([detail.id],group);setDetail({...detail,readingGroup:group})}catch{say('保存状态失败，请重试。')}
  }
  const cover=coverAsset(doc);
  return <>
    <div className="reader-meta">
      {library?<strong className="text-primary">已加入资料库</strong>:<>
        <span>公开 GitHub 项目（未在资料库）</span>
        <ReadingCollect doc={doc} onOpen={r.onOpenLocal}/>
        {r.account&&!doc.offline&&(star==='confirm'?<>
          <Button size="sm" disabled={busy} onClick={save}>确认收藏</Button><Button variant="text" size="sm" disabled={busy} onClick={()=>state('ready')}>取消</Button>
        </>:<>{star==='pending'&&<span>GitHub 已收藏，本机还没同步完成。</span>}
          <Button size="sm" disabled={busy} onClick={()=>repair?void save():state('confirm')}>{repair?'补本机同步':'在 GitHub 收藏'}</Button></>)}
      </>}
      <a href={href} className="ml-auto text-primary" target="_blank" rel="noreferrer">打开 GitHub ↗</a>
      {message&&<span role="status">{message}</span>}
    </div>
    <div className="reader-content" ref={content} onScroll={e=>position.set(key,e.currentTarget.scrollTop)}>
      <div className="reader-article">
        {doc.offline&&<div className="reading-info">当前处于离线状态，正在显示本机缓存的项目说明与已译段落。{new Date(doc.fetchedAt*1000).toLocaleString()}</div>}
        {detail?.oneLiner&&<div className="rounded-lg p-3 bg-accent mb-3"><b>中文说明</b> <small>AI 提炼的要点摘要，不等同于完整文档</small><p>{detail.oneLiner}</p></div>}
        <div className="flex flex-wrap gap-2 items-center text-xs text-on-surface-variant">
          <strong className="text-sm text-foreground">{plan.translated&&plan.finished?'项目说明（README）· 中文译文':'项目说明（README）· 原文'}</strong>
          <span className="break-all">{doc.sourcePath} · {doc.ref}</span>
        </div>
        {plan.translated&&<Progress doc={doc} plan={plan}/>}
        <Patches.Provider value={plan.patches}>
          <ReadmeRenderer markdown={doc.originalMarkdown} repositoryFullName={doc.fullName} sourcePath={doc.sourcePath} document={doc} singleTilde={false} className="readme-rendered reader-text"/>
        </Patches.Provider>
        {plan.translated&&plan.started&&plan.queue.length>0&&!Object.keys(plan.failures).length&&r.canPay&&!doc.offline&&<Button size="sm" disabled={!!plan.current} onClick={()=>void plan.run()}>继续翻译下文（还剩 {plan.queue.length} 段）</Button>}
      </div>
      <aside className="reader-aside">
        {cover&&<CoverImage asset={cover} seed={doc.fullName} fit="contain" className="rounded-lg w-full h-32 mb-3"/>}
        {detail&&<div className="mb-4"><ReadingSegmented value={detail.readingGroup} onChange={change}/>
          {detail.trial&&<TrialRecord key={detail.id} initial={detail.trial}/>}<LocalSources detail={detail} open={r.onOpenLocal}/></div>}
        <nav aria-label="项目说明目录"><b>目录</b>{doc.headings.map(h=><button key={h.id} onClick={()=>content.current?.querySelector('#'+CSS.escape(h.originalSlug))?.scrollIntoView({block:'start'})}>{h.title}</button>)}</nav>
      </aside>
    </div>
  </>;
}
function Progress({doc,plan:p}:{doc:ReadingDocument;plan:ReturnType<typeof useTranslation>}){
  const r=useReader()!,e=doc.estimate,total=doc.segments.length;
  const [checking,wait]=useState(false);
  async function refresh(){
    if(checking)return;
    wait(true);
    const ready=await r.reload();
    wait(false);
    if(ready)p.confirm(true);
  }
  const available=r.remaining;
  if(!total||!p.ready)return null;
  return <div className="reader-progress" role="status">
    {p.blocked>0&&<span>已译 {p.finished} / {total} 段，{p.blocked} 段保留原文（无法对应正文，已跳过翻译）。</span>}
    {!p.blocked&&Object.keys(p.failures).length>0&&<span>已译 {p.finished} / {total} 段。</span>}
    {p.current?<>正在翻译第 {p.current} / {total} 段，代码、命令和链接保持原样。<Button size="sm" onClick={()=>r.change(true,true)}>暂停翻译</Button></>:
      !p.queue.length?p.finished===total&&!Object.keys(p.failures).length?<>{'全文已译（共 '+total+' 段）'}
        {!doc.offline&&r.notice&&<>{r.notice[0]}<Button size="sm" onClick={r.configure}>{r.notice[1]}</Button></>}
        {r.canPay&&!doc.offline&&(p.refresh?<><span>用当前模型重新翻译这篇项目说明？预计使用约 {e.refreshTokens} token，按需额度还剩 {available} token。完成前会保留现在的译文。</span>
        <Button size="sm" onClick={()=>void p.run(doc.segments[0],true)}>确认重译</Button><Button size="sm" onClick={()=>p.confirm(false)}>取消</Button></>:<Button size="sm" disabled={checking} onClick={()=>void refresh()}>{checking?'正在核对额度…':'重新翻译'}</Button>)}</>:null:
      doc.offline?'未译段落显示原文。':r.paused?'译文已暂停':r.notice?<>{r.notice[0]}<Button size="sm" onClick={r.configure}>{r.notice[1]}</Button></>:
      !p.started?<><span>还有 {p.queue.length} 段需要翻译，预计使用约 {e.estimatedTokens} token。按需额度还剩 {available} token。按阅读进度分段发送，实际用量以回执为准。</span>
        <Button size="sm" onClick={()=>void p.run()}>开始分段翻译</Button><Button size="sm" variant="text" onClick={()=>p.decline(true)}>只读原文</Button></>:
      <Button size="sm" onClick={()=>void p.run()}>继续翻译下文（还剩 {p.queue.length} 段）</Button>}
    {doc.segments.filter(s=>p.failures[s.id]).map(s=><div key={s.id}>第 {s.order} 段 · 本段暂显示原文（{p.failures[s.id]}）
      <Button size="sm" disabled={!!p.current||!r.canPay} onClick={()=>void p.run(s)}>重试本段</Button></div>)}
  </div>;
}
