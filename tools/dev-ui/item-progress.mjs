import assert from 'node:assert/strict';
import path from 'node:path';
import { runLibraryProgressPages } from './library-progress-pages.mjs';
import { button, settle, pendingRead, releaseRead, configure } from './flow-helpers.mjs';
import { calls, heading, row, search } from './library-helpers.mjs';

function setup() {
  const f = window.__FSL_ACCEPTANCE__;
  f.progress = {
    'fixture:4': {
      readme: { state: 'failed', reason: '读取项目说明超时', retryable: true },
      classify: { state: 'waiting' }, queue: { state: 'done' }, card: { state: 'budget' },
    },
  };
  f.retryItem = ({ repoId }) => new Promise(resolve => {
    f.completeStep = () => {
      Object.assign(f.progress[repoId], { version: 'v2', readme: {state:'done'}, classify: {state:'pending',retryable:true} });
      resolve();
    };
  });
}

const region = page => page.getByRole('region', {name:'整理进度'});
const progress = (page, text) => region(page).getByText(text, {exact:true}).waitFor();
const select = (page, name) => page.getByTitle('fixture/' + name, {exact:true}).click();
async function change(page, card, notify = true) {
  await page.evaluate(({card, notify}) => {
    const f = window.__FSL_ACCEPTANCE__;
    f.progress['fixture:4'].card = {state:card};
    if (notify) f.emit('item-progress-changed','fixture:4');
  }, {card, notify});
}

