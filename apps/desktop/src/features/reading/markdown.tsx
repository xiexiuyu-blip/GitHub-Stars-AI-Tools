import {createContext,useContext,useState,type ReactNode} from 'react';
import type {ReadingDocument,Translated} from './types';
export const Patches=createContext<Record<string,Translated>>({});
export function Word({segment,slot,children}:{segment:string;slot:string;children:ReactNode}){
  const patch=useContext(Patches);
  return <span data-reading-segment={segment} data-reading-slot={slot}>{patch[segment]?.[slot]??children}</span>
}
type Node={type:string;tagName?:string;properties?:Record<string,unknown>;value?:string;children?:Node[];position?:{start:{offset?:number};end:{offset?:number}}};
// 原文解析和清洗只做一次。按单调位置映射，文字不同或缺节点时整段不替换。
export function textSlots(doc:ReadingDocument,nonce:string){
  const positions=doc.segments.flatMap(s=>s.slots.map(slot=>({...slot,segment:s.id})));
  return ()=> (tree:Node)=>{
    const pieces:Array<[Node,Node[],Set<string>]>=[];
    const bad=new Set<string>();
    let i=0;
    function visit(node:Node){
      if(['code','pre','script','style','kbd'].includes(node.tagName??''))return;
      if(node.children){for(const child of node.children)visit(child);return}
      if(node.type!=='text'||!node.value)return;
      const start=node.position?.start.offset,end=node.position?.end.offset;
      if(start===undefined||end===undefined)return;
      const text=node.value;
      const children:Node[]=[],segments=new Set<string>();
      let index=0;
      // rehype 有时合并软换行，先从原文定位，再核对完整 Unicode 文字。
      while(positions[i]&&positions[i].startUtf16<end){
        const s=positions[i++];
        const original=doc.originalMarkdown.slice(s.startUtf16,s.endUtf16);
        if(s.startUtf16<start||s.endUtf16>end){bad.add(s.segment);continue}
        let a=s.startUtf16-start;
        if(text.slice(a,a+original.length)!==original)a=text.indexOf(original,index);
        if(a<index){bad.add(s.segment);continue}
        const b=a+original.length;
        if(a>index)children.push({type:'text',value:text.slice(index,a)});
        children.push({type:'element',tagName:'span',properties:{title:nonce+':'+s.segment+':'+s.id},children:[{type:'text',value:original}]});
        index=b;segments.add(s.segment);
      }
      if(!segments.size)return;
      if(index<text.length)children.push({type:'text',value:text.slice(index)});
      pieces.push([node,children,segments]);
    }
    visit(tree);
    for(;i<positions.length;i++)bad.add(positions[i].segment);
    for(const [node,children,segments] of pieces){
      for(const part of children){
        if(bad.has(String(part.properties?.title).split(':')[1]))part.properties={};
      }
      node.type='element';node.tagName='span';node.properties={};node.children=children;delete node.value;
    }
  }
}
export function CodeBlock({code,children}:{code:string;children:ReactNode}){
  const [status,set]=useState('');
  async function copy(){
    try{await navigator.clipboard.writeText(code);set('已复制')}
    catch{set('复制失败，请手动选择代码。')}
  }
  return <div className="reader-code"><button onClick={copy} type="button">{status||'复制代码'}</button><pre>{children}</pre></div>;
}
