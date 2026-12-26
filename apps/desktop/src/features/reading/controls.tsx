import { useEffect, useRef,useState } from 'react';
import { useReader } from '@/hooks/use-reading-language';
import { project } from './types';
import { Button,useToast } from '@/components/kit';
import { invoke } from '@tauri-apps/api/core';

export function ReadLink({name,id,label='看项目说明'}:{name:string;id?:string|null;label?:string}){
  const ctx=useReader();
  if(!ctx||!name.includes('/'))return null;
  return <button type="button" title={'在站内阅读 '+name} data-reading={name}
    className="inline-flex shrink-0 items-center h-7 rounded-md px-1.5 text-[13px] font-medium text-primary hover:bg-accent"
    onClick={e=>{e.stopPropagation();ctx.open(project(name,id))}}>{label}</button>;
}
export function Description({name,text,summary}:{name:string;text:string;summary?:string|null}){
  const ctx=useReader(),ref=useRef<HTMLSpanElement>(null);
  const visible=ctx?.visible,eligible=Boolean(ctx?.zh&&!summary&&/[a-zA-Z]/.test(text));
  useEffect(()=>{
    if(!ref.current||!eligible||!visible)return;
    let on=false;
    const observer=new IntersectionObserver(([entry])=>{
      const showing=entry.isIntersecting&&entry.intersectionRect.height>0;
      if(on!==showing)visible(name,on=showing);
    });
    observer.observe(ref.current);
    return ()=>{observer.disconnect();if(on)visible(name,false)};
  },[name,eligible,visible]);
  const zh=eligible&&ctx?.translations.get(name);
  return <span ref={ref}>{summary||zh||text}{zh&&<small className="ml-1 inline-block rounded bg-accent px-1 py-px align-middle text-[11px] font-medium leading-tight text-accent-foreground no-underline" title="由公开简介翻译，切回「原文」可看原句">中文译文</small>}</span>;
}
export function LanguageControl(){
  const reader=useReader(),[expanded,set]=useState(false);
  const trigger=useRef<HTMLButtonElement>(null),root=useRef<HTMLDivElement>(null);
  useEffect(()=>{
    if(!expanded)return;
    root.current?.querySelector<HTMLButtonElement>('.reading-menu button[aria-pressed=true]')?.focus();
    function hide(e:PointerEvent){if(!root.current?.contains(e.target as Node))set(false)}
    document.addEventListener('pointerdown',hide);
    return ()=>document.removeEventListener('pointerdown',hide);
  },[expanded]);
  if(!reader)return null;
  const {zh,paused,change}=reader;
  function close(){set(false);trigger.current?.focus()}
  function choose(next:boolean,p=false){change(next,p);if(expanded)close()}
  const title=zh&&!reader.notice?'中文阅读已开启：优先复用本地缓存，未译公开内容按需翻译（计入按需 AI 额度）':'阅读语言';
  const controls=(menu:boolean)=><>
    <button aria-pressed={!zh} onClick={()=>choose(false)}>原文</button>
    <button aria-pressed={zh} onClick={()=>choose(true)}>中文阅读</button>
    {zh&&<button title={paused?'恢复翻译':'暂停翻译'} aria-label={paused?'恢复翻译':'暂停翻译'}
      onClick={()=>choose(true,!paused)}>{menu?(paused?'恢复翻译':'暂停翻译'):paused?'译文已暂停':'Ⅱ'}</button>}
  </>;
  return <div ref={root} className="reading-language" title={title} onKeyDown={e=>{
    if(e.key==='Escape'&&expanded){e.stopPropagation();e.preventDefault();close()}
    if(expanded&&['ArrowDown','ArrowUp'].includes(e.key)){
      e.preventDefault();const buttons=Array.from(root.current!.querySelectorAll<HTMLButtonElement>('.reading-menu button'));
      buttons[(buttons.indexOf(e.target as HTMLButtonElement)+(e.key==='ArrowDown'?1:-1)+buttons.length)%buttons.length].focus()
    }
  }} onBlur={e=>{if(!e.currentTarget.contains(e.relatedTarget))set(false)}}>
    <div className="reading-wide" role="group" aria-label="阅读语言">{controls(false)}</div>
    <button ref={trigger} className="reading-trigger" aria-expanded={expanded} onClick={()=>set(!expanded)}>译 · {paused?'暂停':zh?'中文':'原文'}</button>
    {expanded&&<div role="group" aria-label="阅读语言" className="reading-menu">{controls(true)}</div>}
  </div>;
}
export function ReadBar({ hideSettingsLink = false }: { hideSettingsLink?: boolean } = {}){
  const r=useReader();
  if(!r?.zh)return null;
  if(r.notice){
    if(hideSettingsLink)return null;
    return <div className="reading-info">{r.notice[0]}<Button size="sm" variant="text" onClick={r.configure}>{r.notice[1]}</Button></div>;
  }
  if(!r.count&&!r.busy)return null;
  return <div className="reading-info">当前可见项里有 {r.count} 条英文简介还未翻译
    <Button size="sm" disabled={!r.canPay||r.busy} onClick={r.start}>{r.busy?'正在翻译可见简介…':'翻译当前可见简介'}</Button>
    {r.warning&&<span role="status">{r.warning}</span>}
  </div>;
}
export function ReadingCache(){
  const reader=useReader(),toast=useToast();
  const [state,set]=useState<'confirm'|'ready'|'busy'>('ready');
  async function clear(){
    set('busy');
    try{await invoke('clear_reading_cache',{confirmed:true});reader?.clear();toast.show({title:'已清空阅读译文缓存'})}
    catch{toast.show({tone:'error',title:'清空译文缓存失败，请重试'})}finally{set('ready')}
  }
  return <section className="glass-panel rounded-xl p-6 space-y-3">
    <h3 className="text-base font-semibold">阅读译文缓存</h3>
    <p className="text-sm leading-relaxed text-on-surface-variant">保存在本机的公开项目简介与项目说明（README）中文译文缓存。清空后只移除译文与临时公开阅读快照，不会删除资料库收藏、AI 中文说明、试用记录或费用账本。</p>
    {state==='ready'?<Button onClick={()=>set('confirm')}>清空阅读译文缓存</Button>:<div className="flex gap-2">
      <Button disabled={state==='busy'} onClick={clear}>确认清空译文缓存</Button>
      <Button disabled={state==='busy'} onClick={()=>set('ready')}>取消</Button></div>}
  </section>
}
