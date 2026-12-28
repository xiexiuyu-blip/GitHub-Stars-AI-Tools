// 通过真实费用设置页预览和确认。只替换隔离页面里的用量查询与核对命令。
import assert from 'node:assert/strict';
import { join } from 'node:path';
import { button, settle } from './flow-helpers.mjs';

function prepare() {
  const api = window.__TAURI_INTERNALS__, invoke = api.invoke;
  const host = window.__FSL_ACCEPTANCE__;
  host.spend.seed({
    onDemandLimit: 20_000, onDemandUsed: 3, onDemandPending: 1_497,
    backgroundLimit: 100_000, backgroundUsed: 7, backgroundPending: 13,
    queued: 0, running: 0,
  });
  const state = window.review = { calls: [], previewCount: 0, writes: 0, current: null, next: null };
  const now = Math.floor(Date.now() / 1000);
  const entries = {
    onDemand: [
      { scope: 'read', requestedAt: now - 60, known: 3, reserved: 997, withinWindow: true },
      { scope: 'search', requestedAt: now - 26 * 3600, known: 0, reserved: 500, withinWindow: false },
    ],
    background: [
      { scope: 'background', requestedAt: now - 30, known: 7, reserved: 13, withinWindow: true },
    ],
  };
  api.invoke = async (cmd, args) => {
    if (cmd !== 'review_ai_estimates') {
      const result = await invoke(cmd, args);
      if (cmd === 'get_ai_spend_snapshot' && state.writes) {
        return { ...result, onDemandCarried: 997, backgroundCarried: 13, onDemandRemaining: 19000, backgroundRemaining: 99980 };
      }
      return result;
    }
    state.calls.push(structuredClone(args));
    if (!args.confirmed && args.previewId === null) {
      if (state.next === 'busy') throw '还有请求正在处理或等待落账，请稍后再核对。';
      if (state.next === 'invalid') return { previewId: 'bad', onDemand: entries.background, background: [] };
      if (state.next === 'empty') return { previewId: null, onDemand: [], background: [] };
      if (state.next === 'probes') {
        entries.onDemand.push(
          { scope: 'probe', requestedAt: now - 1, known: 4, reserved: 17, withinWindow: true },
          { scope: 'probe', requestedAt: now - 90_000, known: 0, reserved: 9, withinWindow: false },
        );
      }
      state.current = 'batch-' + ++state.previewCount;
      return { previewId: state.current, ...entries };
    }
    const active = state.current;
    state.current = null;
    if (!args.confirmed || !active || active !== args.previewId) throw '用量预览已失效，请重新查看后再确认。';
    host.spend.seed({ onDemandPending: 0, backgroundPending: 0 });
    state.writes++;
    return { previewId: null, ...entries };
  };
}

const preview = { previewId: null, confirmed: false };
const confirm = previewId => ({ previewId, confirmed: true });
async function verify(p, calls, writes) {
  const evidence = await p.evaluate(() => {
    const { spend, calls } = window.__FSL_ACCEPTANCE__;
    return {
      calls: window.review.calls, writes: window.review.writes, paid: spend.data.sentReranks + spend.data.sentProbes,
      budgetChanges: calls.filter(c => /^(set_ai_|set_all_paid_ai_|resume_ai_queue|start_full_scan|enqueue|solve_rerank_v2|test_ai_)/.test(c.command)).length,
    };
  });
  assert.deepEqual(evidence, { calls, writes, paid: 0, budgetChanges: 0 });
  return evidence;
}

