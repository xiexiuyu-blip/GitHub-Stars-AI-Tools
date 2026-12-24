/* COST-02 / B061：点页面控件；IPC 记录写请求，独立计数实际到达替身的付费请求。 */
import assert from 'node:assert/strict';
import { join } from 'node:path';
import { button, configure, copyPack, pendingRead, releaseRead, settle } from './flow-helpers.mjs';

const GET = 'get_ai_spend_snapshot', SET = 'set_ai_on_demand_budget', PAUSE = 'set_all_paid_ai_paused';
const TITLE = '按需 AI 额度（按滚动 24 小时计）';
const INTRO = '用于你主动触发的 AI 功能（目前含「找方案」AI 精选，后续中文阅读和搜项目也共用这笔额度）。与下方的后台自动整理互不影响；只开启这里不会启动后台自动整理。';
const IDLE = '需要时可一键停掉所有会产生费用的 AI 请求；已有的中文说明、缓存和本地查找照常可用。';
const BANNER = '已停止发出任何新的付费 AI 请求（包括每天自动整理、整理现有收藏、找方案 AI 精选和连接测试）。已有的中文说明、本地缓存和查找照常可用。';
const NOTE = "默认关闭，先直接给本地免费查找结果。开启后会请 AI 从候选里重排挑出最对口的（每次约 4000 token，计入「按需 AI 额度」，不受后台自动整理开关影响；具体费用以服务商账单为准）。关闭只影响后续查找，已发出的请求仍按实记账。";
const PROBE = '会真实调用一次 AI，产生很少的费用并记入 24 小时总用量（测试通过不会自动开启任何额度；开启「暂停全部付费 AI」时无法测试）。';
const MAC = '在 Mac 上关闭窗口（⌘W）会退回程序坞，已确认开始的任务会在后台继续；要完全退出应用请按 ⌘Q。';
const SAVED = '已保存按需 AI 额度', CLOSED = '已关闭按需 AI 额度';
const HINT = new Map([
  [0,'不调用按需付费 AI；本地查找与已有缓存照常用'],
  [50000,'每 24 小时最多 5 万 token，适合偶尔用几次 AI 精选'],
  [200000,'每 24 小时最多 20 万 token，日常主动查找够用'],
  [600000,'每 24 小时最多 60 万 token，高频主动使用时选'],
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
  const re = /^每 24 小时按需最多使用约 (.+?) token（其中「找方案」AI 精选最多可用 (.+?) token；具体费用以服务商账单为准）。不会启动后台自动整理，用到上限即停，随时可以关闭。$/u;
  const node = p.getByText(re);
  await node.waitFor();
  const m = re.exec((await node.innerText()).trim());
  assert.ok(m);
  assert.deepEqual([amount(m[1]), amount(m[2])], [n, Math.min(300000, Math.floor(n / 2))]);
  await confirm(p).waitFor();
  await button(p, '取消').waitFor();
}
async function checkAmount(p, n) {
  await p.waitForFunction(n => window.__FSL_ACCEPTANCE__.spend.snapshot().onDemandLimit === n, n);
  const card = metric(p, '按需额度（24 小时）');
  if (!n) return card.getByText('未开启', {exact:true}).waitFor();
  const value = card.getByText(/^还剩 .+ token$/);
  // 等待 UI 提交该次快照；不能拿到上个档位仍显示的值便立刻作断言。
  await p.waitForFunction(({label, n}) => {
    const title = [...document.querySelectorAll('*')].find(el => el.childElementCount === 0 && el.textContent.trim() === label);
    const m = /还剩\s*([\d.,，\s]+)(万|千)?\s*token/.exec(title?.parentElement?.textContent || '');
    return !!m && Number(m[1].replace(/[,\s，]/g,'')) * (m[2] === '万' ? 10000 : m[2] === '千' ? 1000 : 1) === n;
  }, {label:'按需额度（24 小时）', n});
  assert.equal(amount((await value.innerText()).replace(/^还剩 | token$/g, '')), n);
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
  const settings = async (p, tab = '自动整理') => {
    await nav(p, '打开设置');
    await nav(p, tab);
    if (tab === '自动整理') await visible(p, TITLE);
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
    await visible(p, '只关闭后台自动整理；「整理现有收藏」和上方的「按需 AI 额度」按各自设置运行');
    for (const [n, label] of [[0,'关闭'],[50000,'轻量'],[200000,'常用'],[600000,'充裕']]) {
      assert.ok((await tier(p,n).innerText()).includes(label));
    }
    await checkAmount(p, 0);
    await shot(p, '254-spend-initial');
    await tier(p,50000).press('Enter'); await confirmation(p,50000);
    assert.equal((await state(p)).onDemandLimit,0);
    assert.deepEqual(await argsFor(p,SET),[]);
    await shot(p,'254-spend-confirm');
    await button(p,'取消').press('Enter');
    await confirm(p).waitFor({state:'hidden'});
    await checkAmount(p,0); await free(p);
  }, opts());

  await run('255-spend-presets-and-reopen', async p => {
    await settings(p);
    const expected = [];
    for (const n of [50000,200000,600000,0]) {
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
      await unchangedQueues(p);
      if (n === 200000) await shot(p,'255-spend-independent-budgets');
    }
    await reopen(p); await settings(p); await checkAmount(p,0);
    await free(p);
  }, opts({backgroundLimit:100000,paused:true}));

  await run('256-spend-invalid-custom-no-write', async p => {
    await settings(p);
    const field = await custom(p);
    for (const [raw, message] of [
      ['', '请先填写按需额度'], ['-1','按需额度不能小于 0'], ['4000.5','按需额度要填整数'],
      ['3999','按需额度至少要 4000 token，再少连一次 AI 精选都不够用（要关闭就填 0）'],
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
    await settings(p);
    for (const n of [4000,2000000,0]) {
      await (await custom(p)).fill(String(n));
      await button(p,'保存').click();
      if (n) { await confirmation(p,n); await confirm(p).click(); }
      await visible(p,n ? SAVED : CLOSED); await checkAmount(p,n);
    }
    assert.deepEqual(await argsFor(p,SET),[{tokens:4000},{tokens:2000000},{tokens:0}]);
    await unchangedQueues(p);
  },opts());

  await run('258-spend-failed-save-retry-once', async p => {
    await settings(p); await tier(p,50000).click(); await confirmation(p,50000);
    await configure(p,{delayFailure:SET, failureMessage:'夹具保存失败'});
    await confirm(p).click(); await pendingRead(p);
    // 再做一次真实激活；在保存中控件可以禁用或隐藏，但绝不能重复写。
    if (await confirm(p).isVisible() && await confirm(p).isEnabled()) await confirm(p).click();
    else await p.keyboard.press('Enter');
    await settle(p);
    assert.deepEqual(await argsFor(p,SET),[{tokens:50000}]);
    assert.equal((await state(p)).onDemandLimit,0);
    assert.equal(await exact(p,SAVED).isVisible(),false);
    await releaseRead(p);
    await p.getByRole('alert').filter({hasText:'夹具保存失败'}).waitFor();
    assert.equal((await state(p)).onDemandLimit,0);
    assert.equal(await exact(p,SAVED).isVisible(),false);
    if (!await confirm(p).isVisible()) await tier(p,50000).click();
    await confirm(p).click();
    await visible(p,SAVED); await checkAmount(p,50000);
    assert.deepEqual(await argsFor(p,SET),[{tokens:50000},{tokens:50000}]);
    await reopen(p); await settings(p); await checkAmount(p,50000);
    await free(p);
  },opts());

  await run('259-spend-stop-and-restore', async p => {
    await settings(p);
    const before = await state(p);
    await button(p,'暂停全部付费 AI').click();
    await p.locator('strong').filter({hasText:/^已暂停全部付费 AI$/}).waitFor(); await visible(p,BANNER);
    await metric(p,'按需额度（24 小时）').getByText('已全局暂停',{exact:true}).waitFor();
    assert.deepEqual(await argsFor(p,PAUSE),[{paused:true}]);
    assert.deepEqual(await state(p),{...before,pauseAllPaidAi:true});
    await shot(p,'259-global-stop');
    await button(p,'恢复付费 AI 权限').click();
    await visible(p,'已恢复付费 AI 权限，各功能按下方已设额度运行');
    await visible(p,IDLE);
    assert.deepEqual(await argsFor(p,PAUSE),[{paused:true},{paused:false}]);
    assert.deepEqual(await state(p),before);
    assert.deepEqual(await argsFor(p,SET),[]);
    await unchangedQueues(p);
  },opts({providerConfigured:true,paused:true,backgroundLimit:200000}));

  await run('260-spend-real-breakdown', async p => {
    await settings(p);
    const a = metric(p,'按需额度（24 小时）');
    await a.getByText('还剩 511 token',{exact:true}).waitFor();
    const parts = await a.getByText(/^已用 .+（另有处理中预留 .+） \/ 上限 .+$/).innerText();
    const m = /^已用 (.+)（另有处理中预留 (.+)） \/ 上限 (.+)$/.exec(parts);
    assert.deepEqual(m.slice(1).map(amount),[613,2876,4000]);
    const bg = metric(p,'每天自动整理额度');
    assert.match(await bg.innerText(),/(^|\D)197(\D|$)/);
    const total = metric(p,'后台队列与 24 小时总计');
    await total.getByText('排队 2 个',{exact:true}).waitFor();
    await visible(p,'进行中 1 · 失败 3 · 24 小时全部 AI 共用约 880 token');
    await visible(p,'含整理现有收藏 41 · 单项重做 7 · 连接测试 3 · 旧版记录 19');
    assert.ok((await argsFor(p,GET)).length > 0);
    assert.equal((await state(p)).total24h,613+197+41+7+3+19);
    await total.scrollIntoViewIfNeeded(); await shot(p,'260-spend-ledger');
    await free(p);
  },opts({...grant,onDemandLimit:4000,onDemandUsed:613,onDemandReserved:2876,rerankUsed:307,rerankReserved:11,
    backgroundLimit:100000,backgroundUsed:197,backgroundReserved:31,fullScan24h:41,singleRedo24h:7,
    probe24h:3,legacy24h:19,queued:2,running:1,failed:3}));

  await run('261-spend-stop-blocks-probe', async p => {
    await settings(p,'AI 设置'); await visible(p,PROBE);
    const test = button(p,'测试连接');
    await test.waitFor();
    if (await test.isEnabled()) {
      await test.click();
      await p.getByRole('dialog',{name:'AI 连接测试',exact:true}).getByText('AI 额度：已开启「暂停全部付费 AI」，连接测试也已暂停。请先到「设置 → 自动整理」恢复付费 AI 权限后再测试。',{exact:true}).waitFor();
    }
    const s = await state(p);
    assert.deepEqual([s.probes,s.probe24h,s.total24h,s.onDemandLimit,s.backgroundLimit],[0,0,0,0,0]);
    await free(p);
  },opts({pauseAllPaidAi:true,providerConfigured:true}));

  await run('262-spend-old-snapshot-after-save', async p => {
    await nav(p,'打开设置');
    await nav(p,'AI 设置');
    await configure(p,{delayNext:GET}); await nav(p,'自动整理');
    await pendingRead(p);
    await nav(p,'AI 设置'); await nav(p,'自动整理');
    await visible(p,TITLE); await tier(p,50000).click(); await confirmation(p,50000);
    await confirm(p).click(); await visible(p,SAVED); await checkAmount(p,50000);
    await releaseRead(p); await checkAmount(p,50000);
    assert.deepEqual(await argsFor(p,SET),[{tokens:50000}]);
    await unchangedQueues(p);
  },opts());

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
      const preset = tier(p,50000);
      await actionable(p,preset); await preset.click(); await confirmation(p,50000);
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
