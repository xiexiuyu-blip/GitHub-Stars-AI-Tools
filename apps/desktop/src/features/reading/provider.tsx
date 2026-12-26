import { useCallback, useEffect, useLayoutEffect, useRef, useState, type ReactNode } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { type AiSpendSnapshot,readAiSpendSnapshot } from '@/lib/ai-spend';
import { noticeFor,Reader,useReadingLanguage } from '@/hooks/use-reading-language';
import { onWithdrawal,withdrawn,cancel,openDocument,translate,type ReadingDocument,type Ref,type Segment } from './types';
import { ReadingDialog,forgetPositions } from './reading-dialog';
import './reading.css';

export function ReadingProvider({account,page,configured,settings,onOpenLocal,children}:{
  account?:string;page:string;configured:boolean;settings:(ai:boolean)=>void;onOpenLocal?:(id:string)=>void;children:ReactNode
}){
  const lang=useReadingLanguage();
  const [current,show]=useState<Ref>();
  const [names,update]=useState<string[]>([]);
  const [busy,wait]=useState(false);
  const [warning,warn]=useState('');
  const [balance,setBalance]=useState<AiSpendSnapshot|null>(null);
  const [translations,fill]=useState(new Map<string,string>());
  const turn=useRef(0), sequence=useRef(0), active=useRef(''), reading=useRef(new Map<string,number>());
  const seen=useRef(new Set<string>());
  const [epoch,bump]=useState(0);
  const reload=useCallback(async()=>{
    const id=++sequence.current;
    const latest=await invoke('get_ai_spend_snapshot').then(readAiSpendSnapshot).catch(()=>null);
    if(sequence.current!==id)return false;
    setBalance(latest);
    return latest!==null;
  },[]);
  const stop=useCallback(()=>{
    turn.current++;seen.current.clear();if(active.current)cancel(active.current);active.current='';wait(false);
  },[]);
  const clear=useCallback(()=>{stop();forgetPositions();show(undefined);fill(new Map());seen.current.clear();bump(n=>n+1)},[stop]);
  useLayoutEffect(()=>{clear();return stop},[account,clear,stop]);
  useLayoutEffect(()=>{stop();show(undefined);warn('')},[page,stop]);
  useEffect(()=>{if(lang.zh)void reload()},[lang.zh,account,page,current,configured,reload]);
  const notice=noticeFor(balance,configured);
  const canPay=lang.zh&&!lang.paused&&!notice;
  const visible=useCallback((name:string,on:boolean)=>{
    const map=reading.current;
    const n=(map.get(name)??0)+(on?1:-1);
    if(n<=0)map.delete(name);else map.set(name,n);
    update([...map.keys()]);
  },[]);
  const put=useCallback((name:string,zh?:string)=>{
    if(zh)fill(old=>new Map(old).set(name,zh));
  },[]);
  useEffect(()=>{
    if(!lang.zh||current)return;
    const id=turn.current;
    for(const fullName of names){
      if(seen.current.has(fullName))continue;
      seen.current.add(fullName);
      void openDocument({fullName,descriptionOnly:true,cachedOnly:true}).then(d=>{
        if(turn.current===id)put(fullName,d.segments[0]?.cachedTextBySlot?.s_0001);
      }).catch(()=>{});
    }
  },[epoch,names,lang.zh,current,put]);
  useEffect(()=>onWithdrawal(ref=>{
    stop();
    fill(old=>new Map([...old].filter(([fullName])=>!withdrawn(ref,{fullName}))));
  }),[stop]);
  const missing=names.filter(n=>!translations.has(n));
  async function start(){
    if(busy||!canPay||current)return;
    wait(true);warn('');
    const id=++turn.current;
    const keep=(n:string)=>turn.current===id&&reading.current.has(n);
    await new Promise(resolve=>setTimeout(resolve,300));
    try{
      for(let at=0;at<missing.length&&turn.current===id;at+=8){
        const chunk=missing.slice(at,at+8).filter(keep);
        const batch:Array<[ReadingDocument,Segment]>=[];
        for(const name of chunk){
          if(!keep(name))continue;
          try{
            const d=await openDocument({fullName:name,descriptionOnly:true});
            const seg=d.segments[0];
            if(!keep(name)||!seg)continue;
            if(seg.cachedTextBySlot)put(name,seg.cachedTextBySlot.s_0001);
            else if(!d.offline)batch.push([d,seg]);
          }catch{if(keep(name))warn('有些项目暂时无法核实公开简介，已保留原文。')}
        }
        const rows=batch.filter(([d])=>keep(d.fullName));
        if(!rows.length)continue;
        const token=crypto.randomUUID();active.current=token;
        const results=await translate(token,rows);
        if(turn.current!==id)return;
        active.current='';
        for(const [d,s] of rows){
          const result=results.find(r=>r.documentId===d.documentId&&r.hash===s.hash);
          if(result?.reason)warn(result.reason);
          else put(d.fullName,result?.textBySlot?.s_0001);
        }
      }
    }catch{if(turn.current===id)warn('部分简介未能翻译，已保留原文。')}
    finally{if(turn.current===id){wait(false);active.current='';reload()}}
  }
  function change(zh:boolean,paused=false){if(!zh||paused)stop();lang.change(zh,paused)}
  // 从收集页本身进入时页签不会改变，先释放阅读窗的模态焦点再交给原帖。
  const openLocal = onOpenLocal && ((id: string) => {
    show(undefined);
    onOpenLocal(id);
  });
  return <Reader.Provider value={{...lang,onOpenLocal:openLocal,remaining:balance?.onDemandRemaining,change,canPay,open:ref=>{stop();show(ref)},account,visible,translations,clear,busy,start,
    count:current?0:missing.length,warning,notice,configure:()=>{show(undefined);settings(!configured&&!balance?.pauseAllPaidAi)},reload}}>
    {children}
    {current&&<ReadingDialog key={account+'-'+current.fullName} source={current} close={()=>show(undefined)} />}
  </Reader.Provider>;
}
