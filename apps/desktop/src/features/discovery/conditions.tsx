import type {Check} from './results';
export type Hard={target_os:string[];target_arch:string[];require_offline:boolean;require_installer:boolean;require_gui:boolean;license_allow:string[]};
export type Plan={hard_constraints:Hard;preferences:string[];exclude_terms:string[];pushed_after:string|null;github_queries:string[];unsupported_notes:string[]};
type Token={key:string;label:string;group:number;remove:(copy:Plan)=>void};
const os:Record<string,string>={windows:'Windows',macos:'macOS',linux:'Linux',android:'Android',ios:'iOS',web:'网页端'};
const exclude:Record<string,string>={'cloud-paid-only':'仅付费云端','api-only':'纯接口','cli-only':'纯命令行',paper:'论文',tutorial:'教程','awesome-list':'资料清单'};
export function chips(p:Plan){
 const hard=p.hard_constraints,rows:Token[]=[];
 for(const k of ['target_os','target_arch'] as const)for(const v of hard[k]){
  rows.push({key:k+':'+v,label:(k==='target_os'?'系统：':'架构：')+(os[v]||v),group:0,remove:d=>d.hard_constraints[k]=hard[k].filter(s=>s!==v)});
 }
 for(const [k,label] of [['require_offline','离线可用'],['require_installer','有现成安装包'],['require_gui','图形界面']] as const){
  if(hard[k])rows.push({key:k,label,group:0,remove:d=>d.hard_constraints[k]=false})
 }
 if(hard.license_allow.length)rows.push({key:'license_allow',group:0,label:'协议：'+hard.license_allow.join(' / '),remove:d=>d.hard_constraints.license_allow=[]});
 if(p.pushed_after)rows.push({key:'pushed_after',group:0,label:p.pushed_after+' 以来有维护',remove:d=>d.pushed_after=null});
 for(const v of p.preferences)rows.push({key:'prefer:'+v,group:1,label:'优先：'+v,remove:d=>d.preferences=d.preferences.filter(x=>x!==v)});
 for(const v of p.exclude_terms)rows.push({key:'exclude:'+v,group:2,label:'排除：'+(exclude[v]||v),remove:d=>d.exclude_terms=d.exclude_terms.filter(x=>x!==v)});
 return rows
}
export const stateOf=(checks:Check[])=>checks.some(v=>v.state==='conflict')?2:checks.some(v=>v.state==='unverified')?1:0;
export function Conditions({plan,apply}:{plan:Plan;apply:(p:Plan)=>void}){
 const tokens=chips(plan);
 return <>
  <div className="text-xs text-on-surface-variant">公开搜索词 · {plan.github_queries.join(' / ')}</div>
  {['硬条件','优先偏好','已排除'].map((name,i)=>{
    const group=tokens.filter(t=>t.group===i);
    return group.length?<div key={name} className="public-filters"><strong>{name}</strong>
     {group.map(t=><button key={t.key} aria-label={'移除条件 '+t.label} className={'rounded-full px-2.5 text-xs '+['border border-primary/30 bg-accent text-accent-foreground','bg-success-soft text-success','bg-error-container text-on-error-container'][i]}
       onClick={()=>{const copy=structuredClone(plan);t.remove(copy);apply(copy)}}>{t.label} ×</button>)}
    </div>:null
  })}
  {plan.unsupported_notes.map(n=><div key={n} className="text-xs">提示：「{n}」无法仅凭公开项目说明或发行版附件自动证实，以下结果需你点开详情自行核对。</div>)}
 </>
}
export function Proof({plan,checks,verify,busy}:{plan:Plan;checks:Check[];verify:(older:boolean)=>void;busy:boolean}){
 const status=stateOf(checks),labels=new Map(chips(plan).map(t=>[t.key,t.label]));
 const pending=checks.filter(c=>c.state==='unverified');
 const review=pending[0]??checks.find(c=>c.state==='conflict');
 const pkg=(pending.length?pending:checks).find(c=>c.key==='require_installer'||c.key.startsWith('target_'));
 if(!checks.length)return null;
 const tone = status === 2
   ? 'border-error/40 bg-error-container/50 text-foreground'
   : status === 1
     ? 'border-dashed border-warning-border bg-warning-soft'
     : 'border-success-border bg-success-soft';
 return <div className={'discovery-evidence rounded-lg border p-2.5 ' + tone}>
   <details className="group"><summary>{['已核实依据','待确认','条件冲突'][status]} · {checks.length} 项</summary>
   {checks.map(c=><div key={c.key} className="mt-2">
    <b>{labels.get(c.key)} · {c.state==='satisfied'?'满足':c.state==='conflict'?'冲突':'待确认'} </b>
    <a href={c.href} target="_blank" rel="noreferrer">{c.line}</a>
    <small className="block">{[c.os,c.arch,c.tag].filter(Boolean).join(' · ')} 核对于 {new Date(c.checkedAt*1000).toLocaleString()}{Date.now()/1000-c.checkedAt>3600?' · 证据已过期':''}</small>
   </div>)}</details>
   {review&&<div><span className="group-has-[details[open]]:hidden">{pending[0]?.line} </span><button className="cursor-pointer font-medium text-primary disabled:opacity-50" disabled={busy} onClick={()=>verify(!!pkg?.tag)}>{pkg?.tag?'查更早正式版':pkg?'核验此项目安装包':'核验此项目说明'}</button></div>}
 </div>
}
