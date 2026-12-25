import assert from 'node:assert/strict';
import { join } from 'node:path';
import { button,settle } from './flow-helpers.mjs';
import { startBackend } from './local-rework.mjs';

function prepare() {
  const api=window.__TAURI_INTERNALS__,raw=api.invoke;
  window.reads=[];
  api.invoke=async(cmd,args={})=>{
    if (!['list_library_view','get_library_detail','save_trial_record'].includes(cmd)) return raw(cmd,args);
    const result=await window.captureIPC(cmd,args);
    if(cmd==='list_library_view'){
      window.reads.push({filters:args.filters,count:result.totalCount,total:result.counts.total,ids:result.items.map(r=>r.id)});
      if(window.holdSort===args.filters.sort)await new Promise(resolve=>window.releaseSort=resolve);
    }
    return result;
  };
}
const query=p=>p.getByLabel('搜索资料库',{exact:true});
const row=(p,n)=>p.locator('[data-repo-id="1:'+n+'"]');
const last=p=>p.evaluate(()=>window.reads.at(-1));
async function order(p,sort,n,keyword='抠图'){
  await p.waitForFunction(([sort,keyword])=>{
    const r=window.reads.at(-1)?.filters;
    return r && r.sort===sort && (r.keyword||'')===keyword && r.offset===0;
  },[sort,keyword]);
  await row(p,n).waitFor();
  await settle(p);
  const res=await last(p);
  assert.equal(res.count,83);
  assert.equal(res.total,83);
  assert.equal(res.ids[0],'1:'+n);
  assert.deepEqual(await p.locator('[data-repo-id]').evaluateAll(els=>els.map(el=>el.dataset.repoId)),res.ids);
}
export async function runLibraryThree(ctx,layoutOnly=false) {
  const {run,nav,output}=ctx;
  const {backend,close}=startBackend();
  try {
    if(layoutOnly)return;
    await backend('start',{guest:false});
    await backend('seed_sort');
    await run('337-library-sort-session',async p=>{
      await nav(p,'资料库');
      const sort=p.getByRole('combobox',{name:'排序',exact:true});
      await order(p,'starred',83,'');
      await query(p).fill('抠图');
      await order(p,'relevance',1);
      await sort.selectOption({label:'最新收藏'});
      await order(p,'starred',83);
      await row(p,83).getByText(/匹配英文：remove background/i).waitFor();
      await query(p).clear();
      await order(p,'starred',83,'');
      await query(p).fill('抠图');
      await order(p,'starred',83);
      await button(p,'加载更多').click();
      await row(p,1).click();
      assert.equal((await last(p)).filters.offset,80);
      await p.getByRole('heading',{name:'sort-1',exact:true}).waitFor();
      await nav(p,'今日');await nav(p,'资料库');
      await row(p,1).waitFor();
      assert.equal(await sort.inputValue(),'starred');
      assert.equal((await last(p)).ids.length,83);
      await p.getByRole('heading',{name:'sort-1',exact:true}).waitFor();
      await p.screenshot({path:join(output,'337-retained.png')});
      await sort.selectOption({label:'相关度'});
      await order(p,'relevance',1);
      assert.equal((await last(p)).ids.length,80);
      await sort.selectOption({label:'星标最多'});
      await order(p,'stars',3);
      await sort.selectOption({label:'最近更新'});
      await order(p,'updated',4);
      await p.evaluate(()=>window.holdSort='stars');
      await sort.selectOption('stars');
      await p.waitForFunction(()=>!!window.releaseSort);
      await sort.selectOption('starred');
      await order(p,'starred',83);
      await p.evaluate(()=>window.releaseSort());await settle(p);
      await order(p,'starred',83);
      await button(p,'清空筛选').click();
      await order(p,'starred',83,'');
      assert.equal(await sort.inputValue(),'auto');
      await query(p).fill('抠图');await order(p,'relevance',1);
    },{prepare,backend});
  } finally {await close();}
}
