import assert from 'node:assert/strict';
import { join } from 'node:path';
import { button,settle } from './flow-helpers.mjs';
import { connect,disconnect } from './flow-session.mjs';
import { startBackend } from './local-rework.mjs';

function prepare() {
  const api=window.__TAURI_INTERNALS__,raw=api.invoke;
  window.reads=[];
  api.invoke=async(cmd,args={})=>{
    if (cmd==='clear_github_token') await window.captureIPC('disconnect_tags');
    if (cmd==='save_github_token') await window.captureIPC('other_tags');
    if (!['list_library_view','get_library_detail','save_trial_record'].includes(cmd)) return raw(cmd,args);
    const result=await window.captureIPC(cmd,args);
    if(cmd==='list_library_view'){
      window.reads.push({filters:args.filters,count:result.totalCount,total:result.counts.total,ids:result.items.map(r=>r.id)});
      if(window.holdTag && args.filters.tag===window.holdTag) await new Promise(resolve=>window.releaseTag=resolve);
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
    await tagJourneys(ctx,backend,layoutOnly);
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

const tags=p=>p.getByRole('region',{name:'个人标签',exact:true});
const tagButton=(p,name)=>tags(p).getByTitle(name,{exact:true});
const long='第九个标签含引号%_长名称用于检查完整悬停文本';
const openFilters=async(p)=>{
  const trigger=button(p,'筛选');
  if(await trigger.count() && await trigger.getAttribute('aria-expanded')==='false')await trigger.click();
};
async function tagJourneys({run,nav,output},backend,layoutOnly){
  if(!layoutOnly) {
    await backend('start',{guest:false});
    await backend('seed_b2');
    await run('338-tags-edit-and-empty',async p=>{
      await nav(p,'资料库');await row(p,1).click();
      const trial=p.getByRole('region',{name:'我的试用记录',exact:true});
      await trial.waitFor();
      assert.equal(await tags(p).count(),0);
      const label="私人标签%_'";
      await button(trial,'记试用结论 / 加标签').click();
      const input=trial.getByLabel('添加个人标签',{exact:true});
      await input.fill(label);await input.press('Enter');await button(trial,'取消').click();
      assert.equal(await tags(p).count(),0);
      await button(trial,'记试用结论 / 加标签').click();
      await input.fill(label);await input.press('Enter');await button(trial,'保存').click();
      await tagButton(p,label).click();
      await p.waitForFunction(()=>window.reads.at(-1)?.filters.tag);
      const res=await last(p);
      assert.notEqual(res.filters.tag,label);assert.deepEqual(res.ids,['1:1']);
      await nav(p,'找方案');await nav(p,'资料库');
      await tagButton(p,label).waitFor();
      assert.equal(await tagButton(p,label).getAttribute('aria-pressed'),'true');
      await button(trial,'编辑').click();
      await button(trial,'移除标签 '+label).click();
      await button(trial,'保存').click();
      await row(p,2).waitFor();
      assert.equal(await tags(p).count(),0);
      assert.ok(!(await last(p)).filters.tag);
    },{prepare,backend});
    await backend('start',{guest:false});
    await backend('seed_tags');
    await run('339-tags-two-accounts-delayed',async p=>{
      await nav(p,'资料库');
      await p.evaluate(()=>window.holdTag='x');
      await tagButton(p,'X').click();
      await p.waitForFunction(()=>!!window.releaseTag);
      await disconnect(p);await nav(p,'资料库');
      await row(p,1).waitFor();
      assert.equal(await tags(p).count(),0);
      await nav(p,'打开设置');await connect(p);
      await nav(p,'资料库');await p.locator('[data-repo-id="2:6"]').waitFor();
      await p.evaluate(()=>window.releaseTag());await settle(p);
      assert.equal(await row(p,1).count(),0);
      assert.equal(await tagButton(p,'Y').count(),0);
      assert.equal(await tagButton(p,'X').getAttribute('aria-pressed'),'false');
      await tagButton(p,'X').click();
      await p.waitForFunction(()=>window.reads.at(-1)?.filters.tag==='other');
      assert.deepEqual((await last(p)).ids,['2:6']);
    },{prepare,backend});
  }
  let id=340;
  for (const [w,h] of [[720,560],[1280,820]]) for(const scale of [1,1.25,1.5]){
    const name=(id++)+'-tags-'+w+'-'+scale*100;
    await backend('start',{guest:false});
    await backend('seed_tags');
    await run(name,async p=>{
      await nav(p,'资料库');await row(p,1).waitFor();await openFilters(p);
      const group=tags(p);
      await tagButton(p,'X').waitFor();
      assert.equal(await group.locator('button[aria-pressed]').count(),8);
      assert.equal(await tagButton(p,long).count(),0);
      await button(group,'展开全部（9）').click();
      const choice=tagButton(p,long);
      await choice.click();
      await p.waitForFunction(()=>window.reads.at(-1)?.filters.tag==='last');
      await button(group,'收起').click();
      await choice.scrollIntoViewIfNeeded();
      assert.equal(await choice.getAttribute('aria-pressed'),'true');
      assert.ok(await choice.evaluate(el=>el.scrollWidth<=el.clientWidth+1));
      await p.screenshot({path:join(output,name+'.png')});
      await choice.click();
      await p.waitForFunction(()=>!window.reads.at(-1)?.filters.tag);
      await tagButton(p,'X').click();
      await p.waitForFunction(()=>window.reads.at(-1)?.filters.tag==='x');
      assert.deepEqual((await last(p)).ids.sort(),['1:1','1:2']);
      await query(p).fill('old');
      await p.waitForFunction(()=>window.reads.at(-1)?.filters.keyword==='old');
      assert.equal((await last(p)).count,0);
      await openFilters(p);
      await tagButton(p,'X').getByText('0',{exact:true}).waitFor();
      await tagButton(p,'X').click();
      await row(p,3).waitFor();
      assert.equal((await last(p)).count,1);
      assert.ok(!(await last(p)).filters.tag);
    },{prepare,backend,desktopPlatform:'windows',deviceScaleFactor:scale,viewport:{width:Math.round(w/scale),height:Math.round(h/scale)}});
  }
}
