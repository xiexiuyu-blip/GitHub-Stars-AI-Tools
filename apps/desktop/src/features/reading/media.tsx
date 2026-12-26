import { useEffect,useRef,useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { type Asset,asset,openDocument,match,type ReadingDocument } from './types';
import { previewPaths, resolveAssetUrl } from '@/lib/repo-assets';

// 详情和封面共用队列。滚出后删除排队任务并回收对象地址。
let running=0;
const pending=new Set<()=>void>();
const pump=()=>{while(running<3&&pending.size){const f=pending.values().next().value!;pending.delete(f);running++;f()}};
function enqueue(operation:()=>Promise<void>){
  const job=()=>void operation().finally(()=>{running--;pump()});
  pending.add(job);pump();
  return ()=>pending.delete(job);
}
export function useImage<T extends HTMLElement>(target?:Asset,repo?:string,legacy?:string|null){
  const ref=useRef<T>(null);
  const [loaded,set]=useState<{key:string;src:string}>();
  const key=JSON.stringify([target,repo,legacy]);
  useEffect(()=>{
    if(!ref.current||(!target&&(!legacy||!repo?.includes('/'))))return;
    let off:(()=>void)|undefined;
    const observer=new IntersectionObserver(([entry])=>{
      if(!entry.isIntersecting){off?.();off=undefined;set(undefined);return}
      if(off)return;
      let cancelled=false,url='';
      const remove=enqueue(async()=>{
        try{
          let handle=target;
          // 历史列表只在这台设备已有在线核实的阅读引用时展示封面，不按卡片逐一取文。
          if(!handle&&repo&&legacy){
            const doc=await openDocument({fullName:repo.split('#')[0],activeOnly:true});
            const original=previewPaths(doc.originalMarkdown).find(p=>resolveAssetUrl(p,doc.fullName)===legacy);
            handle=legacy==='@cover'?coverAsset(doc):match(doc,original??legacy);
          }
          if(!handle||cancelled)return;
          const encoded=await invoke<string>('load_reading_image',{...handle});
          if(cancelled||encoded.length>6000000)return;
          const bytes=Uint8Array.from(atob(encoded),v=>v.charCodeAt(0));
          url=URL.createObjectURL(new Blob([bytes],{type:'image/png'}));
          set({key,src:url});
        }catch{/* 图片失败时保留文字或渐变占位。 */}
      });
      off=()=>{cancelled=true;remove();if(url)URL.revokeObjectURL(url)};
    });
    observer.observe(ref.current);
    return ()=>{observer.disconnect();off?.()};
  },[key]);
  return {ref,src:loaded?.key===key?loaded.src:null}
}
export function coverAsset(doc:ReadingDocument){
  const paths=previewPaths(doc.originalMarkdown);
  for(const value of paths){const ref=match(doc,value);if(ref)return ref}
}
export function PublicImage({target,alt,className}:{target?:Asset;alt:string;className?:string}){
  const {ref,src}=useImage<HTMLSpanElement>(target);
  return <span className="reader-image" ref={ref}>{src?<img className={className} src={src} alt={alt} referrerPolicy="no-referrer"/>:alt}</span>;
}