export async function runItemProgress({ run, nav, output }) {
  await run('137-item-recover', async page => {
    await nav(page,'资料库');
    const filter = button(page,/^待 AI 整理\s*1$/);
    await filter.click();
    await heading(page,'pending');
    await settle(page);
    await page.screenshot({path:path.join(output,'pending.png')});
    const retry = button(page,'重试项目说明');
    await retry.waitFor();
    await page.getByText('读取项目说明超时',{exact:true}).waitFor();
    await page.getByText('等待可用额度',{exact:true}).waitFor();
    const before = (await calls(page,'list_library_view')).length;
    await retry.focus();
    await page.keyboard.press('Enter');
    await page.keyboard.press('Enter');
    await page.waitForFunction(() => !!window.__FSL_ACCEPTANCE__.completeStep);
    await page.evaluate(() => window.__FSL_ACCEPTANCE__.completeStep());
    await button(page,'重试场景归类').waitFor();
    assert.deepEqual(await calls(page,'retry_item_step'),[{accountId:'1',repoId:'fixture:4',step:'readme',version:'v1'}]);
    for (const cmd of ['retry_failed_ai_jobs','sync_github_stars','regenerate_library_card','star_github_recommendation_candidate']) assert.equal((await calls(page,cmd)).length,0);
    assert.equal((await calls(page,'list_library_view')).length,before);
    assert.equal(await filter.getAttribute('aria-pressed'),'true');
    await heading(page,'pending');
    return { retries: await calls(page,'retry_item_step') };
  },{prepare:setup});

  await run('138-item-narrow', async page => {
    await nav(page,'资料库');
    await select(page,'pending');
    await progress(page,'等待可用额度');
    await button(page,'重试项目说明').focus();
    await region(page).evaluate(el => el.scrollIntoView({block:'center'}));
    await settle(page);
    await page.screenshot({path:path.join(output,'narrow.png')});
    assert(await region(page).evaluate(el => el.scrollWidth <= el.clientWidth));
    await button(page,'返回').click();
    await change(page,'paused',false);
    await select(page,'pending');
    await progress(page,'已暂停');
    await page.reload();
    await page.getByRole('heading',{name:/验收数据/}).waitFor();
    await nav(page,'资料库');
    await select(page,'pending');
    await progress(page,'读取项目说明超时');
    await button(page,'重试项目说明').focus();
    await page.keyboard.press('Enter');
    await page.waitForFunction(()=>!!window.__FSL_ACCEPTANCE__.completeStep);
    await page.evaluate(()=>window.__FSL_ACCEPTANCE__.completeStep());
    await button(page,'重试场景归类').waitFor();
    assert.equal((await calls(page,'retry_item_step')).length,1);
    return {restored:true};
  },{prepare:setup,viewport:{width:720,height:560}});

  await run('139-item-order-focus', async page => {
    await nav(page,'资料库');
    await select(page,'pending');
    await progress(page,'等待可用额度');
    await configure(page,{delayNext:'get_item_progress'});
    await change(page,'queued');
    await pendingRead(page);
    await change(page,'paused');
    await progress(page,'已暂停');
    await releaseRead(page);
    await progress(page,'已暂停');
    await change(page,'cancelled',false);
    await page.evaluate(() => window.dispatchEvent(new Event('focus')));
    await progress(page,'已取消');
    await change(page,'running',false);
    await page.evaluate(() => document.dispatchEvent(new Event('visibilitychange')));
    await progress(page,'正在生成');
    await page.evaluate(() => {
      const f=window.__FSL_ACCEPTANCE__;
      // 模拟原生 IPC，新值不能直接修改上一次已交给页面的对象。
      f.items[3]={...f.items[3],hasCard:true,oneLiner:'用于测试的项目'};
      f.readmeMissing=true;
      f.progress['fixture:4']={readme:{state:'skipped'},queue:{state:'done'},card:{state:'done'},cardStamp:'new'};
      f.emit('item-progress-changed','fixture:4');
    });
    await progress(page,'已入库 · 中文说明已生成');
    await button(page,'不太准，让 AI 重写（会花一点钱）').waitFor();
    await button(page,/^AI 已整理\s*4$/).waitFor();
    assert.equal(await page.getByText('还有 1 个收藏没有中文说明').count(),0);
    const toggle = region(page).getByRole('button',{expanded:false});
    await toggle.focus();
    await page.keyboard.press('Space');
    await progress(page,'项目没有 README');
    assert.equal(await region(page).getByRole('button',{name:/^重试/}).count(),0);
    await page.screenshot({path:path.join(output,'generated.png')});
    return {reconciled:true};
  },{prepare:setup});

  await run('140-item-lib-pages-slow', async page => {
    await nav(page,'资料库');
    await heading(page,'paged-1');
    await progress(page,'已入库 · 中文说明已生成');
    await configure(page,{delayNext:'get_item_progress'});
    await row(page,60).click();
    await pendingRead(page);
    await row(page,61).click();
    await heading(page,'paged-61');
    await progress(page,'已入库 · 中文说明已生成');
    const top = () => row(page,61).evaluate(node => node.closest('[data-repo-id]').parentElement.scrollTop);
    const before = await top();
    assert(before>0);
    await search(page).focus();
    await releaseRead(page);
    await page.evaluate(() => {
      const f=window.__FSL_ACCEPTANCE__;
      f.progress={'paged:61':{card:{state:'confirmed'}}};
      for (const item of f.items) f.emit('item-progress-changed',item.id);
    });
    await progress(page,'已入库 · 中文说明已确认');
    await heading(page,'paged-61');
    assert(await search(page).evaluate(el=>document.activeElement===el));
    assert.equal(await top(),before);
    const ids = (await calls(page,'get_item_progress')).map(a=>a.repoId);
    assert.deepEqual(ids,['paged:1','paged:60','paged:61','paged:61']);
    return {ids,scroll:before};
  });

  await run('141-item-stale-retry', async page => {
    await nav(page,'资料库');
    await select(page,'pending');
    await button(page,'重试项目说明').dblclick();
    await page.waitForFunction(()=>!!window.__FSL_ACCEPTANCE__.completeStep);
    assert.equal((await calls(page,'retry_item_step')).length,1);
    await select(page,'cover');
    await progress(page,'已入库 · 中文说明已生成');
    await page.evaluate(()=>window.__FSL_ACCEPTANCE__.completeStep());
    await settle(page);
    await heading(page,'cover');
    await progress(page,'已入库 · 中文说明已生成');
    await select(page,'pending');
    await progress(page,'已入库 · 场景归类待处理');
    await configure(page,{switched:true});
    await change(page,'budget');
    await region(page).getByText(/账号已切换/).waitFor();
    assert.equal(await region(page).getByRole('button',{name:/^重试/}).count(),0);
    assert.equal((await calls(page,'retry_item_step')).length,1);
    await configure(page,{switched:false,progress:{}});
    await button(page,'刷新进度').click();
    await progress(page,'已入库 · 没有待办');
    return {isolated:true};
  },{prepare:setup});

  await run('142-item-retry-card', async page => {
    await nav(page,'资料库');
    await select(page,'pending');
    await button(page,'重试中文说明').click();
    await progress(page,'已入队');
    await progress(page,'等待可用额度');
    assert.equal(await region(page).getByRole('button',{name:/^重试/}).count(),0);
    assert.deepEqual(await calls(page,'retry_item_step'),[{accountId:'1',repoId:'fixture:4',step:'card',version:'v1'}]);
    for (const cmd of ['regenerate_library_card','retry_failed_ai_jobs','sync_github_stars']) assert.deepEqual(await calls(page,cmd),[]);
    return {queued:true};
  },{prepare:()=>{
    const f=window.__FSL_ACCEPTANCE__;
    f.progress={'fixture:4':{queue:{state:'done'},card:{state:'failed',reason:'网络连接失败',retryable:true}}};
    f.retryItem=({repoId})=>{ f.progress[repoId].card={state:'budget'}; };
  }});
  await runLibraryProgressPages({run,nav});
}
