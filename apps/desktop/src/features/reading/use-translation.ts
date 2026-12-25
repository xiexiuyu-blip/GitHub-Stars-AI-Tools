import { useLayoutEffect,useRef,useState,type RefObject } from 'react';
import {useReader} from '@/hooks/use-reading-language';
import {cancel,translate,type ReadingDocument,type Segment,type Translated} from './types';

export function useTranslation(doc:ReadingDocument,root:RefObject<HTMLElement|null>){
  const r=useReader()!;
  const [patches,update]=useState<Record<string,Translated>>(()=>Object.fromEntries(doc.segments.filter(s=>s.cachedTextBySlot).map(s=>[s.id,s.cachedTextBySlot!])));
  const [failures,fail]=useState<Record<string,string>>({});
  const [current,setCurrent]=useState(0);
  const [refresh,confirm]=useState(false);
  const [started,begin]=useState(false);
  const [continuous,watch]=useState(false);
  const [remaining,rest]=useState<string[]>([]);
  const [raw,decline]=useState(false);
  const token=useRef('');
  const pending=doc.segments.filter(s=>!patches[s.id]);
  const queue=remaining.length?doc.segments.filter(s=>remaining.includes(s.id)):pending;
  const translated=r.zh&&!raw;
  function halt(){
    const request=token.current;
    token.current='';
    if(request)cancel(request);
  }
  useLayoutEffect(()=>{
    if(!r.canPay){halt();setCurrent(0);watch(false);confirm(false)}
    if(!r.zh)decline(false);
    return halt;
  },[r.canPay,r.zh]);
  async function run(seg:Segment=queue[0],again=false){
    if(!seg||token.current||!r.canPay||doc.offline)return;
    const id=crypto.randomUUID();
    token.current=id;
    if(again)rest(doc.segments.map(s=>s.id));
    const replace=again||remaining.includes(seg.id);
    setCurrent(seg.order);begin(true);watch(true);confirm(false);
    fail(old=>{const copy={...old};delete copy[seg.id];return copy});
    try{
      const [result]=await translate(id,[[doc,seg]],replace);
      if(token.current!==id)return;
      if(result?.id!==seg.id||result.documentId!==doc.documentId||result.hash!==seg.hash||!result.textBySlot){
        fail(v=>({...v,[seg.id]:result?.reason||'模型返回格式异常，为保护代码与命令准确已回退原文'}));watch(false);return;
      }
      update(old=>({...old,[seg.id]:result.textBySlot!}));
      rest(list=>list.filter(key=>key!==seg.id));
    }catch{
      if(token.current===id){fail(v=>({...v,[seg.id]:'翻译请求超时或网络中断'}));watch(false)}
    }finally{
      if(token.current===id){token.current='';setCurrent(0);r.reload()}
    }
  }
  useLayoutEffect(()=>{
    if(!root.current||!continuous||!translated||!r.canPay||current||!queue.length)return;
    const seg=queue[0];
    const target=root.current.querySelector('[data-reading-segment="'+seg.id+'"]');
    if(!target)return;
    const observer=new IntersectionObserver(([e])=>{if(e.isIntersecting){observer.disconnect();void run(seg)}},{root:root.current,rootMargin:'0px 0px 100px'});
    observer.observe(target);
    return ()=>observer.disconnect();
  },[queue[0]?.id,current,continuous,translated,r.canPay]);
  return {patches:translated?patches:{},translated,refresh,confirm,current,started,queue,failures,decline,run};
}
