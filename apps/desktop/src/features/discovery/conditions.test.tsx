import {describe,it,expect} from 'vitest';
import {renderToStaticMarkup} from 'react-dom/server';
import {chips,Conditions,Proof,requiredChecks,stateOf,type Plan} from './conditions';
import type {Check} from './results';
const plan:Plan={hard_constraints:{target_os:['macos'],target_arch:['arm64'],require_installer:true,require_offline:true,require_gui:true,license_allow:['MIT']},github_queries:['media editor'],preferences:['最近维护'],pushed_after:'2025-01-01',exclude_terms:['cli-only'],unsupported_notes:[]};
describe('公开检索条件',()=>{
 it('每个条件可单独撤下，不修改原快照',()=>{
  const tags=chips(plan);expect(tags).toHaveLength(9);
  const html=renderToStaticMarkup(<Conditions plan={plan} apply={()=>{}}/>);
  for(const tag of tags){
    expect(html).toContain('移除条件 '+tag.label);
    const next=structuredClone(plan);tag.remove(next);
    expect(chips(next).map(v=>v.key)).toEqual(tags.map(v=>v.key).filter(k=>k!==tag.key))
  }
  expect(chips(plan)).toHaveLength(9)
 });
 it('没有必需条件时只记关键词命中。偏好、提示和无关证据都不能代替核验',()=>{
   const keywords=structuredClone(plan);
   for(const chip of chips(keywords))if(chip.group!==1)chip.remove(keywords);
   keywords.unsupported_notes=['批量抠图'];
   const checks=requiredChecks(keywords)([{key:'prefer:最近维护',state:'satisfied',line:'recent'}]);
   expect(checks).toEqual([]);
   expect(stateOf(checks)).toBe(3);
 });
 it('按当前条件逐项比对。空证据、漏项、重复和冲突不能被无关的肯定结论抵消',()=>{
   const verify=requiredChecks(plan);
   const all=chips(plan).filter(t=>t.group!==1).map<Check>(({key})=>({key,state:'satisfied',line:'证据'}));
   expect(stateOf(verify([]))).toBe(1);
   expect(stateOf(verify(all))).toBe(0);
   for(const item of all){
     const other=all.filter(t=>t!==item);
     const gaps=verify([...other,...other]);
     expect(stateOf(gaps)).toBe(1);
     const html=renderToStaticMarkup(<Proof plan={plan} checks={gaps} verify={()=>{}} busy={false}/>);
     expect(html).toContain('暂无这项条件的核验依据');
     expect(html).not.toContain('核对于');
     const conflict:Check={...item,state:'conflict'};
     expect(stateOf(verify([conflict,...all]))).toBe(2);
     expect(stateOf(verify([item,conflict]))).toBe(2);
   }
 });
 it('未知单列，冲突不归入满足，过期证据标明版本与时间',()=>{
   const item:Check={key:'require_installer',state:'unverified',checkedAt:1,href:'https://github.com/synthetic/example/releases',line:'其他系统附件',tag:'v1'};
   const html=renderToStaticMarkup(<Proof plan={plan} checks={[item]} busy={false} verify={()=>{}}/>);
   expect(html).toContain('证据已过期');expect(html).toContain('查更早正式版');
   expect(html).not.toContain('已核实依据');
   expect(stateOf([item])).toBe(1);expect(stateOf([item,{...item,state:'conflict'}])).toBe(2)
 });
});
