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
export const openDocument=(sourceRef:Ref)=>invoke<ReadingDocument>('open_reading',{sourceRef});
export function translate(requestId:string, batch:Array<[ReadingDocument,Segment]>,refresh=false){
  const items=batch.map(([doc,s])=>({documentId:doc.documentId,revision:doc.revision,segmentId:s.id}));
  return invoke<Result[]>('read_segments',{request:{items,lang:'zh',requestId,confirmed:true,refresh,confirmRefresh:refresh}});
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
