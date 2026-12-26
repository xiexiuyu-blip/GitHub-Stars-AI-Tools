import { useLayoutEffect,useRef,useState,type RefObject } from 'react';
import {useReader} from '@/hooks/use-reading-language';
import {cancel,translate,type ReadingDocument,type Segment,type Translated} from './types';

// 清洗和图片组件可能会移除已标记的节点。在原文树挂接后逐项核对，整段成功才允许替换或发送。
function attached(root:HTMLElement,doc:ReadingDocument){
  const ids=new Map<string,string[]>();
  for(const node of root.querySelectorAll<HTMLElement>('.reader-text [data-reading-segment][data-reading-slot]')){
    const id=node.dataset.readingSegment!;
    let slots=ids.get(id);
    if(!slots){slots=[];ids.set(id,slots)}
    slots.push(node.dataset.readingSlot!);
  }
  return new Set(doc.segments.filter(s=>{
    const slots=ids.get(s.id);
    // 脚注会重排。按段和槽位 ID 一一核对，缺失、重复、多出都不允许发送。
    if(!slots||slots.length!==s.slots.length)return false;
    const remaining=new Set(slots);
    return s.slots.every(slot=>remaining.delete(slot.id))&&!remaining.size;
  }).map(s=>s.id));
}
function complete(seg:Segment,patch?:Translated|null):patch is Translated{
  return !!patch&&seg.slots.every(s=>typeof patch[s.id]==='string'&&!!patch[s.id].trim());
}

export function useTranslation(doc:ReadingDocument,root:RefObject<HTMLElement|null>){
  const r=useReader()!;
  const [mounted,link]=useState<Set<string>>();
  useLayoutEffect(()=>{
    if(root.current)link(attached(root.current,doc));
  },[doc,root]);
  const [patches,update]=useState<Record<string,Translated>>(()=>Object.fromEntries(doc.segments.filter(s=>complete(s,s.cachedTextBySlot)).map(s=>[s.id,s.cachedTextBySlot!])));
  const [failures,fail]=useState<Record<string,string>>({});
  const [current,setCurrent]=useState(0);
  const [refresh,confirm]=useState(false);
  const [started,begin]=useState(false);
  const [continuous,watch]=useState(false);
  const [remaining,rest]=useState<string[]>([]);
  const [raw,decline]=useState(false);
  const token=useRef('');
  const readable=doc.segments.filter(s=>mounted?.has(s.id));
  const blocked=mounted?doc.segments.length-readable.length:0;
  const applicable=Object.fromEntries(readable.filter(s=>patches[s.id]).map(s=>[s.id,patches[s.id]]));
  const finished=Object.keys(applicable).length;
  const outstanding=new Set(remaining);
  const queue=readable.filter(s=>!failures[s.id]&&(outstanding.size?outstanding.has(s.id):!patches[s.id]));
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
    if(!seg||!mounted?.has(seg.id)||token.current||!r.canPay||doc.offline)return;
    const id=crypto.randomUUID();
    token.current=id;
    if(again)rest(readable.map(s=>s.id));
    const replace=again||remaining.includes(seg.id);
    setCurrent(seg.order);begin(true);watch(true);confirm(false);
    fail(old=>{const copy={...old};delete copy[seg.id];return copy});
    try{
      const [result]=await translate(id,[[doc,seg]],replace);
      if(token.current!==id)return;
      if(result?.id!==seg.id||result.documentId!==doc.documentId||result.hash!==seg.hash||!complete(seg,result.textBySlot)){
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
  return {patches:translated?applicable:{},ready:!!mounted,finished,blocked,translated,refresh,confirm,current,started,queue,failures,decline,run};
}
