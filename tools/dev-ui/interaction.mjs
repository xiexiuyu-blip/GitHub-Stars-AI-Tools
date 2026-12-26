import assert from 'node:assert/strict';
import { join } from 'node:path';
import { calls, initPages, row, unseen } from './library-helpers.mjs';
import { button, configure, settle, pendingRead, releaseRead } from './flow-helpers.mjs';
import { trialJourneys } from './trial-drafts.mjs';

const writes = p => calls(p,'set_library_reading');
const status = p => p.evaluate(() => window.__FSL_ACCEPTANCE__.items.map(item => item.readingGroup));
const selected = p => p.locator('[data-repo-id][aria-current=true]').first().getAttribute('data-repo-id');
const copies = p => p.evaluate(() => window.__FSL_ACCEPTANCE__.clipboardWrites.length);
const capture = (p,output,name) => p.screenshot({path:join(output,name+'.png')});
const focus = async trigger => assert.ok(await trigger.evaluate(el=>el===document.activeElement));

// 同一实体键未松开。首次按下后重复事件覆盖筛选回读、自动选择下一行的时间。
async function hold(p,key) {
  await p.keyboard.down(key);
  await p.waitForTimeout(280);
  for (let i=0;i<6;i++) {
    await p.keyboard.down(key);
    await p.waitForTimeout(70);
  }
  await p.keyboard.up(key);
  await settle(p);
}

async function repeats(p,nav) {
  await initPages(p,nav,6);
  const original=await status(p);
  const proof=[];
  for (const [key,group] of [['x','dropped'],['t','want'],['u','in_use']]) {
    await row(p,1).click();
    const before=(await writes(p)).length;
    await hold(p,key);
    const after=await status(p);
    assert.deepEqual(after,[group,...original.slice(1)]);
    assert.equal((await writes(p)).length,before+1);
    await unseen(p,5).waitFor();
    await button(p,'撤销').click();
    await unseen(p,6).waitFor();
    assert.deepEqual(await status(p),original);
    assert.equal((await writes(p)).length,before+2);
    proof.push({key,after,undo:await status(p)});
  }
  await row(p,1).click();
  await hold(p,'c');
  assert.equal(await copies(p),1);
  await p.keyboard.press('c');
  await p.waitForFunction(()=>window.__FSL_ACCEPTANCE__.clipboardWrites.length===2);
  for(const key of ['j','k','ArrowDown','ArrowUp']){
    const at=key==='j'||key==='ArrowDown'?3:1;
    await p.keyboard.down(key);await settle(p);await p.keyboard.down(key);await p.keyboard.up(key);
    await row(p,at).locator('xpath=ancestor::*[@aria-current="true"]').waitFor();
  }
  await p.keyboard.press('x');await unseen(p,5).waitFor();
  await p.keyboard.press('x');await unseen(p,4).waitFor();
  assert.deepEqual(await status(p),['dropped','dropped',...original.slice(2)]);
  return {proof,copies:await copies(p),writes:await writes(p)};
}

async function menus(p,nav) {
  await nav(p,'资料库');
  await p.locator('[data-repo-id="fixture:1"]').waitFor();
  const first=await selected(p);
  const guard = async trigger=>{
    await trigger.click();
    assert.equal(await trigger.getAttribute('aria-expanded'),'true');
    for(const key of ['x','t','u','c','j','/'])await p.keyboard.press(key);
    await settle(p);
    assert.equal(await selected(p),first);
    assert.equal(await p.locator('#library-search:focus').count(),0);
    assert.equal(await trigger.getAttribute('aria-expanded'),'true');
    await p.keyboard.press('Escape');
    assert.equal(await trigger.getAttribute('aria-expanded'),'false');
    await focus(trigger);
    assert.deepEqual(await writes(p),[]);
    assert.equal((await calls(p,'copy_item_for_codex')).length,0);
  };
  await guard(button(p,'快速操作'));
  await guard(button(p,'查看通知和任务状态'));
  await p.setViewportSize({width:720,height:560});
  await guard(button(p,'筛选'));
  await guard(p.locator('.app-topbar .reading-trigger, header .reading-trigger').first());
  await p.keyboard.press('/');
  await focus(p.locator('#library-search'));
  await p.keyboard.press('x');
  assert.equal(await p.locator('#library-search').inputValue(),'x');
  assert.deepEqual(await writes(p),[]);
  return {guarded:4};
}

async function sizing(p,nav,output,name) {
  await nav(p,'资料库');
  const rows=[];
  for(const [width,height] of [[720,560],[480,373]]){
    await p.setViewportSize({width,height});
    const target=p.locator('[data-repo-id][aria-current=true]').first();
    await target.waitFor();
    await p.evaluate(()=>document.fonts.ready);
    await settle(p);
    const room=await target.evaluate(el=>{
      const r=el.closest('[tabindex="-1"]').getBoundingClientRect();
      return {height:r.height,row:el.getBoundingClientRect().height};
    });
    assert.ok(room.height>=room.row,JSON.stringify(room));
    await button(p,'筛选').click();
    const panel=p.locator('#library-filters');
    const last=panel.getByRole('button',{name:/^已归档/});
    await panel.hover();await p.mouse.wheel(0,1800);
    await p.waitForFunction(()=>{
      const el=[...document.querySelectorAll('#library-filters button')].at(-1);
      if(!el)return false;
      const {top,bottom,x,width}=el.getBoundingClientRect();
      return [top+1,bottom-1].every(y=>el.contains(document.elementFromPoint(x+width/2,y)));
    });
    const rect=await last.boundingBox();
    await capture(p,output,name+'-'+width);
    await last.click();
    await p.waitForFunction(()=>window.__FSL_ACCEPTANCE__.calls.some(c=>c.command==='list_library_view'&&c.args.filters.maintenance==='archived'));
    await p.locator('[data-repo-id="fixture:3"]').waitFor();
    rows.push({width,height,room,rect});
    await p.keyboard.press('Escape');
    await button(p,'清空筛选').click();
    await p.locator('[data-repo-id="fixture:1"]').waitFor();
  }
  return rows;
}

