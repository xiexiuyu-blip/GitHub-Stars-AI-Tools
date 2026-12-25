/* COST-02 / B061：点页面控件；IPC 记录写请求，独立计数实际到达替身的付费请求。 */
import assert from 'node:assert/strict';
import { join } from 'node:path';
import { button, configure, copyPack, pendingRead, releaseRead, settle } from './flow-helpers.mjs';

const GET = 'get_ai_spend_snapshot', SET = 'set_ai_on_demand_budget', PAUSE = 'set_all_paid_ai_paused';
const TITLE = '按需 AI 额度（按滚动 24 小时计）';
const INTRO = '「找方案」的 AI 精选、中文阅读翻译和「发现」的中文找工具共用这笔额度。只开启这里，不会启动后台自动整理。用 AI 起草频道条件也会使用这笔额度。';
const IDLE = '暂停后不再发送新的付费 AI 请求。已发出的请求仍可能产生费用，本地查找和已有内容照常可用。';
const BANNER = '已停止发出任何新的付费 AI 请求（包括每天自动整理、整理现有收藏、找方案 AI 精选和连接测试）。已有的中文说明、本地缓存和查找照常可用。';
const NOTE = "默认关闭，先显示本地查找结果。开启后，AI 会按你的需求重新排列候选项目，使用按需额度。发送前会先预留额度，实际用量按回执记录，费用以服务商账单为准。关闭只影响后续查找。";
const PROBE = '测试会向你设置的 AI 服务发送请求，可能产生费用。用量单独计入 24 小时总计。测试通过不会开启额度，暂停全部付费 AI 后无法测试。';
const MAC = '在 Mac 上关闭窗口（⌘W）会退回程序坞，已确认开始的任务会在后台继续。要完全退出应用请按 ⌘Q。';
const SAVED = '已保存按需 AI 额度', CLOSED = '已关闭按需 AI 额度';
const HINT = new Map([
  [0,'关闭按需付费 AI，本地查找和已有缓存照常用'],
  [100000,'每 24 小时 10 万 token'],
  [300000,'每 24 小时 30 万 token'],
  [1000000,'每 24 小时 100 万 token'],
]);
const exact = (p, t) => p.getByText(t, {exact:true});
const visible = (p, t) => exact(p, t).waitFor();
const metric = (p, t) => exact(p, t).locator('..');
const tier = (p, n) => exact(p, HINT.get(n)).locator('xpath=ancestor::button[1]');
const input = p => p.getByLabel('自定义按需额度（token）', {exact:true});
const confirm = p => button(p, '确认开启');
const argsFor = (p, command) => p.evaluate(cmd => window.__FSL_ACCEPTANCE__.calls
  .filter(x => x.command === cmd).map(x => x.args), command);
const state = p => p.evaluate(() => {
  const {spend} = window.__FSL_ACCEPTANCE__;
  return {...spend.snapshot(), reranks:spend.data.sentReranks, probes:spend.data.sentProbes};
});

