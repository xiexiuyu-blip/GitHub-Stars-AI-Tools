import assert from 'node:assert/strict';
import path from 'node:path';
import { button, configure, question, settle } from './flow-helpers.mjs';
import { calls } from './library-helpers.mjs';
import { restoreFixture, schedule, timerFixture } from './restore-checks.mjs';

const submit = '确认清空';
const done = '本机数据已清空';
const retries = '只重试未完成的步骤';
const title = page => page.getByRole('heading', { name: done, exact: true });
const dialog = page => page.getByRole('dialog', {name:'确认清空本机数据', exact:true});
const trace = page => page.evaluate(() => window.__FSL_ACCEPTANCE__.calls
  .map(c => c.command).filter(name => name.startsWith('clear_') || name.includes('restart')));
const snapshot = page => page.evaluate(async () => {
  const invoke = window.__TAURI_INTERNALS__.invoke;
  return [(await invoke('get_github_auth_state')).hasToken, window.__FSL_ACCEPTANCE__.items.length,
    (await invoke('get_backup_status')).restoreState, localStorage.getItem('fox-stars-lab-settings')];
});
const noWelcome = async page => {
  for (const name of ['开始设置','先逛逛工作台','连接 GitHub','先去收集']) assert.equal(await button(page,name).count(),0,name);
};
async function confirm(page) {
  await button(page,'外观与关于').click();
  await button(page,'清空本机数据').press('Enter');
  await dialog(page).waitFor();
}
async function keyboardFocus(target) {
  await target.waitFor();
  assert(await target.evaluate(el => el === document.activeElement && el.getBoundingClientRect().bottom <= innerHeight &&
    el.getBoundingClientRect().top >= 0 && document.documentElement.scrollWidth <= innerWidth), '焦点与按钮应在窗口内');
}
export async function runClearChecks({run,nav,output}) {
  const sizes = [{width:720,height:560},{width:1280,height:820}];
  for (const [i,platform] of ['macos','windows'].entries()) {
    const pending = i === 0;
    const id = (275+i)+'-clear-refused-'+platform;
    await run(id, async page => {
      await nav(page,'找方案');
      await question(page).fill('保留未提交的找方案草稿');
      await page.evaluate(() => localStorage.setItem('fox-stars-lab-settings','keep'));
      if (pending) {
        await schedule(page,nav);
        await nav(page,'稍后重启');
      } else {
        await configure(page,{clearRefusal:'资料库有待核对用量，不能清空。可继续查看费用或备份现有资料。'});
        await nav(page,'打开设置');
      }
      const before = await snapshot(page);
      assert.deepEqual(before,[true,4,pending?'pending':'none','keep']);
      await confirm(page);
      await button(page,submit).click();
      await page.waitForFunction(() => window.__FSL_ACCEPTANCE__.calls.some(c=>c.command==='clear_local_database'));
      await settle(page);
      assert.deepEqual(await trace(page),['clear_local_database']);
      assert.deepEqual(await snapshot(page),before);
      await noWelcome(page);
      const reason = pending ? '待完成的恢复' : '待核对用量';
      await dialog(page).getByText(reason,{exact:false}).waitFor();
      const jump = button(page,pending?'查看备份、恢复与导出':'查看额度与自动整理');
      await keyboardFocus(jump);
      assert.equal(await page.getByText('重试中',{exact:true}).count(),0);
      assert.equal(await button(page,'重试清空本机数据').count(),0);
      await page.screenshot({path:path.join(output,id+'.png')});
      await page.setViewportSize(sizes[1-i]);
      await keyboardFocus(jump);
      await page.keyboard.press('Enter');
      const tab = button(page,pending?'备份、恢复与导出':'额度与自动整理');
      await page.waitForFunction(() => document.querySelector('nav[aria-label="设置分类"] button[aria-current="page"]')===document.activeElement);
      assert.equal(await tab.getAttribute('aria-current'),'page');
      if(pending) await button(page,'立即重启并完成恢复').waitFor();
      await confirm(page);
      await button(page,submit).press('Enter');
      await keyboardFocus(jump);
      await page.keyboard.press('Enter');
      await keyboardFocus(tab);
      assert.equal(await tab.getAttribute('aria-current'),'page');
      assert.deepEqual(await trace(page),['clear_local_database','clear_local_database']);
      assert.deepEqual(await snapshot(page),before);
      await nav(page,'找方案');
      assert.equal(await question(page).inputValue(),'保留未提交的找方案草稿');
      return {before,after:await snapshot(page),trace:await trace(page),reason};
    }, {desktopPlatform:platform,prepare:restoreFixture,viewport:sizes[i]});
    const success = (277+i)+'-clear-complete-'+platform;
    await run(success, async page => {
      await nav(page,'打开设置');
      await confirm(page);
      const hint = i===0?'请按 ⌘Q 完全退出后重新打开。':'请退出应用后重新打开。';
      await dialog(page).getByText('完成后，'+hint,{exact:true}).waitFor();
      await button(page,submit).click();
      await page.waitForFunction(() => window.__FSL_ACCEPTANCE__.items.length===0);
      await settle(page);
      await noWelcome(page);
      await keyboardFocus(title(page));
      await page.getByText(hint,{exact:true}).waitFor();
      assert.deepEqual(await trace(page),['clear_local_database']);
      assert.equal(await page.getByRole('button').count(),0);
      await page.screenshot({path:path.join(output,success+'.png')});
      await page.setViewportSize(sizes[i]);
      await keyboardFocus(title(page));
      await page.evaluate(()=>{ document.dispatchEvent(new Event('visibilitychange')); window.dispatchEvent(new Event('focus')); });
      await page.reload();
      await keyboardFocus(title(page));
      await noWelcome(page);
      assert.deepEqual(await page.evaluate(()=>window.__FSL_ACCEPTANCE__.calls.map(c=>c.command)),['get_backend_status']);
      return {hint,refresh:true};
    },{desktopPlatform:platform,viewport:sizes[1-i]});
  }
  await run('279-clear-cancel-retry-double-click',async page=>{
    await nav(page,'资料库');
    const filter=page.getByRole('textbox',{name:'搜索资料库'});
    await filter.fill('封面');
    await page.waitForFunction(()=>window.__FSL_ACCEPTANCE__.calls.some(c=>c.command==='list_library_view' && JSON.stringify(c.args).includes('封面')));
    await nav(page,'打开设置');
    const trigger=button(page,'清空本机数据');
    await confirm(page);
    await keyboardFocus(button(page,'取消'));
    await page.keyboard.press('Escape');
    await dialog(page).waitFor({state:'hidden'});
    await keyboardFocus(trigger);
    assert.deepEqual(await trace(page),[]);
    await configure(page,{clearRefusal:'当前资料库无法独占或收齐日志，已停止恢复：busy'});
    await trigger.press('Enter');
    await button(page,submit).press('Enter');
    await dialog(page).getByRole('alert').filter({hasText:'本机数据仍在使用'}).waitFor();
    await keyboardFocus(button(page,'重试清空'));
    await button(page,'取消').click();
    await nav(page,'资料库');
    assert.equal(await filter.inputValue(),'封面');
    await button(page,'重试清空本机数据').click();
    await dialog(page).waitFor();
    assert.deepEqual(await trace(page),['clear_local_database']);
    await configure(page,{clearRefusal:'',delayNext:'clear_local_database'});
    await button(page,submit).evaluate(el=>{el.click();el.click();});
    await page.waitForFunction(()=>window.__FSL_ACCEPTANCE__.pendingReads.length===1);
    await page.keyboard.press('Escape');
    assert.equal(await button(page,'取消').isDisabled(),true);
    assert.deepEqual(await trace(page),['clear_local_database','clear_local_database']);
    await page.evaluate(()=>window.__FSL_ACCEPTANCE__.pendingReads.shift()());
    await title(page).waitFor();
    assert.equal(await page.evaluate(()=>window.__FSL_ACCEPTANCE__.clear.effects.filter(x=>x==='资料库').length),1);
    return {cancelled:1,refused:1,unlinked:1};
  },{viewport:sizes[0]});

  await run('280-clear-busy-revocation-retry',async page=>{
    await nav(page,'打开设置');
    await confirm(page);
    const before=await snapshot(page);
    const denied = [['还有请求正在结算，已保留资料库。','请求正在结算'],
      ['无法确认额度与授权状态','付费 AI 权限'],['资料库仍有任务在使用','仍在使用'],
      ['无法保存清空进度','文件夹的读写权限']];
    for(const [index,[reason,visible]] of denied.entries()){
      await configure(page,{clearRefusal:reason});
      await button(page,index===0?submit:'重试清空').click();
      await dialog(page).getByRole('alert').filter({hasText:visible}).waitFor();
      assert.deepEqual(await snapshot(page),before);
      assert.deepEqual(await page.evaluate(()=>window.__FSL_ACCEPTANCE__.clear.effects),[]);
      await noWelcome(page);
    }
    assert.deepEqual(await trace(page),denied.map(()=>'clear_local_database'));
    return {refused:denied.length,sideEffects:0};
  },{desktopPlatform:'windows'});

  const all=['资料库','OpenAI 密钥','OpenAI 兼容服务密钥','Anthropic 密钥','检索服务密钥','本机设置','GitHub 令牌','清空进度记录'];
  for(const [i,failed] of ['OpenAI 兼容服务密钥','检索服务密钥','本机设置','GitHub 令牌'].entries()){
    await run((281+i)+'-clear-partial-'+['provider','embedding','settings','github'][i],async page=>{
      await configure(page,{failStep:failed});
      await nav(page,'打开设置');
      await confirm(page);
      await button(page,submit).click();
      const pending=page.getByRole('heading',{name:'资料库已清空，还有步骤未完成',exact:true});
      await keyboardFocus(pending);
      const effects=()=>page.evaluate(()=>window.__FSL_ACCEPTANCE__.clear.effects);
      const before=all.slice(0,all.indexOf(failed));
      assert.deepEqual(await effects(),before);
      assert.equal(await title(page).count(),0);
      await noWelcome(page);
      assert((await page.getByRole('alert').innerText()).includes('还需清理'+failed));
      await page.reload();
      await keyboardFocus(pending);
      assert.deepEqual(await effects(),before);
      assert.deepEqual(await calls(page,'get_github_auth_state'),[]);
      await page.keyboard.press('Tab');
      await keyboardFocus(button(page,retries));
      await page.keyboard.press('Enter');
      await keyboardFocus(title(page));
      assert.deepEqual(await effects(),all);
      assert.deepEqual(await trace(page),['clear_local_database']);
      return {failed,before,after:await effects()};
    },{desktopPlatform:i%2?'macos':'windows',viewport:sizes[i%2]});
  }

  await run('285-clear-lost-acknowledgement',async page=>{
    await nav(page,'打开设置');
    await confirm(page);
    await page.evaluate(()=>{
      const host=window.__TAURI_INTERNALS__,invoke=host.invoke;
      let lost=false;
      host.invoke=async(cmd,args)=>{
        if(cmd==='get_backend_status'&&lost){lost=false;throw Error('模拟状态回执丢失');}
        const result=await invoke(cmd,args);
        if(cmd==='clear_local_database'){lost=true;throw Error('模拟清空回执丢失');}
        return result;
      };
    });
    await button(page,submit).click();
    await keyboardFocus(button(page,'重新核对'));
    await noWelcome(page);
    assert.equal(await button(page,'取消').isDisabled(),true);
    await page.keyboard.press('Enter');
    await keyboardFocus(title(page));
    assert.deepEqual(await trace(page),['clear_local_database']);
    return {lost:2,unlinked:1};
  });
  await run('286-clear-cache-retry',async page=>{
    await nav(page,'打开设置');
    await confirm(page);
    await page.evaluate(()=>{
      const remove=Storage.prototype.removeItem;
      Storage.prototype.removeItem=function(key) {
        if(key==='fox-stars-lab-settings'){Storage.prototype.removeItem=remove;throw Error('模拟临时副本被占用');}
        return remove.call(this,key);
      };
    });
    await button(page,submit).click();
    await page.getByRole('alert').filter({hasText:'临时副本'}).waitFor();
    assert.equal(await title(page).count(),0);
    await button(page,retries).click();
    await title(page).waitFor();
    assert.deepEqual(await trace(page),['clear_local_database']);
    return {cacheRetries:1,unlinked:1};
  });
  await run('287-clear-late-response-timer-on',async page=>{
    await page.waitForFunction(()=>window.__FSL_ACCEPTANCE__.timerCount()===1 && window.__FSL_ACCEPTANCE__.lastSync);
    await nav(page,'打开设置');
    await configure(page,{delayNext:'get_app_identity'});
    await confirm(page);
    await page.waitForFunction(()=>window.__FSL_ACCEPTANCE__.pendingReads.length===1);
    await button(page,submit).press('Enter');
    await keyboardFocus(title(page));
    await page.evaluate(()=>{
      const fixture=window.__FSL_ACCEPTANCE__;
      fixture.pendingReads.shift()();
      fixture.show(false);
      fixture.advance(30);
      fixture.show(true);
    });
    await settle(page);
    await keyboardFocus(title(page));
    await noWelcome(page);
    assert.equal(await page.evaluate(()=>window.__FSL_ACCEPTANCE__.timerCount()),0);
    assert.equal((await calls(page,'sync_github_stars')).length,1);
    assert.deepEqual(await trace(page),['clear_local_database']);
    return {startupSync:1,lateResponse:1,addedSync:0,activeTimers:0};
  },{prepare:timerFixture});
}
