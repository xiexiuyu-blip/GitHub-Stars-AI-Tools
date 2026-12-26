import assert from 'node:assert/strict';
import { button, settle } from './flow-helpers.mjs';
import { calls } from './library-helpers.mjs';

const restart = 'restart_for_pending_restore';
const submit = '立即重启并完成恢复';
const waiting = '已安排恢复，重新启动后才会生效。现在新增或修改的内容可能被备份覆盖。';

export function restoreFixture() {
  const f = window.__FSL_ACCEPTANCE__;
  const host = window.__TAURI_INTERNALS__;
  const invoke = host.invoke;
  host.invoke = async (key, args) => {
    const result = await invoke(key, args);
    if (key === 'list_backups') return [{fileName:'manual-fixture.sqlite3',kind:'manual',createdAt:'2026-10-03T12:00:00Z',bytes:4096,repositoryCount:1,schemaVersion:'044'}];
    if (key === 'get_backup_status') return {...result, ...(f.forcedStatus ? {restoreState:f.forcedStatus} : {}),
      lastRestore:{ok:true,fileName:'old.sqlite3'}};
    if (key === 'restart_for_pending_restore') {
      if (f.onRestart) throw new Error(f.onRestart);
      if (f.holdRestart) await new Promise(done => { f.finishRestart = done; });
    }
    return result;
  };
}

export async function schedule(page, nav) {
  await nav(page, '打开设置');
  await nav(page, '备份、恢复与导出');
  await button(page, '恢复到这一份…').click();
  await button(page, '继续恢复').click();
  await page.getByText(waiting, {exact:true}).waitFor();
  assert.deepEqual(await calls(page, 'request_restore_backup'), [{fileName:'manual-fixture.sqlite3'}]);
  assert.equal(await page.getByText('备份已恢复', {exact:true}).count(), 0);
}

export function timerFixture(name) {
  const f = window.__FSL_ACCEPTANCE__;
  const host = window.__TAURI_INTERNALS__;
  const invoke = host.invoke;
  const enabled = name.endsWith('-on');
  host.invoke = async (key, args) => {
    const result = await invoke(key, args);
    if (key === 'get_app_settings') result.sync = {enableAutoSync:enabled, autoSyncInterval:30};
    return result;
  };
  const timers = new Map();
  const interval = 30 * 60000;
  const nativeSet = window.setInterval.bind(window);
  const nativeClear = window.clearInterval.bind(window);
  let now = 0, id = -1;
  f.registered = 0;
  window.setInterval = (fn, ms, ...args) => {
    if (ms !== interval) return nativeSet(fn, ms, ...args);
    timers.set(--id, {fn, next:now+ms}); f.registered++; return id;
  };
  window.clearInterval = key => { if (!timers.delete(key)) nativeClear(key); };
  f.advance = mins => {
    now += mins * 60000;
    for (const timer of timers.values()) if (now >= timer.next) {
      timer.next = now + interval;
      timer.fn();
    }
  };
  f.timerCount = () => timers.size;
  f.show = visible => {
    Object.defineProperty(document, 'hidden', {configurable:true, value:!visible});
    Object.defineProperty(document, 'visibilityState', {configurable:true, value:visible ? 'visible' : 'hidden'});
    document.dispatchEvent(new Event('visibilitychange'));
    window.dispatchEvent(new Event(visible ? 'focus' : 'blur'));
  };
}

