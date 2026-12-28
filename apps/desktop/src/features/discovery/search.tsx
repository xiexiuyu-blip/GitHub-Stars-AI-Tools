import { useEffect,useRef,useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { Button,Card } from '@/components/kit';
import { requiredKeys,requiredChecks,Conditions,type Plan,Proof,stateOf } from './conditions';
import { anchor,fromRemote,Results,type CardActions,type RemoteRow,type View,useAnchor } from './results';
import {onWithdrawal,withdrawn} from '@/features/reading/types';
import {useReader} from '@/hooks/use-reading-language';

type Reply={items:RemoteRow[];notice?:string;automatic:boolean;ticket:string};
type Snapshot={plan:Plan;ticket:string;items:RemoteRow[];query:string;view:View;point?:ReturnType<typeof anchor>;time:number;filter:boolean};
const unavailable='搜索条件已保留，暂时没能从 GitHub 取回结果。';
const sent='AI 请求已发出，没能生成可用条件，可能产生费用。可以改用关键词搜索。';
function ranked(items:RemoteRow[],p:Plan){
 const verify=requiredChecks(p);
 const recent=p.preferences.some(x=>/活跃|维护|更新|近期/.test(x));
 function score(row:RemoteRow){
  const raw=[row.fullName,row.description,...row.topics].join(' ').toLowerCase();
  return p.preferences.reduce((n,w)=>n+Number(raw.includes(w.toLowerCase())||w.includes('中文')&&/[一-龥]/.test(raw)),0);
 }
 return items.map(r=>({...r,checks:verify(r.checks)})).sort((a,b)=>
   stateOf(a.checks)-stateOf(b.checks)||score(b)-score(a)||(recent?(b.pushedAt??'').localeCompare(a.pushedAt??''):0))
}
function stop(id:string){if(id)void invoke('cancel_discovery',{requestId:id}).catch(()=>{})}
type Props={actions:CardActions;visible:boolean;view:(v:View)=>void;hide:(on:boolean)=>void;basic:()=>void};
export function PublicSearch({actions,visible,view,hide,basic}:Props){
 const reader=useReader();
 const [text,type]=useState(''),[follow,edit]=useState('');
 const [state,show]=useState<Snapshot>(),[history,remember]=useState<Snapshot[]>([]);
 const [pending,delay]=useState<RemoteRow[]>(),[failed,retry]=useState<Plan>();
 const [error,warn]=useState(''),[busy,work]=useState(''),[proof,checking]=useState(false);
 const live=useRef('');
 const {root,back,save}=useAnchor();
 const timedOut=!!state&&Date.now()-state.time>=3600000;
 useEffect(()=>()=>{stop(live.current);live.current=''},[]);
 function interrupt(){
   stop(live.current);live.current='';work('');checking(false);delay(undefined);retry(undefined);warn('');
 }
 useEffect(()=>onWithdrawal(ref=>{
   interrupt();
   const prune=(s:Snapshot)=>({...s,items:s.items.filter(row=>!withdrawn(ref,row))});
   show(s=>s&&prune(s));
   remember(list=>list.map(prune));
 }),[]);
 function snapshot(){
   if(state)remember(prev=>[...prev.slice(-9),{...state,view:actions.view,filter:actions.hideMine,point:anchor(root.current)}])
 }
 function undo(){
   const last=history.at(-1);if(!last)return;
   interrupt();remember(h=>h.slice(0,-1));show(last);type(last.query);edit('');
   view(last.view);hide(last.filter);back(last.point);
 }
 function refilter(plan:Plan){
   if(!state)return;
   snapshot();interrupt();save();show({...state,plan,items:ranked(state.items,plan)})
 }
 async function inspect(s:Snapshot,repoId?:string,older=false){
   if(proof&&repoId)return;
   if(Date.now()-s.time>=3600000){warn('当前快照已过期，请按当前条件重新搜索。');return}
   const requestId=crypto.randomUUID();live.current=requestId;checking(true);
   try{
     const result=await invoke<Reply>('verify_public_projects',{request:{requestId,ticket:s.ticket,repoId,older,confirmed:true}});
     if(live.current!==requestId||s.ticket!==result.ticket)return;
     const rows=repoId?s.items.map(r=>r.repoId===repoId?result.items.find(v=>v.repoId===repoId)??r:r):result.items;
     const next=ranked(rows,s.plan);
     if(result.notice)warn(result.notice);
     if(root.current&&root.current.scrollTop>0){
       save();
       const index=new Map(next.map(r=>[r.repoId,r]));
       show({...s,items:s.items.map(r=>index.get(r.repoId)??r)});
       if(next.some((r,i)=>r.repoId!==s.items[i]?.repoId))delay(next)
     }else show({...s,items:next});
   }catch(e){if(live.current===requestId)warn(String(e))}
   finally{if(live.current===requestId){checking(false);live.current=''}}
 }
 async function submit(input:string,append:boolean,confirmed?:Plan){
   if(busy||(!input.trim()&&!confirmed))return;
   interrupt();
   const requestId=crypto.randomUUID();live.current=requestId;
   work(confirmed?'正在搜索公开项目…':'正在拆解条件并检索…');
   let plan=confirmed;
   try{
    if(!plan){
      plan=await invoke<Plan>('discover_intent',{text:input.trim(),previous:append?state?.plan:null,requestId,confirmed:true});
      reader?.reload();
    }
    if(live.current!==requestId)return;
    const result=await invoke<Reply>('search_public_projects',{conditions:plan,requestId,confirmed:true});
    if(live.current!==requestId)return;
    snapshot();
    const next:Snapshot={plan,query:append||confirmed?state?.query??text:text,items:ranked(result.items,plan),ticket:result.ticket,time:Date.now(),view:actions.view,filter:actions.hideMine};
    show(next);edit('');work('');back({name:undefined,y:0,offset:0});
    if(result.notice)warn(result.notice);
    live.current='';
    if(result.automatic)void inspect(next);
   }catch(e){
    if(live.current!==requestId)return;
    const message=e instanceof Error?e.message:String(e);
    work('');live.current='';
    if(plan){retry(plan);warn(message.includes('GitHub')?message:unavailable)}
    else{reader?.reload();warn(message.startsWith('本次没有调用 AI')?message:sent)}
   }
 }
 const plan=failed??state?.plan;
 const rows=state?.items??[];
 // 补证还在等用户确认排序时，卡片原位显示状态，不能把变化后的项目悄悄挪进另一个组。
 const keywords=!!state&&!requiredKeys(state.plan).length;
 const ordered=rows.every((r,i)=>i===0||stateOf(rows[i-1].checks)<=stateOf(r.checks));
 return <div hidden={!visible} className="min-h-0 flex-1 overflow-auto" ref={root} data-public-search>
  <div className="flex flex-col gap-3 pb-4">
   <Card className="flex flex-col gap-3 p-4">
    <form onSubmit={e=>{e.preventDefault();void submit(text,false)}} className="flex flex-wrap gap-2">
      <input className="discovery-input" maxLength={500} value={text} onChange={e=>type(e.target.value)} aria-label="用中文找工具" placeholder="用中文描述你想找的工具，比如：Windows 上能离线转语音字幕的桌面软件，不要纯接口，最近半年还在维护"/>
      <Button type="submit" variant="primary" disabled={!!busy||!text.trim()}>{busy||'按条件找工具'}</Button>
      <Button onClick={basic}>纯关键词基础搜索</Button>
    </form>
    <p className="text-xs text-on-surface-variant">提交后，会把这句话、当前筛选条件和日期发给你设置的 AI 服务，使用按需额度。然后用生成的关键词搜索公开 GitHub。请勿填写私人信息。</p>
    {plan&&<Conditions plan={plan} apply={p=>failed?retry(p):refilter(p)}/>}
    {plan&&<div className="flex flex-wrap items-center gap-2">
     {state&&!failed&&<form onSubmit={e=>{e.preventDefault();void submit(follow,true)}} className="flex min-w-0 flex-1 flex-wrap gap-2">
      <input value={follow} className="discovery-input" maxLength={500} onChange={e=>edit(e.target.value)} aria-label="补充要求" placeholder="在此基础上补充要求，比如：只留有现成安装包的"/>
      <Button type="submit" disabled={!!busy||!follow.trim()}>追加条件</Button></form>}
     {history.length>0&&<Button size="sm" disabled={!!busy} onClick={undo}>撤销上一步条件</Button>}
     <Button size="sm" disabled={!!busy} onClick={()=>void submit('',false,plan)}>按当前条件重新搜索</Button>
     {failed&&state&&<Button size="sm" onClick={interrupt}>回到上次结果</Button>}
    </div>}
    {timedOut&&<p>当前显示本次会话的旧快照，核验前请重新搜索。</p>}
    {error&&<div role="status" className="text-sm">{error}
      {failed?<Button size="sm" disabled={!!busy} onClick={()=>void submit('',false,failed)}>稍后重试</Button>:<Button size="sm" onClick={basic}>确认关键词并搜 GitHub</Button>}
    </div>}
   </Card>
   {pending&&state&&<div className="sticky top-0 z-10 flex flex-wrap items-center gap-2 rounded-lg bg-accent p-3 text-sm">已完成候选条件核验，有更贴合硬条件的新排序
      <Button size="sm" onClick={()=>{show({...state,items:pending});delay(undefined);back({name:undefined,y:0,offset:0})}}>应用新排序</Button>
      <Button size="sm" onClick={()=>{save();delay(undefined)}}>保持当前位置</Button></div>}
   {state&&<div className="flex items-center justify-between gap-2 text-sm">
     <span>{failed?'保留上次结果 · ':''}公开 GitHub · {keywords?'关键词命中 '+rows.length:<>满足 {rows.filter(r=>stateOf(r.checks)===0).length} · 待确认 {rows.filter(r=>stateOf(r.checks)===1).length} · 冲突 {rows.filter(r=>stateOf(r.checks)===2).length}</>} {proof?'· 正在核验公开依据…':''}</span>
     <button className="cursor-pointer shrink-0 text-primary" aria-pressed={actions.hideMine} onClick={()=>hide(!actions.hideMine)}>只看未收藏</button>
   </div>}
   {state&&(ordered?[0,1,2,3]:[-1]).map(group=>{
      const list=group<0?rows:rows.filter(r=>stateOf(r.checks)===group);
      if(!list.length)return null;
      return <section key={group} className="space-y-2">
        {group>=0&&<h3 className="text-sm font-semibold">{['满足当前条件','待确认的项目','与条件冲突的项目','关键词命中'][group]}</h3>}
        <Results items={list.map(fromRemote)} actions={actions} child={row=>
          <Proof plan={state.plan} checks={row.checks??[]} verify={older=>void inspect(state,row.repoId,older)} busy={proof||!!busy||timedOut}/>}/>
      </section>
   })}
   {state&&!rows.length&&<p>没有搜到符合条件的公开项目，可以移除部分条件再搜。</p>}
  </div>
 </div>
}
