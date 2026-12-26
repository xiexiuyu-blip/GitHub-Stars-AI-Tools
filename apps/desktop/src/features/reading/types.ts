import { invoke } from '@tauri-apps/api/core';

export type Ref = {fullName:string;repoId?:string;descriptionOnly?:boolean;cachedOnly?:boolean;activeOnly?:boolean};
export type Translated = Record<string,string>;
export type Segment = {id:string;order:number;hash:string;state:string;cachedTextBySlot?:Translated|null;
  slots:Array<{id:string;startByte:number;endByte:number;startUtf16:number;endUtf16:number}>};
export type Asset = {documentId:string;revision:string;index:number};
export type ReadingDocument = {
  fullName:string;repoId:string;documentId:string;revision:string;ref:string;sourcePath:string;originalMarkdown:string;
  libraryId:string|null;offline:boolean;fetchedAt:number;images:Array<{raw:string}>;
  headings:Array<{id:string;originalSlug:string;title:string;startUtf16:number}>;segments:Segment[];
  estimate:{uncachedSegments:number;estimatedTokens:number;refreshTokens:number;availableTokens:number};
};
export type Result = {documentId:string;id:string;hash:string;state:string;textBySlot?:Translated;reason?:string;retryable:boolean};
// 只有后端完成撤回事务才通知当前窗口。断网、缺单篇说明时保留已有列表。
function notify(ref:Ref,error:unknown){
  const reason=error instanceof Error?error.message:String(error);
  if(reason.startsWith('项目公开身份已失效。')){
    window.dispatchEvent(new CustomEvent('reading-withdrawn',{detail:ref}));
  }
}
export function onWithdrawal(listener:(project:Ref)=>void){
  const handle=(event:Event)=>listener((event as CustomEvent<Ref>).detail);
  window.addEventListener('reading-withdrawn',handle);
  return ()=>window.removeEventListener('reading-withdrawn',handle);
}
export function withdrawn(ref:Ref,row:Ref){
  return ref.repoId&&row.repoId?ref.repoId===row.repoId:ref.fullName.toLowerCase()===row.fullName.toLowerCase();
}
export async function openDocument(sourceRef:Ref){
  try{return await invoke<ReadingDocument>('open_reading',{sourceRef})}
  catch(e){notify(sourceRef,e);throw e}
}
export function translate(requestId:string, batch:Array<[ReadingDocument,Segment]>,refresh=false){
  const items=batch.map(([doc,s])=>({documentId:doc.documentId,revision:doc.revision,segmentId:s.id}));
  return invoke<Result[]>('read_segments',{request:{items,lang:'zh',requestId,confirmed:true,refresh,confirmRefresh:refresh}}).then(rows=>{
    for(const [doc] of batch){
      const reason=rows.find(r=>r.documentId===doc.documentId)?.reason;
      if(reason)notify(doc,reason);
    }
    return rows;
  });
}
export function cancel(requestId:string){void invoke('cancel_reading',{requestId}).catch(()=>{});}
export function asset(doc:ReadingDocument,index:number):Asset|undefined{
  return !doc.offline&&index>=0&&doc.images[index]?{documentId:doc.documentId,revision:doc.revision,index}:undefined;
}
export function match(doc:ReadingDocument,raw:string){
  let path=raw;
  try{path=decodeURI(raw)}catch{return undefined}
  return asset(doc,doc.images.findIndex(image=>image.raw===path||image.raw===raw));
}
export function project(fullName:string,id?:string|null):Ref{
  const n=id?.split(':').at(-1);
  return {fullName,repoId:n&&/^[1-9][0-9]*$/.test(n)?n:undefined};
}