// 首次文档设置输入；同一隔离 context 内刷新一定读上次保存值，而不是重播 prepareData。
function prepare(_name, opts) {
  const s = window.__FSL_ACCEPTANCE__, key = 'fsl.solve.ai';
  if (!sessionStorage.getItem('fsl.fixture.cost.seeded')) {
    s.spend.seed(opts.seed || {});
    if (opts.pref == null) localStorage.removeItem(key);
    else localStorage.setItem(key, opts.pref);
    sessionStorage.setItem('fsl.fixture.cost.seeded', '1');
  }
  s.initialPreference = localStorage.getItem(key);
  if (opts.prefThrows) {
    const get = Storage.prototype.getItem;
    Storage.prototype.getItem = function(k) {
      if (this === localStorage && k === key) throw new DOMException('夹具：读取偏好失败', 'SecurityError');
      return get.call(this, k);
    };
  }
}
const opts = (seed = {}, extra = {}) => ({prepare, prepareData:{seed, ...extra}});
const grant = {providerConfigured:true, onDemandLimit:50000};
async function unchangedQueues(p) {
  const commands = await p.evaluate(() => window.__FSL_ACCEPTANCE__.calls.map(x => x.command));
  assert.deepEqual(commands.filter(x => /^(?:resume_ai_queue|pause_ai_queue|set_ai_automation|start_full_scan|enqueue.*|generate_ai.*)$/.test(x)), []);
}
async function free(p) {
  const s = await state(p);
  assert.deepEqual([s.reranks, s.probes], [0, 0], '不能把本地查找或设置跳转计成模型请求');
  assert.deepEqual(await argsFor(p, SET), []);
  assert.deepEqual(await argsFor(p, PAUSE), []);
  await unchangedQueues(p);
}
async function reopen(p) {
  await p.reload();
  await p.getByRole('heading', {name:/验收数据/}).waitFor();
}
function amount(text) {
  const m = /^(\d+(?:\.\d+)?)(万|千)?$/.exec(text.replace(/[,，\s]/gu, ''));
  assert.ok(m, '无法识别 token 数：' + text);
  return Number(m[1]) * ({'万':10000, '千':1000}[m[2]] || 1);
}
async function confirmation(p, n) {
  const re = /^按需额度为每 24 小时 (.+?) token，其中「找方案」AI 精选最多可用 (.+?) token。发送前会先预留，剩余额度不足就不发送。只开启这里不会启动后台自动整理。具体费用以服务商账单为准。$/u;
  const node = p.getByText(re);
  await node.waitFor();
  const m = re.exec((await node.innerText()).trim());
  assert.ok(m);
  assert.deepEqual([amount(m[1]), amount(m[2])], [n, Math.min(300000, Math.floor(n / 2))]);
  await confirm(p).waitFor();
  await button(p, '取消').waitFor();
}
const readable = n => n >= 10000 && n%10000===0 ? n/10000+' 万' : n.toLocaleString('en-US');
async function summary(p, paid, background, budget) {
  const area = p.getByRole('group',{name:'付费 AI 授权状态',exact:true});
  for (const text of [paid==='未暂停'?'总开关：未暂停':'付费 AI：'+paid, '后台自动整理：'+background, '按需额度：'+budget]) {
    await area.getByText(text,{exact:true}).waitFor();
  }
}
async function checkAmount(p, n) {
  await p.waitForFunction(n => window.__FSL_ACCEPTANCE__.spend.snapshot().onDemandLimit === n, n);
  const card = metric(p, '按需额度（24 小时）');
  if (!n) return card.getByText('未开启', {exact:true}).waitFor();
  await card.getByText('还剩 ' + readable(n) + ' token', {exact:true}).waitFor();
}
async function custom(p) {
  if (!await input(p).isVisible()) await button(p, '自定义按需额度').click();
  await input(p).waitFor();
  return input(p);
}
async function actionable(p, target) {
  await target.scrollIntoViewIfNeeded();
  await target.click({trial:true});
  const rect = await target.evaluate(el => {
    const r = el.getBoundingClientRect();
    return {left:r.left, right:r.right, width:innerWidth, top:r.top, bottom:r.bottom, height:innerHeight,
      clipped:el.scrollWidth > el.clientWidth + 1};
  });
  assert.ok(rect.left >= -1 && rect.right <= rect.width+1 && rect.top >= -1 &&
    rect.bottom <= rect.height+1 && !rect.clipped, JSON.stringify(rect));
}

