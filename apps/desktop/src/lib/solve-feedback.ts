import { invoke } from '@tauri-apps/api/core';
import type { SolveHit, SolveResult } from './contracts';
import { recommendable } from './solve-view';

type Feedback = Pick<SolveHit,'id'|'readingGroup'|'trialNote'|'archived'>;

export async function refreshFeedback(result:SolveResult):Promise<SolveResult> {
  const ids=[...new Set([...result.hits,...(result.moreHits ?? [])].map(h=>h.id))];
  const rows=await invoke<Feedback[]>('get_solve_feedback',{ids});
  const latest=new Map(rows.map(row=>[row.id,row]));
  const merge=(hits:SolveHit[])=>hits.filter(hit=>latest.has(hit.id)).map(hit=>({...hit,...latest.get(hit.id)}))
    .sort((a,b)=>Number(recommendable(b))-Number(recommendable(a)));
  return {...result,hits:merge(result.hits),moreHits:merge(result.moreHits ?? [])};
}
