import { createContext, useContext, useState } from 'react';
import type { Ref } from '@/features/reading/types';
import type { AiSpendSnapshot } from '@/lib/ai-spend';

const KEY='fox.reading.language';
export const Reader=createContext<null|{
  zh:boolean; paused:boolean;canPay:boolean; change:(zh:boolean,paused?:boolean)=>void;
  open:(ref:Ref)=>void; visible:(name:string,show:boolean)=>void; translations:Map<string,string>;
  count:number; busy:boolean; start:()=>void; warning:string; notice?:[string,string]; configure:()=>void;
  clear:()=>void; account?:string; onOpenLocal?:(id:string)=>void; remaining?:number; reload:()=>Promise<boolean>;
}>(null);
export const useReader=()=>useContext(Reader);
export function useReadingLanguage(){
  const [state,set]=useState(()=>{
    try{return {zh:localStorage.getItem(KEY)==='zh',paused:false}}catch{return {zh:false,paused:false}}
  });
  function change(zh:boolean,paused=false){
    set({zh,paused:zh&&paused});
    try{localStorage.setItem(KEY,zh?'zh':'raw')}catch{/* 存储不可用时本次选择仍然有效。 */}
  }
  return {...state,change};
}
export function noticeFor(s:AiSpendSnapshot|null,configured:boolean):[string,string]|undefined{
  if(s?.pauseAllPaidAi)return ['已开启「暂停全部付费 AI」，当前仅显示已有中文说明和本地缓存译文。','去设置查看'];
  if(!configured)return ['还未配置 AI 服务，当前仅显示已有中文说明和本地缓存。','去设置 AI'];
  if(!s)return ['暂时无法核对按需 AI 额度，当前只显示本机已有内容。','去设置查看'];
  if(s.onDemandLimit<20000)return ['按需 AI 额度未开启，当前仅显示已有中文说明和本地缓存；开启按需额度后可以翻译公开内容。','去开启按需额度'];
  if(!s.onDemandRemaining)return ['最近 24 小时按需 AI 额度已用完，未翻译的部分先显示原文。','调整按需额度'];
}
