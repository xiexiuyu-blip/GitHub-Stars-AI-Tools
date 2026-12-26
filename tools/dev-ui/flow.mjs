/** FLOW-01。检测实际写入的文字，所有调用和剪贴板均由浏览器上下文替换。 */
import assert from 'node:assert/strict';

import { button, question, submit, configure, clipboard, settle, format, pendingRead, releaseRead, copyPack, blocked } from './flow-helpers.mjs';
import { runSessionChecks } from './flow-session.mjs';

// 这两趟要真的发到精选替身；只有明确的按需授权有效，后台仍单独暂停。
function preparePaidRerank() {
  window.__FSL_ACCEPTANCE__.spend.seed({providerConfigured:true,onDemandLimit:50000,backgroundLimit:0,paused:true});
}

export async function runEditedQuestion({ run, find, copyButton }) {
  await run('UI-02', async (page) => {
    await find(page, '制作封面');
    assert.match(await copyPack(page, copyButton), /任务：制作封面/);
    await question(page).fill('剪辑视频');
    await blocked(page, copyButton);
    await submit(page);
    const copied = await copyPack(page, copyButton);
    assert.doesNotMatch(copied, /制作封面/, '换题后仍复制了上一个任务的交接单');
    assert.match(copied, /任务：剪辑视频/, '交接单缺少当前任务');
  });
}

