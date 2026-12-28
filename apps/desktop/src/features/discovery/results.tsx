import { useEffect,useLayoutEffect,useRef,useState,type ReactNode } from 'react';
import { invoke } from '@tauri-apps/api/core';
import type { DiscoverCardItem } from '@/lib/contracts';
import { CandidateCard } from '@/components/discover';
import type { ComponentProps } from 'react';
import './results.css';

type Mark={local:boolean;localId?:string|null;inbox:boolean;library?:string};
export type Check={key:string;state:'satisfied'|'unverified'|'conflict';line:string;href?:string;checkedAt?:number;tag?:string;os?:string;arch?:string};
export type RemoteRow=Omit<DiscoverCardItem,'mine'|'inInbox'|'fetchedAt'>&{fetchedAt:number;repoId:string;checks:Check[]};
export type Row=DiscoverCardItem&{localId?:string|null;repoId?:string;checks?:Check[]};
export type View='list'|'cards';
export type CardActions={view:View;active:boolean;hideMine:boolean;onLibrary:(name:string,id?:string)=>void;
  propsFor:(item:Row)=>ComponentProps<typeof CandidateCard>};
export function fromRemote(r:RemoteRow):Row{
 return {...r,fetchedAt:new Date(r.fetchedAt*1000).toISOString(),mine:false,inInbox:false};
}
export function markChanged(){window.dispatchEvent(new Event('discovery-marks'))}
export function anchor(root:HTMLElement|null){
 if(!root)return;
 const top=root.getBoundingClientRect().top;
 const first=Array.from(root.querySelectorAll<HTMLElement>('article[data-repo]')).find(el=>el.getBoundingClientRect().bottom>top+1);
 return {name:first?.dataset.repo,offset:first?first.getBoundingClientRect().top-top:0,y:root.scrollTop}
}
export function restore(root:HTMLElement|null,point:ReturnType<typeof anchor>){
 if(!root||!point)return;
 const el=Array.from(root.querySelectorAll<HTMLElement>('article[data-repo]')).find(n=>n.dataset.repo===point.name);
 root.scrollTop=el?root.scrollTop+el.getBoundingClientRect().top-root.getBoundingClientRect().top-point.offset:point.y;
}
export function useAnchor(){
 const root=useRef<HTMLDivElement>(null);
 const point=useRef<ReturnType<typeof anchor>>(undefined);
 const save=()=>{point.current=anchor(root.current)};
 useLayoutEffect(()=>{if(point.current){restore(root.current,point.current);point.current=undefined}});
 return {root,save,back:(p:ReturnType<typeof anchor>)=>{point.current=p}}
}
export function Results({items,actions,child}:{items:Row[];actions:CardActions;child?:(item:Row)=>ReactNode}){
 const [state,set]=useState<Record<string,Mark>>({});
 const [version,bump]=useState(0);
 const list=JSON.stringify(items.map(({fullName,repoId})=>({fullName,repoId:repoId||undefined})));
 useEffect(()=>{
   const on=()=>bump(n=>n+1);
   window.addEventListener('discovery-marks',on);return ()=>window.removeEventListener('discovery-marks',on)
 },[]);
 useEffect(()=>{
   let live=true;
   const keys:Array<{fullName:string;repoId?:string}>=JSON.parse(list);
   if(keys.length&&actions.active){
    void invoke<Mark[]>('list_discovery_marks',{items:keys}).then(m=>{
      if(live&&m.length===keys.length)set(Object.fromEntries(keys.map((k,i)=>[k.repoId||k.fullName,m[i]])));
    }).catch(()=>{if(live)set({})});
   }
   return ()=>{live=false}
 },[list,actions.active,version]);
 const cards=items.map(row=>{
    const key=row.repoId||row.fullName,m=state[key];
    const item=m?{...row,mine:!!m.library,inInbox:m.local||m.inbox,localId:m.localId}:row;
    const props=actions.propsFor(item);
    if(actions.hideMine&&(props.status==='mine'||props.starred))return null;
    return <CandidateCard key={key} {...props} local={m?.local} accountInbox={m?.inbox} visual={actions.view==='cards'}
       onLibrary={()=>actions.onLibrary(row.fullName,m?.library)} extra={child?.(row)} />
  });
 if(actions.hideMine&&cards.length>0&&cards.every(card=>!card))
   return <p role="status" className="text-sm text-on-surface-variant">这组项目都已收藏，关闭「只看未收藏」即可查看。</p>;
 return <div className={'discovery-results '+actions.view}>{cards}</div>
}