export async function runSpendChecks({run, nav, find, copyButton, output}) {
  const shot = (p, name) => p.screenshot({path:join(output, name + '.png')});
  const settings = async (p, tab = '额度与自动整理') => {
    await nav(p, '打开设置');
    await nav(p, tab);
    if (tab === '额度与自动整理') await visible(p, TITLE);
  };
  await run('244-spend-first-use-off', async p => {
    assert.equal(await p.evaluate(() => window.__FSL_ACCEPTANCE__.initialPreference), null);
    await find(p);
    await button(p, 'AI 精选：关').waitFor();
    assert.equal(await p.locator('#solve-ai-cost').innerText(), NOTE);
    assert.ok((await copyPack(p, copyButton)).includes('fixture/cover'));
    await shot(p, '244-solve-default-off');
    assert.deepEqual(await argsFor(p, 'solve_rerank_v2'), []);
    await free(p);
  }, opts(grant));

  for (const [id, seed, msg, link, dest] of [
    [245,{providerConfigured:true, backgroundLimit:200000},'按需 AI 额度未开启，本次按本地排序','去开启按需额度',TITLE],
    [246,{pauseAllPaidAi:true},'已暂停全部付费 AI，本次按本地排序','去设置查看',BANNER],
    [247,{onDemandLimit:50000},'还未配置 AI 服务，本次按本地排序','去设置 AI',PROBE],
  ]) {
    await run(id + '-spend-local-and-settings', async p => {
      await find(p);
      await button(p, 'AI 精选：关').click();
      await button(p, 'AI 精选：开').waitFor();
      await visible(p, msg);
      // 开关打开后再点一次「找」；本地交接单仍能实际使用。
      await button(p, '找').click();
      await visible(p, msg);
      assert.ok((await copyPack(p, copyButton)).includes('fixture/cover'));
      await button(p, link).scrollIntoViewIfNeeded();
      await shot(p, id + '-solve-no-grant');
      await button(p, link).click();
      await visible(p, dest);
      await free(p);
      if (id === 246) {
        await button(p,'恢复付费 AI 权限').click();
        await summary(p,'未暂停','未开启','未开启');
        assert.equal(await button(p,'暂停').count(),0);
        assert.deepEqual(await argsFor(p,PAUSE),[{paused:false}]);
        const s = await state(p);
        assert.deepEqual([s.onDemandLimit,s.backgroundLimit,s.reranks,s.probes],[0,0,0,0]);
        await unchangedQueues(p);
      }
    }, opts(seed));
  }

  for (const [id, pref, on, throws] of [
    [248,'1',true,false], [249,'0',false,false], [250,'true',true,false],
    [251,'false',false,false], [252,'损坏',false,false], [253,'true',false,true],
  ]) {
    await run(id + '-spend-solve-preference', async p => {
      for (let visit=0; visit<2; visit++) {
        if (visit) await reopen(p);
        await nav(p, '找方案');
        await button(p, on ? 'AI 精选：开' : 'AI 精选：关').waitFor();
        if (!throws && pref !== '损坏') {
          assert.equal(await p.evaluate(() => localStorage.getItem('fsl.solve.ai')), String(on));
        }
        await p.getByRole('textbox', {name:'你想解决什么'}).fill('制作封面');
        await button(p, '找').click();
        await p.waitForFunction(() => window.__FSL_ACCEPTANCE__.calls.some(x => x.command === 'build_reference_pack_v2'));
        await free(p);
      }
    }, opts({providerConfigured:true, backgroundLimit:200000}, {pref, prefThrows:throws}));
  }

  await run('254-spend-initial-and-cancel', async p => {
    await settings(p);
    await visible(p, INTRO); await visible(p, IDLE);
    await visible(p, '只关闭后台自动整理。「整理现有收藏」和上方的「按需 AI 额度」按各自设置运行');
    for (const [n, label] of [[0,'关闭'],[100000,'轻量'],[300000,'常用'],[1000000,'充裕']]) {
      assert.ok((await tier(p,n).innerText()).includes(label));
    }
    await summary(p,'未暂停','未开启','未开启');
    await checkAmount(p, 0);
    await visible(p,'预留是发出请求前暂时占用的额度。');
    assert.equal(await button(p,'去设置 AI').count(),1);
    await shot(p, '254-spend-initial');
    await tier(p,100000).press('Enter'); await confirmation(p,100000);
    assert.equal(await confirm(p).evaluate(el => document.activeElement === el),true);
    assert.equal((await state(p)).onDemandLimit,0);
    assert.deepEqual(await argsFor(p,SET),[]);
    await shot(p,'254-spend-confirm');
    await button(p,'取消').press('Enter');
    await confirm(p).waitFor({state:'hidden'});
    await settle(p);
    assert.equal(await tier(p,100000).evaluate(el => document.activeElement === el),true);
    await tier(p,300000).press('Enter'); await confirmation(p,300000);
    await confirm(p).press('Escape'); await confirm(p).waitFor({state:'hidden'});
    await settle(p);
    assert.equal(await tier(p,300000).evaluate(el => document.activeElement === el),true);
    await checkAmount(p,0); await free(p);
  }, opts());

  await run('255-spend-presets-and-reopen', async p => {
    await settings(p);
    const expected = [];
    for (const n of [100000,300000,1000000,0]) {
      await tier(p,n).click();
      if (n) {
        await confirmation(p,n);
        assert.deepEqual(await argsFor(p,SET),expected);
        await confirm(p).click();
      } else await confirm(p).waitFor({state:'hidden'});
      await visible(p,n ? SAVED : CLOSED); await checkAmount(p,n);
      expected.push({tokens:n});
      assert.deepEqual(await argsFor(p,SET),expected);
      assert.equal((await state(p)).backgroundLimit,100000);
      assert.equal((await state(p)).paused,true);
      await summary(p,'已允许','已暂停',n ? `${readable(n)} token` : '未开启');
      await unchangedQueues(p);
      if (n === 300000) await shot(p,'255-spend-independent-budgets');
    }
    await reopen(p); await settings(p); await checkAmount(p,0);
    await free(p);
  }, opts({backgroundLimit:100000,paused:true}));

  await run('256-spend-invalid-custom-no-write', async p => {
    await settings(p);
    const field = await custom(p);
    for (const [raw, message] of [
      ['', '请先填写按需额度'], ['-1','按需额度不能小于 0'], ['4000.5','按需额度要填整数'],
      ...['1','3999','4000','19999'].map(raw => [raw, '按需额度最低为 2 万 token，填 0 可关闭。']),
      ['2000001','按需额度最高为 200 万 token'],
    ]) {
      await field.fill(raw); await field.press('Tab');
      if (await button(p,'保存').isEnabled()) await button(p,'保存').click();
      await visible(p,message);
      assert.equal(await confirm(p).isVisible(),false);
      assert.deepEqual(await argsFor(p,SET),[]);
      assert.equal((await state(p)).onDemandLimit,0);
    }
  },opts());

  await run('257-spend-custom-boundaries', async p => {
    await find(p);
    await visible(p,'原按需额度需要重新确认，本次按本地排序');
    assert.deepEqual(await argsFor(p,'solve_rerank_v2'),[]);
    await button(p,'去设置查看').click();
    await summary(p,'已允许','未开启','状态待确认');
    await visible(p,'旧按需额度为 19,999 token，低于 2 万 token。请重新选择并确认，或选「关闭」。确认前不会发送按需请求。');
    const old = await state(p);
    assert.deepEqual([old.onDemandLimit,old.onDemandRemaining,old.rerankRemaining,old.reranks,old.probes],[19999,0,0,0,0]);
    assert.deepEqual(await argsFor(p,SET),[]);
    for (const n of [20000,20001,2000000,0]) {
      await (await custom(p)).fill(String(n));
      await button(p,'保存').click();
      if (n) { await confirmation(p,n); await confirm(p).click(); }
      await visible(p,n ? SAVED : CLOSED); await checkAmount(p,n);
    }
    const writes = await argsFor(p,SET);
    assert.deepEqual(writes,[{tokens:20000},{tokens:20001},{tokens:2000000},{tokens:0}]);
    await unchangedQueues(p);
    return {oldLimit:old.onDemandLimit,oldRemaining:old.onDemandRemaining,writes,reranks:(await state(p)).reranks};
  },opts({providerConfigured:true,onDemandLimit:19999},{pref:'true'}));

  await run('258-spend-failed-save-retry-once', async p => {
    await settings(p); await tier(p,100000).click(); await confirmation(p,100000);
    await configure(p,{delayFailure:SET, failureMessage:'夹具保存失败'});
    await confirm(p).click(); await pendingRead(p);
    // 再做一次真实激活；在保存中控件可以禁用或隐藏，但绝不能重复写。
    if (await confirm(p).isVisible() && await confirm(p).isEnabled()) await confirm(p).click();
    else await p.keyboard.press('Enter');
    await settle(p);
    assert.deepEqual(await argsFor(p,SET),[{tokens:100000}]);
    assert.equal((await state(p)).onDemandLimit,0);
    assert.equal(await exact(p,SAVED).isVisible(),false);
    await releaseRead(p);
    await p.getByRole('alert').filter({hasText:'夹具保存失败'}).waitFor();
    assert.equal((await state(p)).onDemandLimit,0);
    assert.equal(await exact(p,SAVED).isVisible(),false);
    await summary(p,'状态待确认','状态待确认','状态待确认');
    await shot(p,'258-unconfirmed-after-write-failure');
    await metric(p,'按需额度（24 小时）').getByText('状态待确认',{exact:true}).waitFor();
    assert.equal(await button(p,'暂停全部付费 AI').isVisible(),false);
    await button(p,'重新读取费用设置').click();
    await confirmation(p,100000);
    await confirm(p).click();
    await visible(p,SAVED); await checkAmount(p,100000);
    assert.deepEqual(await argsFor(p,SET),[{tokens:100000},{tokens:100000}]);
    await reopen(p); await settings(p); await checkAmount(p,100000);
    await free(p);
  },opts());

  await run('259-spend-stop-and-restore', async p => {
    await settings(p);
    const before = await state(p);
    await summary(p,'已允许','已暂停','未开启');
    await button(p,'暂停全部付费 AI').click();
    await p.locator('strong').filter({hasText:/^已暂停全部付费 AI$/}).waitFor(); await visible(p,BANNER);
    await metric(p,'按需额度（24 小时）').getByText('已全局暂停',{exact:true}).waitFor();
    assert.deepEqual(await argsFor(p,PAUSE),[{paused:true}]);
    assert.deepEqual(await state(p),{...before,pauseAllPaidAi:true});
    await summary(p,'已暂停','已暂停','未开启');
    await shot(p,'259-global-stop');
    await configure(p,{failNext:PAUSE});
    await button(p,'恢复付费 AI 权限').click();
    await summary(p,'状态待确认','状态待确认','状态待确认');
    assert.equal(await exact(p,'已恢复付费 AI 权限，各功能按下方已设额度运行').isVisible(),false);
    assert.deepEqual(await state(p),{...before,pauseAllPaidAi:true});
    await button(p,'重新读取费用设置').click();
    await summary(p,'已暂停','已暂停','未开启');
    await button(p,'恢复付费 AI 权限').click();
    await visible(p,'已恢复付费 AI 权限，各功能按下方已设额度运行');
    await visible(p,IDLE);
    assert.deepEqual(await argsFor(p,PAUSE),[{paused:true},{paused:false},{paused:false}]);
    assert.deepEqual(await state(p),before);
    await summary(p,'已允许','已暂停','未开启');
    await button(p,'继续整理').waitFor();
    assert.equal(await button(p,'暂停').isVisible(),false);
    assert.deepEqual(await argsFor(p,SET),[]);
    await unchangedQueues(p);
  },opts({providerConfigured:true,paused:true,backgroundLimit:200000}));

  await run('260-spend-real-breakdown', async p => {
    await settings(p);
    const a = metric(p,'按需额度（24 小时）');
    await a.getByText('还剩 16,122 token',{exact:true}).waitFor();
    await a.getByText('已用 613 token · 预留 2,876 token · 上限 2 万 token · 待核对 389 token',{exact:true}).waitFor();
    for (const expected of [
      '其中 AI 精选（已计入按需）：已用 307 token · 预留 11 token · 待核对 17 token · 上限 1 万 token · 还剩 9,665 token',
      '整理现有收藏：预留 17 token · 待核对 19 token', '单项重做：预留 23 token · 待核对 29 token',
      '连接测试：预留 37 token · 待核对 41 token', '旧版记录：预留 43 token · 待核对 47 token',
    ]) await visible(p,expected);
    const bg = metric(p,'每天自动整理额度');
    await bg.getByText('已用 197 token · 预留 31 token · 上限 10 万 token · 待核对 53 token',{exact:true}).waitFor();
    const total = metric(p,'后台队列与 24 小时总计');
    await total.getByText('排队 2 个',{exact:true}).waitFor();
    await visible(p,'进行中 1 · 失败 3 · 24 小时全部 AI 已用约 880 token');
    await visible(p,'含整理现有收藏 41 token · 单项重做 7 token · 连接测试 3 token · 旧版记录 19 token');
    assert.ok((await argsFor(p,GET)).length > 0);
    assert.equal((await state(p)).total24h,613+197+41+7+3+19);
    await visible(p,'预留是发出请求前暂时占用的额度。还没收到实际用量的请求会继续占用额度，不会重复计入已用。暂时不能清空资料库，可以先备份。');
    await total.scrollIntoViewIfNeeded(); await shot(p,'260-spend-ledger');
    await free(p);
    await tier(p,0).click(); await visible(p,CLOSED);
    await a.getByText('未开启',{exact:true}).waitFor();
    await a.getByText('已用 613 token · 预留 2,876 token · 上限 0 token · 待核对 389 token',{exact:true}).waitFor();
    assert.deepEqual(await argsFor(p,SET),[{tokens:0}]);
    await reopen(p); await settings(p);
    await a.getByText('已用 613 token · 预留 2,876 token · 上限 0 token · 待核对 389 token',{exact:true}).waitFor();
    await a.scrollIntoViewIfNeeded(); await shot(p,'260-disabled-with-unsettled');
    const s = await state(p);
    assert.deepEqual([s.total24h,s.reranks,s.probes],[880,0,0]);
    return {settled:s.total24h,onDemandReserved:s.onDemandReserved,onDemandPending:s.onDemandPending,probeReserved:s.probeReserved,reranks:s.reranks,probes:s.probes};
  },opts({...grant,onDemandLimit:20000,onDemandUsed:613,onDemandReserved:2876,onDemandPending:389,rerankUsed:307,rerankReserved:11,rerankPending:17,
    backgroundLimit:100000,backgroundUsed:197,backgroundReserved:31,backgroundPending:53,
    fullScan24h:41,fullScanReserved:17,fullScanPending:19,singleRedo24h:7,singleRedoReserved:23,singleRedoPending:29,
    probe24h:3,probeReserved:37,probePending:41,legacy24h:19,legacyReserved:43,legacyPending:47,queued:2,running:1,failed:3}));

  await run('261-spend-stop-blocks-probe', async p => {
    await settings(p,'AI 接口与模型'); await visible(p,PROBE);
    const test = button(p,'测试连接');
    await test.waitFor();
    if (await test.isEnabled()) {
      await test.click();
      await p.getByRole('dialog',{name:'AI 连接测试',exact:true}).getByText('AI 额度：已开启「暂停全部付费 AI」，连接测试也已暂停。请先到「设置 → 额度与自动整理」恢复付费 AI 权限后再测试。',{exact:true}).waitFor();
    }
    const s = await state(p);
    assert.deepEqual([s.probes,s.probe24h,s.total24h,s.onDemandLimit,s.backgroundLimit],[0,0,0,0,0]);
    await free(p);
  },opts({pauseAllPaidAi:true,providerConfigured:true}));

  await run('262-spend-old-snapshot-after-save', async p => {
    await nav(p,'打开设置');
    await nav(p,'AI 接口与模型');
    await configure(p,{delayNext:GET}); await nav(p,'额度与自动整理');
    await pendingRead(p);
    await nav(p,'AI 接口与模型'); await nav(p,'额度与自动整理');
    await visible(p,TITLE); await tier(p,100000).click(); await confirmation(p,100000);
    await confirm(p).click(); await visible(p,SAVED); await checkAmount(p,100000);
    await releaseRead(p); await checkAmount(p,100000);
    assert.deepEqual(await argsFor(p,SET),[{tokens:100000}]);
    // 重开设置时全局已停、普通暂停未开。旧实现恢复后必须离开再回来才出现「暂停」。
    await button(p,'暂停全部付费 AI').click(); await visible(p,BANNER);
    await reopen(p); await nav(p,'打开设置'); await nav(p,'AI 接口与模型');
    await configure(p,{delayNext:'get_ai_automation'}); await nav(p,'额度与自动整理'); await pendingRead(p);
    await summary(p,'已暂停','已开启','10 万 token');
    assert.equal(await button(p,'暂停').isVisible(),false);
    await button(p,'恢复付费 AI 权限').click();
    await summary(p,'已允许','已开启','10 万 token');
    await releaseRead(p);
    await button(p,'暂停').waitFor();
    assert.equal(await p.getByText(/^后台自动整理已关闭。/).isVisible(),false);
    await shot(p,'262-restored-without-reentry');
    assert.deepEqual(await argsFor(p,PAUSE),[{paused:false}]);
    const restored = await state(p);
    assert.deepEqual([restored.reranks,restored.probes],[0,0]);
    await unchangedQueues(p);
    return {daily:restored.backgroundLimit,ordinaryPaused:restored.paused,pauseButton:await button(p,'暂停').isVisible(),reranks:restored.reranks,probes:restored.probes};
  },opts({providerConfigured:true,backgroundLimit:100000}));

  await run('263-spend-mac-residency-copy', async p => {
    await settings(p); await visible(p,MAC);
    await nav(p,'外观与关于'); await visible(p,MAC); await free(p);
  },opts());

  // 与相邻 Windows 旅程相同的浏览器尺寸与 DPR；这些截图不代替系统缩放或原生操作。
  let id = 264;
  for (const [width,height] of [[1280,820],[720,560]]) for (const scale of [1,1.25,1.5]) {
    const name = id++ + '-spend-windows-' + width + 'x' + height + '-' + scale;
    await run(name, async p => {
      await settings(p);
      assert.equal(await exact(p,MAC).count(),0);
      const preset = tier(p,100000);
      await actionable(p,preset); await preset.click(); await confirmation(p,100000);
      await actionable(p,confirm(p));
      const readable=await p.locator('#on-demand-confirmation').evaluate(el=>{
        const range=document.createRange();
        range.selectNodeContents(el);
        const rects=Array.from(range.getClientRects());
        return rects.length>0 && rects.every(r=>[r.left+1,(r.left+r.right)/2,r.right-1].every(x=>{
          const hit=document.elementFromPoint(x,(r.top+r.bottom)/2);
          return hit===el || (hit!==null && el.contains(hit));
        }));
      });
      assert.ok(readable,'费用确认说明的每一行都应可见，不应被浮层挡住');
      await shot(p,name);
      await button(p,'取消').press('Enter');
      await confirm(p).waitFor({state:'hidden'});
      await nav(p,'外观与关于'); await p.getByLabel('复制给 AI 的介绍').waitFor();
      assert.equal(await exact(p,MAC).count(),0); await free(p);
    },{...opts(),desktopPlatform:'windows',viewport:{width,height},deviceScaleFactor:scale});
  }
}