export async function runFlowChecks({ run, nav, find, copyButton }) {
  await runSelectionChecks({ run, nav, find, copyButton });
  await runSessionChecks({ run, nav, find, copyButton });
  await run('44-flow-edit-late', async (page) => {
    await find(page);
    await configure(page, { delayPacks: true });
    await format(page, /程序用/);
    await page.waitForFunction(() => window.__FSL_ACCEPTANCE__.pendingPacks.length === 1);
    await question(page).fill('剪辑视频');
    await page.evaluate(() => window.__FSL_ACCEPTANCE__.resolvePacks());
    await settle(page);
    await blocked(page, copyButton);
    await nav(page, '今日');
    await nav(page, '找方案');
    assert.equal(await question(page).inputValue(), '剪辑视频');
    await configure(page, { delayPacks: false });
    await blocked(page, copyButton);
    await submit(page);
    const next = JSON.parse(await copyPack(page, copyButton));
    assert.deepEqual(next.task, { problem: '剪辑视频', mode: 'use_tools' });
    await question(page).fill('');
    await blocked(page, copyButton);
    await nav(page, '今日');
    await nav(page, '找方案');
    assert.equal(await question(page).inputValue(), '');
    await blocked(page, copyButton);
  });

  await run('45-flow-drawer-late', async (page) => {
    await find(page);
    const open = () => page.getByText('fixture/cover', { exact: true }).first().click();
    const install = page.getByRole('dialog').getByRole('button', { name: /帮我装好并试用/ });
    await open();
    await install.click();
    await page.waitForFunction(() => window.__FSL_ACCEPTANCE__.clipboard.includes('制作封面'));
    assert.match(await clipboard(page), /fixture:1/);
    await configure(page, { delayNext: 'copy_item_for_codex' });
    await install.click();
    await pendingRead(page);
    await button(page, '关闭详情').click();
    await question(page).fill('剪辑视频');
    await submit(page);
    const current = await copyPack(page, copyButton);
    assert.match(current, /剪辑视频/);
    await releaseRead(page);
    assert.equal(await clipboard(page), current, '旧抽屉不得覆盖新题交接单');
    await open();
    await install.click();
    assert.equal(await clipboard(page), '工具 fixture:1 任务：剪辑视频');
  });

  await run('46-flow-retry-after-edit', async (page) => {
    await find(page);
    await copyPack(page, copyButton);
    await configure(page, { failPacks: true });
    await question(page).fill('剪辑视频');
    await submit(page);
    const failure = page.getByText('验收：交接单生成失败', { exact: true });
    await failure.waitFor();
    await button(page, '重试').click();
    await page.waitForFunction(() => window.__FSL_ACCEPTANCE__.calls.filter((c) => c.command === 'build_reference_pack_v2').length === 3);
    await failure.waitFor();
    await blocked(page, copyButton);
    await configure(page, { failPacks: false, delayPacks: true });
    await button(page, '重试').click();
    await page.waitForFunction(() => window.__FSL_ACCEPTANCE__.pendingPacks.length === 1);
    await question(page).fill('导出字幕');
    await page.evaluate(() => window.__FSL_ACCEPTANCE__.rejectPacks());
    await settle(page);
    await blocked(page, copyButton);
    assert.equal(await failure.count(), 0);
  });

  await run('47-flow-editor-draft', async (page) => {
    await find(page);
    await configure(page, { delayNext: 'solve_v2' });
    await question(page).fill('剪辑视频');
    await submit(page);
    await pendingRead(page);
    await question(page).fill('导出字幕');
    await nav(page, '今日');
    await releaseRead(page);
    await nav(page, '找方案');
    assert.equal(await question(page).inputValue(), '导出字幕');
    await blocked(page, copyButton);
    await submit(page);
    const current = await copyPack(page, copyButton);
    assert.match(current, /导出字幕/);
    assert.doesNotMatch(current, /剪辑视频|制作封面/);
  });

  await run('48-flow-formats', async (page) => {
    const problem = '剪辑视频。不要上传原片，保留时间轴。';
    await find(page, problem);
    // B-42：疑似停更的 fixture/legacy 默认不自动预选，显式加入后再测主备顺序与各格式输出。
    await button(page, '加入交接单 fixture/legacy').click();
    await button(page, '设为主参考').click();
    for (const mode of ['use_tools', 'direct']) {
      if (mode === 'direct') await button(page, '仅交接问题（不带工具）').press('Enter');
      const ids = mode === 'direct' ? [] : ['fixture:2', 'fixture:1'];
      for (const [label, kind] of [[/文档/, 'markdown'], [/长期规则/, 'agents'], [/程序用/, 'json']]) {
        await format(page, label);
        const content = await copyPack(page, copyButton);
        const input = await page.evaluate(() => window.__FSL_ACCEPTANCE__.calls.findLast((c) => c.command === 'build_reference_pack_v2').args);
        assert.equal(input.format, kind);
        assert.equal(input.request.problem, problem);
        assert.equal(input.request.mode ?? 'useTools', mode === 'direct' ? 'direct' : 'useTools');
        assert.deepEqual(input.request.items.map((item) => item.repoId), ids);
        if (kind === 'json') {
          const data = JSON.parse(content);
          assert.deepEqual(data.task, { problem, mode });
          assert.deepEqual(data.items.map((i) => [i.repoId, i.rank, i.role]), ids.map((id, n) => [id, n + 1, n ? 'alternative' : 'main']));
        } else {
          if (kind === 'markdown') assert(content.includes(problem));
          else assert.match(content, /长期放在工作文件夹里.*剪辑视频。/);
          assert.equal(content.includes('## 先这样做'), mode === 'direct');
          assert.deepEqual([...content.matchAll(/fixture\/(?:legacy|cover)/g)].map((m) => m[0]), ids.length ? ['fixture/legacy', 'fixture/cover'] : []);
        }
      }
    }
  });

  await run('49-flow-direct-edit', async (page) => {
    await find(page);
    await button(page, '仅交接问题（不带工具）').click();
    await format(page, /程序用/);
    assert.equal(JSON.parse(await copyPack(page, copyButton)).task.mode, 'direct');
    await question(page).fill('剪辑视频');
    await blocked(page, copyButton);
    await question(page).fill('制作封面');
    await blocked(page, copyButton);
    await submit(page);
    assert.equal(JSON.parse(await copyPack(page, copyButton)).task.problem, '制作封面');
  });
}

export async function runSameQuestion({ run, find, copyButton }) {
  await run('UI-05', async (page) => {
    // 当前页同题重查，区别于基线第 17 项通过命令面板显式开启新任务。
    await find(page);
    // B-42：疑似停更的 fixture/legacy 不自动预选；取消默认项 fixture/cover 并手选 fixture/archived 验证重查保留人工勾选。
    assert.equal(await page.getByRole('button', { name: '加入交接单 fixture/legacy', exact: true }).count(), 1);
    await page.getByRole('button', { name: '从交接单移除 fixture/cover', exact: true }).click();
    await page.getByRole('button', { name: '加入交接单 fixture/archived', exact: true }).click();
    await page.locator('label').filter({ has: page.getByRole('radio', { name: /程序用/ }) }).click();
    const copiedIds = async () => JSON.parse(await copyPack(page, copyButton)).items.map((item) => item.repoId);
    const manual = ['fixture:3'];
    assert.deepEqual(await copiedIds(), manual, '重查前必须已采用人工勾选');
    await submit(page);
    await page.waitForFunction(() => window.__FSL_ACCEPTANCE__.calls.filter((call) => call.command === 'solve_v2').length === 2);
    assert.deepEqual(await copiedIds(), manual, '同题重查丢失了人工勾选或重新加入已取消的工具');
  });
}