export async function runRestoreChecks({run, nav}) {
  for (const [id, platform] of [[270,'macos'],[271,'windows']]) {
    await run(id+'-restore-'+platform, async page => {
      await schedule(page, nav);
      await button(page, '稍后重启').click();
      await nav(page,'GitHub 账号与同步'); await nav(page,'备份、恢复与导出');
      await button(page, submit).waitFor();
      await page.evaluate(() => document.dispatchEvent(new Event('visibilitychange')));
      assert.deepEqual(await calls(page, restart), []);
      await page.evaluate(() => { window.__FSL_ACCEPTANCE__.onRestart = '模拟提交重启失败'; });
      await button(page, submit).click();
      const prompt = platform === 'macos' ? '请按 ⌘Q 完全退出后重新打开。' : '请退出应用后重新打开。';
      await page.getByText('未能自动重启，恢复仍在等待。'+prompt,{exact:true}).waitFor();
      await page.evaluate(() => { const f = window.__FSL_ACCEPTANCE__; f.onRestart = ''; f.holdRestart = true; });
      await button(page, submit).click();
      await page.waitForFunction(() => !!window.__FSL_ACCEPTANCE__.finishRestart);
      assert.equal(await button(page,submit).isDisabled(),true);
      await page.evaluate(() => window.__FSL_ACCEPTANCE__.finishRestart());
      await settle(page);
      assert.equal(await page.getByText('备份已恢复',{exact:true}).count(),0);
      assert.equal((await calls(page,restart)).length,2);
      assert.equal((await calls(page,'plugin:process|restart')).length,0);
      return {scheduled:1, implicitRestarts:0, rejected:1, submitted:1, genericRestarts:0};
    }, {prepare:restoreFixture, desktopPlatform:platform, viewport:{width:720,height:560}});
  }

  await run('272-restore-status', async page => {
    await schedule(page, nav);
    await page.evaluate(() => sessionStorage.removeItem('fsl.mock.pendingRestore'));
    await button(page, submit).click();
    await page.getByText('没有等待恢复的备份。',{exact:true}).waitFor();
    for (const [state, expected] of [['unknown','无法确认恢复状态，请先检查备份。'],['failed','恢复未完成，请查看恢复记录。'],['completed','备份已恢复']]) {
      await nav(page,'GitHub 账号与同步');
      await page.evaluate(state => { window.__FSL_ACCEPTANCE__.forcedStatus=state; },state);
      await nav(page,'备份、恢复与导出'); await page.getByText(expected,{exact:true}).waitFor();
      assert.equal(await button(page,submit).count(),0);
    }
    assert.equal((await calls(page,restart)).length,1);
    return {staleReceiptIgnored:true,missing:1,unknown:1,failed:1,verified:1};
  }, {prepare:restoreFixture});

  for (const [id, enabled] of [[273,false],[274,true]]) {
    await run(id+'-resident-timer-'+(enabled?'on':'off'), async page => {
      const count = async () => (await calls(page, 'sync_github_stars')).length;
      const show = yes => page.evaluate(v => window.__FSL_ACCEPTANCE__.show(v),yes);
      const advance = mins => page.evaluate(v => window.__FSL_ACCEPTANCE__.advance(v),mins);
      if (enabled) await page.waitForFunction(() => window.__FSL_ACCEPTANCE__.timerCount()===1 && window.__FSL_ACCEPTANCE__.lastSync);
      await settle(page);
      const start = Number(enabled);
      assert.equal(await count(),start);
      const registrations = await page.evaluate(() => window.__FSL_ACCEPTANCE__.registered);
      await show(false); await advance(29); await settle(page); assert.equal(await count(), start);
      await show(true); await settle(page); assert.equal(await count(), start);
      await show(false); await advance(1); await settle(page); assert.equal(await count(), start*2);
      await show(true); await settle(page);
      assert.equal(await count(), start*2);
      assert.deepEqual(await page.evaluate(() => [window.__FSL_ACCEPTANCE__.timerCount(),window.__FSL_ACCEPTANCE__.registered]), [start, registrations]);
      for (const key of ['solve_rerank_v2','translate_github_recommendation_readme','test_ai_connection']) assert.equal((await calls(page,key)).length,0);
      return {startup:start,natural:start,windowTriggered:0,addedTimers:0,modelRequests:0};
    }, {prepare:timerFixture});
  }
}