export async function runSpendReview({ run, nav, output }) {
  const open = async p => { await nav(p, '打开设置'); await nav(p, '额度与自动整理'); };
  const start = p => button(p, '按预留量结转');
  const panel = p => p.getByRole('group', {name: '预览结转记录'});
  const submit = p => button(panel(p), '确认结转');
  const success = async p => {
    await p.locator('[data-tone="success"]').filter({ hasText: '已按预留量结转' }).waitFor();
    await p.getByText(/已结转 997 token/).waitFor();
    await p.getByText(/后台共结转 13 token/).waitFor();
    await p.getByText(/全部 AI 已用约 10 token/).waitFor();
    for (const amount of ['还剩 19,000 token', '还剩 99,980 token']) await p.getByText(amount, {exact:true}).waitFor();
    assert.equal(await panel(p).count(), 0);
    assert.equal(await start(p).count(), 0);
  };

  await run('468-spend-review-preview-cancel-confirm', async p => {
    await open(p);
    await verify(p, [], 0);
    await start(p).click();
    for (const text of ['按需 AI · 2 条', '后台整理 · 1 条', '阅读翻译', '中文找工具', '每天自动整理',
      '已知 3 token · 预留 997 token', '已知 0 token · 预留 500 token', '已知 7 token · 预留 13 token',
      '已满 24 小时，确认后不再占额', '从原请求起占额 24 小时，不算实付', '结转不会重发请求或开启额度']) {
      assert.ok((await panel(p).innerText()).includes(text), text);
    }
    await panel(p).scrollIntoViewIfNeeded();
    await p.screenshot({ path: join(output, '468-review-preview.png') });
    await button(panel(p), '取消').click();
    await settle(p);
    assert.equal(await panel(p).count(), 0);
    await verify(p, [preview], 0);
    await start(p).click();
    await submit(p).click();
    await success(p);
    return verify(p, [preview, preview, confirm('batch-2')], 1);
  }, { prepare, viewport: {width: 1280, height: 820} });

  await run('469-spend-review-stale-busy-and-repeat', async p => {
    await open(p);
    await start(p).click();
    await submit(p).waitFor();
    await p.evaluate(() => { window.review.current = 'another-batch'; });
    await submit(p).click();
    await p.locator('[data-tone="error"]').filter({ hasText: '用量预览已失效' }).waitFor();
    assert.equal(await submit(p).count(), 0);
    await verify(p, [preview, confirm('batch-1')], 0);
    await p.evaluate(() => { window.review.next = 'busy'; });
    await start(p).click();
    await p.getByRole('alert').filter({ hasText: '等待落账' }).waitFor();
    assert.equal(await submit(p).count(), 0);
    await p.evaluate(() => { window.review.next = 'empty'; });
    await start(p).click();
    await p.getByText(/暂时没有可结转的记录/).waitFor();
    assert.equal(await submit(p).count(), 0);
    await p.evaluate(() => { window.review.next = 'invalid'; });
    await start(p).click();
    await p.getByRole('alert').filter({ hasText: '无法核对这批记录' }).waitFor();
    assert.equal(await submit(p).count(), 0);
    await p.evaluate(() => { window.review.next = null; });
    await button(p, '关闭提示').evaluateAll(nodes => nodes.forEach(node => node.click()));
    await start(p).click();
    await submit(p).scrollIntoViewIfNeeded();
    await p.screenshot({ path: join(output, '469-review-narrow.png') });
    await submit(p).evaluate(el => { el.click(); el.click(); });
    await success(p);
    return verify(p, [preview, confirm('batch-1'), preview, preview, preview, preview, confirm('batch-2')], 1);
  }, { prepare, desktopPlatform: 'windows', viewport: {width: 720, height: 560} });

  await run('478-review-original-time-and-probes', async p => {
    await open(p);
    await start(p).waitFor();
    const guidance = await p.getByRole('region', { name: '历史用量待核对' }).innerText();
    await p.evaluate(() => { window.review.next = 'probes'; });
    await start(p).click();
    const rows = panel(p).getByRole('listitem');
    await rows.first().waitFor();
    const probes = await rows.filter({hasText:'连接测试'}).allInnerTexts();
    await panel(p).scrollIntoViewIfNeeded();
    await p.screenshot({path:join(output,'478-probes.png')});
    assert.equal(probes.length,2);
    for (const text of probes) assert.match(text,/连接测试.*不占按需额度/);
    assert.match(probes[0],/预留 17 token/);
    assert.match(probes[1],/预留 9 token/);
    assert.equal(await rows.filter({hasText:'不占按需额度'}).count(),2);
    assert.match(guidance,/服务商.*完整用量/);
    assert.match(guidance,/原请求.*24 小时/);
    assert.match(guidance,/不会重发.*扣费/);
    await button(panel(p),'取消').click();
    return {guidance, probes, ...await verify(p, [preview], 0)};
  }, {prepare, viewport:{width:980,height:790}});
}