async function runSelectionChecks({ run, nav, find, copyButton }) {
  const [cover, legacy, archived, pending] = ['fixture:1', 'fixture:2', 'fixture:3', 'fixture:4'];
  const ai = (repoId) => ({
    status: 'ok', items: [{ repoId, fit: 'best', reason: '验收推荐' }],
    noneFit: false, note: null, message: null, tokens: 0,
  });
  const remove = (page, name) => button(page, `从交接单移除 fixture/${name}`).click();
  const add = (page, name) => button(page, `加入交接单 fixture/${name}`).click();
  const ready = (page) => page.getByRole('button', { name: /交接单 fixture\// }).first().waitFor();
  async function manual(page) {
    assert.equal(await button(page, '加入交接单 fixture/legacy').count(), 1);
    await add(page, 'archived');
    await button(page, '设为主参考').click();
    await format(page, /程序用/);
  }
  async function checkPack(page, ids, mode = 'use_tools') {
    const data = JSON.parse(await copyPack(page, copyButton));
    assert.deepEqual(data.task, { problem: '制作封面', mode });
    assert.deepEqual(data.items.map((i) => [i.repoId, i.rank, i.role]), ids.map((id, n) => [id, n + 1, n ? 'alternative' : 'main']));
  }

  await run('50-flow-empty-is-manual', async (page) => {
    await find(page);
    assert.equal(await button(page, '加入交接单 fixture/legacy').count(), 1);
    await remove(page, 'cover');
    await blocked(page, copyButton);
    await submit(page);
    await ready(page);
    assert.equal(await page.getByRole('button', { name: /^从交接单移除 / }).count(), 0);
    assert.equal(await page.getByRole('button',{name:/^带选中工具/}).getAttribute('aria-pressed'), 'true');
    await blocked(page, copyButton);
    await format(page, /程序用/);
    await button(page, '仅交接问题（不带工具）').press('Enter');
    await checkPack(page, [], 'direct');
    await submit(page);
    await checkPack(page, [], 'direct');
    await page.getByRole('button',{name:/^带选中工具/}).click();
    await blocked(page, copyButton);
    assert.equal(await page.getByRole('button', { name: /^从交接单移除 / }).count(), 0);
  });

  await run('51-flow-keep-backup-main', async (page) => {
    await find(page);
    await manual(page);
    await checkPack(page, [archived, cover]);
    await nav(page, '今日');
    await nav(page, '找方案');
    await configure(page, { hitIds: [pending, cover, legacy], moreIds: [archived], defaults: [pending, legacy] });
    await submit(page);
    await checkPack(page, [archived, cover]);
    assert.equal(await button(page, '从交接单移除 fixture/archived').count(), 1);
  });

  await run('52-flow-unavailable', async (page) => {
    await find(page);
    await manual(page);
    await configure(page, { hitIds: [legacy, cover, pending], defaults: [legacy, pending] });
    await submit(page);
    await checkPack(page, [cover]);
    await page.getByText(/这次没找到 fixture\/archived，已从交接单移除/).waitFor();
    await configure(page, { hitIds: [pending, legacy] });
    await submit(page);
    await page.getByText(/这次没找到 fixture\/cover，已从交接单移除/).waitFor();
    await blocked(page, copyButton);
    await configure(page, { hitIds: [archived, cover, legacy, pending] });
    await submit(page);
    await ready(page);
    assert.equal(await page.getByRole('button', { name: /^从交接单移除 / }).count(), 0);
    await blocked(page, copyButton);
  });

  await run('53-flow-late-rerank', async (page) => {
    await find(page);
    await configure(page, { delayNext: 'solve_rerank_v2', rerankOutput: ai(legacy) });
    await button(page, 'AI 精选：关').click();
    await pendingRead(page);
    await manual(page);
    await releaseRead(page);
    await checkPack(page, [archived, cover]);
    await configure(page, { delayNext: 'solve_rerank_v2', rerankOutput: ai(pending) });
    await submit(page);
    await pendingRead(page);
    await checkPack(page, [archived, cover]);
    await releaseRead(page);
    await checkPack(page, [archived, cover]);
    assert.equal(await page.evaluate(() => window.__FSL_ACCEPTANCE__.spend.data.sentReranks), 2);
  }, { prepare: preparePaidRerank });

  await run('54-flow-search-order', async (page) => {
    await find(page);
    await manual(page);
    await configure(page, { delayNext: 'solve_v2', hitIds: [legacy, pending] });
    await submit(page);
    await pendingRead(page);
    await blocked(page, copyButton);
    await configure(page, { hitIds: [cover, archived, legacy, pending] });
    await submit(page);
    await ready(page);
    await add(page, 'pending');
    await releaseRead(page);
    await checkPack(page, [archived, cover, pending]);
  });

  await run('55-flow-palette-in-place', async (page) => {
    await find(page);
    await manual(page);
    await checkPack(page, [archived, cover]);
    await page.keyboard.press('Meta+k');
    await page.getByRole('combobox', { name: '搜索工具或输入快捷操作', exact: true }).fill('?制作封面');
    await page.keyboard.press('Enter');
    await page.waitForFunction(() => window.__FSL_ACCEPTANCE__.calls.filter((c) => c.command === 'solve_v2').length === 2);
    // B-42：疑似停更的 fixture/legacy 不自动预选。
    await checkPack(page, [cover]);
  });

  await run('56-flow-retry-selection', async (page) => {
    await find(page);
    await manual(page);
    await configure(page, { failNext: 'solve_v2' });
    await submit(page);
    await button(page, '重试').waitFor();
    await blocked(page, copyButton);
    await button(page, '重试').click();
    await checkPack(page, [archived, cover]);
    await configure(page, { delayNext: 'solve_v2' });
    await submit(page);
    await pendingRead(page);
    await nav(page, '今日');
    await releaseRead(page);
    await nav(page, '找方案');
    await blocked(page, copyButton);
    await submit(page);
    await checkPack(page, [archived, cover]);
  });

  await run('57-flow-default-until-edited', async (page) => {
    await find(page);
    await format(page, /程序用/);
    // B-42：疑似停更的 fixture/legacy 不自动预选。
    await checkPack(page, [cover]);
    await configure(page, { delayNext: 'solve_rerank_v2', rerankOutput: ai(archived) });
    await button(page, 'AI 精选：关').click();
    await pendingRead(page);
    await configure(page, { rerankOutput: ai(pending) });
    await submit(page);
    await checkPack(page, [pending]);
    await remove(page, 'pending');
    await releaseRead(page);
    assert.equal(await page.getByRole('button', { name: /^从交接单移除 / }).count(), 0);
    await blocked(page, copyButton);
    assert.equal(await page.evaluate(() => window.__FSL_ACCEPTANCE__.spend.data.sentReranks), 2);
  }, { prepare: preparePaidRerank });

  await run('58-flow-append-during-refresh', async (page) => {
    await find(page);
    await manual(page);
    await configure(page, { delayNext: 'solve_v2' });
    await submit(page);
    await pendingRead(page);
    await nav(page, '资料库');
    await page.getByTitle('fixture/pending', { exact: true }).click();
    await page.getByRole('heading', { name: 'pending', exact: true }).waitFor();
    await button(page, '加入当前方案').click();
    await releaseRead(page);
    await nav(page, '找方案');
    await page.getByText('点「找」后，按当前问题生成交接单。', { exact: true }).waitFor();
    await blocked(page, copyButton);
    await submit(page);
    await checkPack(page, [archived, cover, pending]);
  });

  await run('59-flow-add-back-from-direct', async (page) => {
    await find(page);
    await manual(page);
    await button(page, '仅交接问题（不带工具）').press('Enter');
    await checkPack(page, [], 'direct');
    await nav(page, '资料库');
    await page.getByRole('heading', { name: 'cover', exact: true }).waitFor();
    await button(page, '加入当前方案').click();
    await nav(page, '找方案');
    await checkPack(page, [archived, cover]);
  });
}
