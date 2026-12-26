import { useEffect,useLayoutEffect,useRef,useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { Button,useToast } from '@/components/kit';
import { DISCOVER_FEEDS } from '@/lib/discover-view';
import { onWithdrawal,withdrawn } from '@/features/reading/types';
import { useReader } from '@/hooks/use-reading-language';
import { Results,fromRemote,type CardActions,type RemoteRow } from './results';

type Rules={keywords:string[];exclude_keywords:string[];target_os:string;form_hint:string;language:string;pushed_within_days:number};
type Entry={name:string;rules:Rules;source:string;id?:string;revision?:number};
type Channel=Entry&{id:string;revision:number;capturedAt:number|null;page:number;items:RemoteRow[]};
type Reply={channels:Channel[];selected?:string;preview?:RemoteRow[];draft?:{name:string;rules:Rules;notes:string[]}};
const blank:Rules={keywords:[],exclude_keywords:[],target_os:'',form_hint:'',language:'',pushed_within_days:0};
const sources=[{id:'github',label:'GitHub 搜索 · 星数优先'},{id:'updated',label:'GitHub 搜索 · 最近更新'},...DISCOVER_FEEDS.map(f=>({id:f.id,label:f.label+' · 本机榜单'}))];
const origin=(id:string)=>sources.find(f=>f.id===id)?.label;
const message=(e:unknown)=>e instanceof Error?e.message:String(e);
const call=(accountId:string|undefined,op:string,args:object={})=>invoke<Reply>('discovery_channels',{request:{accountId,op,confirmed:op!=='list',...args}});
function Editor({initial,owner,close,saved}:{initial:Entry;owner?:string;close:()=>void;saved:(r:Reply)=>void}){
 const ref=useRef<HTMLDialogElement>(null);
 const {id,revision}=initial;
 const [name,rename]=useState(initial.name),[rules,set]=useState(initial.rules),[source,pick]=useState(initial.source);
 const [keywords,type]=useState(rules.keywords.join(' ')),[exclude,omit]=useState(rules.exclude_keywords.join(' '));
 const [text,ask]=useState(''),[notes,explain]=useState<string[]>([]),[busy,wait]=useState(''),[error,warn]=useState('');
 const [preview,render]=useState<RemoteRow[]>();
 const reader=useReader();
 useLayoutEffect(()=>{const d=ref.current!;d.showModal();return ()=>d.close()},[]);
 function update(k:keyof Rules,v:string){set({...rules,[k]:k==='pushed_within_days'?Number(v):v});render(undefined)}
 async function submit(op:string){
   if(busy)return;
   warn('');wait(op);
   const split=(s:string)=>s.split(/\s+/).filter(Boolean);
   const current={...rules,keywords:split(keywords),exclude_keywords:split(exclude)};
   try{
    const result=await call(owner,op,op==='draft'?{text}:{id,revision,name,source,rules:current,savePreview:op==='save'&&!!preview});
    if(!ref.current?.open)return;
    if(op==='draft'&&result.draft){
      const d=result.draft;
      rename(d.name);set(d.rules);type(d.rules.keywords.join(' '));omit(d.rules.exclude_keywords.join(' '));explain(d.notes);render(undefined)
    }else if(op==='preview')render(result.preview);
    else if(op==='save')saved(result)
   }catch(e){warn(message(e))}
   finally{if(op==='draft')reader?.reload();wait('')}
 }
 function select(label:string,k:keyof Rules,values:string[],options:string[]){
  return <label>{label}<select value={rules[k]} onChange={e=>update(k,e.target.value)}>{values.map((v,i)=><option key={v} value={v}>{options[i]}</option>)}</select></label>
 }
 return <dialog className="discovery-modal" ref={ref} aria-label="发现频道表单" onCancel={e=>{e.preventDefault();if(!busy)close()}} onKeyDown={e=>e.stopPropagation()}>
   <header>{id?'编辑频道 · '+initial.name:'新建发现频道'} <small>{owner?'当前账号':'本机'}</small></header>
   <div className="min-h-0 flex-auto overflow-y-auto overscroll-contain p-4">
   <fieldset className="m-0 min-w-0 border-0 p-0" disabled={!!busy}>
    <details className="mb-3 rounded-lg bg-surface-container-low p-3">
     <summary className="cursor-pointer">用一句话让 AI 帮我填筛选条件（可选）</summary>
     <input maxLength={500} value={text} onChange={e=>ask(e.target.value)} aria-label="频道主题" placeholder="比如：优先机械臂控制相关，排除纯论文和课程清单"/>
     <p className="my-2 text-xs">只在点按钮时调用一次 AI 生成上方表单，保存后日常刷频道和换一批不再消耗 AI 额度。</p>
     <Button size="sm" loading={busy==='draft'} disabled={!text.trim()} onClick={()=>void submit('draft')}>起草筛选条件（使用按需额度）</Button>
    </details>
    {notes.map(n=><p key={n}>「{n}」无法写成固定筛选规则，已为你填好其余可用条件，可确认或手改后保存。</p>)}
    <div className="grid grid-cols-1 gap-3 min-[620px]:grid-cols-2">
     <label>频道名称<input maxLength={32} value={name} onChange={e=>rename(e.target.value)} placeholder="比如：本地音视频工具"/></label>
     <label>来源<select value={source} onChange={e=>{pick(e.target.value);render(undefined)}}>{sources.map(s=><option key={s.id} value={s.id}>{s.label}</option>)}</select></label>
     <label className="col-span-full">核心关键词<input value={keywords} maxLength={165} onChange={e=>{type(e.target.value);render(undefined)}} placeholder="1～4 个英文或中文词，空格分隔，如 whisper subtitle"/></label>
     {select('目标系统','target_os',['','macos','windows','linux','web'],['不限系统','macOS','Windows','Linux','网页端'])}
     {select('常见类型','form_hint',['','app','cli','skill','mcp','library'],['不限类型','桌面应用','命令行','Skill','MCP','开发代码库'])}
     {select('编程语言','language',['','python','typescript','rust','go','swift'],['全部语言','Python','TypeScript','Rust','Go','Swift'])}
     {select('最近维护时间（按代码推送）','pushed_within_days',['7','30','90','180','365','0'],['近 7 天有推送','近 30 天有推送','近 3 个月有推送','近半年有推送','近 1 年有推送','不限时间'])}
     <label className="col-span-full">排除词<input value={exclude} maxLength={128} onChange={e=>{omit(e.target.value);render(undefined)}} placeholder="不想看到的内容，如 paper tutorial awesome"/></label>
    </div>
    <p className="mt-3 text-xs text-on-surface-variant">搜索来源在预览或刷新时会把筛选词交给 GitHub。榜单来源只筛选本机已保存的榜单。</p>
   </fieldset>
   </div>
   <footer>
    {error&&<p className="w-full text-error" role="alert">{error}</p>}
    {preview&&<p className="w-full truncate">预览找到 {preview.length} 个项目 · {preview.slice(0,3).map(v=>v.fullName).join('、')}</p>}
    <Button size="sm" disabled={!!busy} onClick={()=>void submit('preview')}>预览结果</Button>
    <Button size="sm" variant="primary" disabled={!!busy} onClick={()=>void submit('save')}>保存频道</Button>
    <Button size="sm" disabled={!!busy} onClick={close}>取消</Button>
   </footer>
 </dialog>
}
export function useChannels(account:string|undefined,actions:CardActions){
 const [local,device]=useState(false);
 const owner=local?undefined:account;
 const [all,fill]=useState<Channel[]>([]),[id,pick]=useState<string>(),[pos,page]=useState(0);
 const [edit,open]=useState<Entry>(),[removing,confirm]=useState(false),[managing,manage]=useState(false);
 const [error,warn]=useState(''),[busy,wait]=useState(false);
 const toast=useToast();
 const current=all.find(r=>r.id===id);
 const version=useRef(0);
 useEffect(()=>{
   const seq=++version.current;
   fill([]);pick(undefined);warn('');manage(false);confirm(false);
   void call(owner,'list').then(r=>{if(seq===version.current)fill(r.channels)}).catch(e=>{if(seq===version.current)warn(message(e))});
   return ()=>{version.current++}
 },[owner]);
 useEffect(()=>onWithdrawal(ref=>{
   const seq=++version.current;
   wait(false);
   fill(old=>old.map(c=>({...c,items:c.items.filter(row=>!withdrawn(ref,row))})));
   void call(owner,'list').then(r=>{if(seq===version.current)fill(r.channels)}).catch(e=>{if(seq===version.current)warn(message(e))});
 }),[owner]);
 function select(key?:string){pick(key);page(0);confirm(false);warn('')}
 function accept(r:Reply){fill(r.channels);select(r.selected);open(undefined)}
 async function apply(op:string,more=false){
   if(!current||busy)return;
   const seq=++version.current;wait(true);warn('');
   try{
     const r=await call(owner,op,{id:current.id,revision:current.revision,more});
     if(seq!==version.current)return;
     accept(r);
     if(op==='delete'){manage(false);toast.show({title:'已删除频道「'+current.name+'」'})}
   }catch(e){if(seq===version.current)warn(message(e)+(op==='refresh'?' 已保留上次快照。':''))}
   finally{if(seq===version.current)wait(false)}
 }
 const tabs=<div className="flex flex-wrap items-center gap-1.5 text-sm">
   {account&&<select disabled={busy} className="rounded-md border bg-card p-1" aria-label="频道归属" value={local?'local':'account'} onChange={e=>device(e.target.value==='local')}><option value="account">当前账号</option><option value="local">本机</option></select>}
   {all.map(c=><button disabled={busy} type="button" key={c.id} aria-pressed={id===c.id} onClick={()=>select(c.id)}
     className="cursor-pointer max-w-48 truncate rounded-full bg-muted px-3 py-1.5 aria-pressed:bg-primary aria-pressed:text-primary-foreground">{c.name}</button>)}
   <Button size="sm" disabled={busy} onClick={()=>open({name:'',rules:blank,source:'github'})}>+ 新建频道</Button>
   {!!all.length&&<Button size="sm" disabled={busy} onClick={()=>{if(!current)select(all[0].id);manage(!managing)}}>管理频道</Button>}
   {error&&<p role="status" className="w-full text-xs">{error}</p>}
   {edit&&<Editor owner={owner} initial={edit} close={()=>open(undefined)} saved={accept}/>}
 </div>;
 const content=current&&<>
   <div className="flex flex-wrap items-center gap-2 text-sm">
    <strong>{current.name}</strong><span>{origin(current.source)} · {current.capturedAt?'本机快照 '+new Date(current.capturedAt*1000).toLocaleString():'尚无快照'}
      {current.capturedAt&&Date.now()/1000-current.capturedAt>86400?' · 快照已过期':''}</span>
    <Button size="sm" title="从本地缓存池分页轮换，不消耗 AI 额度" disabled={pos>=current.items.length} onClick={()=>page(pos+12)}>换一批</Button>
    <Button size="sm" variant="primary" loading={busy} onClick={()=>void apply('refresh')}>刷新当前频道</Button>
   </div>
   {managing&&<div className="flex flex-wrap items-center gap-2 text-sm">
    <Button size="sm" disabled={busy} onClick={()=>open(current)}>编辑频道</Button>
    <Button size="sm" disabled={busy||current===all[0]} onClick={()=>void apply('up')}>上移</Button>
    <Button size="sm" disabled={busy||current===all.at(-1)} onClick={()=>void apply('down')}>下移</Button>
    <Button size="sm" disabled={busy} onClick={()=>void apply('clear')}>清空频道缓存</Button>
    <Button size="sm" disabled={busy} onClick={()=>confirm(true)}>删除频道</Button>
    {removing&&<div role="alert" className="rounded-lg border p-3"><strong>删除频道「{current.name}」？</strong>
     <p>只会移除这个自定义频道和它的列表缓存；你在「资料库」里的收藏、个人标签和「收集」里的记录都不会受影响。</p>
     <Button size="sm" onClick={()=>void apply('delete')}>确认删除</Button><Button size="sm" onClick={()=>confirm(false)}>取消</Button></div>}
   </div>}
   {pos<current.items.length?<Results actions={actions} items={current.items.slice(pos,pos+12).map(fromRemote)}/>:
     current.items.length?<div className="flex flex-wrap items-center gap-2 text-sm">当前缓存的 {current.items.length} 个项目已逛完一轮
       <Button onClick={()=>page(0)}>从头再看</Button>
       {['github','updated'].includes(current.source)&&<Button onClick={()=>void apply('refresh',true)}>联网拉取更多</Button>}</div>
       :<p className="text-sm">这个频道暂无项目，刷新当前频道后可离线回看。</p>}
 </>;
 return {current,select,tabs,content,busy};
}