async function today(p) {
  const row=p.locator('[data-repo-id="fixture:1"]').first();
  await row.click();
  for (const flags of [{isComposing:true},{keyCode:229},{altKey:true},{shiftKey:true},{ctrlKey:true},{metaKey:true}]) {
    await row.dispatchEvent('keydown',{key:'x',bubbles:true,...flags});
  }
  await p.evaluate(()=>{
    Object.defineProperty(document,'hasFocus',{value:()=>false,configurable:true});
  });
  await p.keyboard.press('t');
  await p.evaluate(()=>{delete document.hasFocus});
  assert.deepEqual(await writes(p),[]);
  await configure(p,{delayNext:'set_library_reading'});
  await hold(p,'u');
  await pendingRead(p);
  await releaseRead(p);
  await button(p,'撤销').click();
  await settle(p);
  assert.deepEqual((await writes(p)).map(x=>x.group),['in_use','unseen']);
  await hold(p,'c');
  assert.equal(await copies(p),1);
  return {writes:await writes(p),copies:await copies(p)};
}

async function occluded(p,nav) {
  await nav(p,'资料库');
  const row=p.locator('[data-repo-id][aria-current=true]').first();
  await row.waitFor();
  // 截断滚动区，行自身仍有尺寸，详情由窄窗隐藏。
  await row.evaluate(el=>{el.closest('[tabindex="-1"]').style.cssText='flex:none;height:0;overflow:auto';});
  for(const key of ['x','t','u','c'])await p.keyboard.press(key);
  await settle(p);
  assert.deepEqual(await writes(p),[]);
  assert.equal((await calls(p,'copy_item_for_codex')).length,0);
  await p.setViewportSize({width:1280,height:820});
  await p.getByRole('heading',{name:'cover',exact:true}).waitFor();
  await p.keyboard.press('x');
  await button(p,'撤销').waitFor();
  assert.deepEqual((await writes(p)).map(w=>w.group),['dropped']);
}

async function feedback(p,nav,output) {
  await nav(p,'资料库');
  const first=p.locator('[data-repo-id="fixture:1"]');
  await first.click();
  const proof=[];
  async function check(text,icon) {
    const entry=p.getByRole('status').filter({hasText:text}).last();
    await entry.waitFor();
    const value=await entry.locator('.material-symbols-outlined').first().textContent();
    assert.equal(value,icon);
    proof.push([await entry.innerText(),value]);
  }
  for(const readingFailure of ['zero','reject']) {
    await configure(p,{readingFailure});
    await p.keyboard.press('t');
    await check(readingFailure==='zero'?/没有改动/:/保存失败/,'error');
    assert.deepEqual(await status(p),Array(4).fill('unseen'));
  }
  await configure(p,{readingFailure:null});
  for(const i of [1,2,3,4]){
    await p.locator('[data-repo-id="fixture:'+i+'"]').click();
    await p.keyboard.press('t');
    await p.waitForFunction(n=>[...document.querySelectorAll('button')].filter(el=>el.innerText==='撤销').length===n,i);
  }
  await check(/已标为/,'check_circle');
  await p.evaluate(()=>{navigator.clipboard.writeText=async()=>{throw Error('测试未授权')}});
  await p.keyboard.press('c');
  await check(/复制失败|没有复制|没能自动复制/,'error');
  assert.equal(await button(p,'撤销').count(),4);
  await capture(p,output,'455-actions-and-error');
  await button(p,'撤销').first().click();
  await p.waitForFunction(()=>window.__FSL_ACCEPTANCE__.items[0].readingGroup==='unseen');
  await nav(p,'收集');
  await p.getByRole('textbox',{name:'粘贴内容'}).fill('https://x.com/fixture/status/42');
  await button(p,'加入收集箱（1）').click();
  await configure(p,{failNext:'set_inbox_status'});
  await button(p,'归档').first().click();
  await check(/读取失败/,'error');
  await nav(p,'打开设置');await nav(p,'外观与关于');
  await configure(p,{failNext:'clear_reading_cache'});
  await button(p,'清空阅读译文缓存').click();await button(p,'确认清空译文缓存').click();
  await check(/清空译文缓存失败/,'error');
  return proof;
}

export async function runInteraction({run,nav,output}){
  for(const [i,desktopPlatform] of ['macos','windows'].entries()){
    const opts={desktopPlatform,viewport:{width:1280,height:820}};
    await run((448+i)+'-lib-pages-held-'+desktopPlatform,p=>repeats(p,nav),opts);
    await run((450+i)+'-guard-menus-'+desktopPlatform,p=>menus(p,nav),opts);
    const name=(452+i)+'-filter-wheel-'+desktopPlatform;
    await run(name,p=>sizing(p,nav,output,name),opts);
  }
  await run('454-today-modifiers-and-slow',today);
  await run('455-feedback-and-actions',p=>feedback(p,nav,output));
  await run('456-guard-hidden-rows',p=>occluded(p,nav),{viewport:{width:720,height:560}});
  await trialJourneys({run,nav,output});
}
