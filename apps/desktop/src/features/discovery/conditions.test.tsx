import {describe,it,expect} from 'vitest';
import {renderToStaticMarkup} from 'react-dom/server';
import {chips,Conditions,Proof,stateOf,type Plan} from './conditions';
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
 it('未知单列，冲突不归入满足，过期证据标明版本与时间',()=>{
   const item:Check={key:'require_installer',state:'unverified',checkedAt:1,href:'https://github.com/synthetic/example/releases',line:'其他系统附件',tag:'v1'};
   const html=renderToStaticMarkup(<Proof plan={plan} checks={[item]} busy={false} verify={()=>{}}/>);
   expect(html).toContain('证据已过期');expect(html).toContain('查更早正式版');
   expect(html).not.toContain('已核实依据');
   expect(stateOf([item])).toBe(1);expect(stateOf([item,{...item,state:'conflict'}])).toBe(2)
 });
});
