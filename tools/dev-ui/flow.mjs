/** FLOW-01。检测实际写入的文字，所有调用和剪贴板均由浏览器上下文替换。 */
import assert from 'node:assert/strict';

const button = (page, name) => page.getByRole('button', { name, exact: true });
const question = (page) => page.getByRole('textbox', { name: '你想解决什么' });
const submit = (page) => button(page, '找').click();
const configure = (page, changes) => page.evaluate((changes) => { Object.assign(window.__FSL_ACCEPTANCE__, changes); }, changes);
const clipboard = (page) => page.evaluate(() => window.__FSL_ACCEPTANCE__.clipboard);
const settle = (page) => page.evaluate(() => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(() => done()))));
const format = (page, name) => page.locator('label').filter({ has: page.getByRole('radio', { name }) }).click();
const pendingRead = (page) => page.waitForFunction(() => window.__FSL_ACCEPTANCE__.pendingReads.length === 1);
async function releaseRead(page) {
  await page.evaluate(() => window.__FSL_ACCEPTANCE__.pendingReads.shift()());
  await settle(page);
}

async function copyPack(page, copyButton) {
  await configure(page, { clipboard: '' });
  await copyButton(page).click();
  await page.waitForFunction(() => window.__FSL_ACCEPTANCE__.clipboard.length > 0);
  return clipboard(page);
}

async function blocked(page, copyButton) {
  await configure(page, { clipboard: '保持原文' });
  if (await copyButton(page).isEnabled()) await copyButton(page).click();
  assert.equal(await clipboard(page), '保持原文', '不得复制其他题目或旧版内容');
  assert.equal(await copyButton(page).isEnabled(), false);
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
  await runEditedQuestion({ run, find, copyButton });
  await runSameQuestion({ run, find, copyButton });
  await runSelectionChecks({ run, nav, find, copyButton });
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
    await button(page, '设为主参考').click();
    for (const mode of ['use_tools', 'direct']) {
      if (mode === 'direct') await button(page, '不用这些工具，直接交给 AI 助手').press('Enter');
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
    await button(page, '不用这些工具，直接交给 AI 助手').click();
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
    await page.getByRole('button', { name: '从交接单移除 fixture/legacy', exact: true }).click();
    await page.getByRole('button', { name: '加入交接单 fixture/archived', exact: true }).click();
    await page.locator('label').filter({ has: page.getByRole('radio', { name: /程序用/ }) }).click();
    const copiedIds = async () => JSON.parse(await copyPack(page, copyButton)).items.map((item) => item.repoId);
    const manual = ['fixture:1', 'fixture:3'];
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
    await remove(page, 'legacy');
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
    await remove(page, 'cover');
    await remove(page, 'legacy');
    await blocked(page, copyButton);
    await submit(page);
    await ready(page);
    assert.equal(await page.getByRole('button', { name: /^从交接单移除 / }).count(), 0);
    assert.equal(await button(page, '改回挑工具').count(), 0);
    await blocked(page, copyButton);
    await format(page, /程序用/);
    await button(page, '不用这些工具，直接交给 AI 助手').press('Enter');
    await checkPack(page, [], 'direct');
    await submit(page);
    await checkPack(page, [], 'direct');
    await button(page, '改回挑工具').click();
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
  });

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
    await page.getByRole('combobox').fill('?制作封面');
    await page.keyboard.press('Enter');
    await page.waitForFunction(() => window.__FSL_ACCEPTANCE__.calls.filter((c) => c.command === 'solve_v2').length === 2);
    await checkPack(page, [cover, legacy]);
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
    await checkPack(page, [cover, legacy]);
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
  });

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
    await button(page, '不用这些工具，直接交给 AI 助手').press('Enter');
    await checkPack(page, [], 'direct');
    await nav(page, '资料库');
    await page.getByRole('heading', { name: 'cover', exact: true }).waitFor();
    await button(page, '加入当前方案').click();
    await nav(page, '找方案');
    await checkPack(page, [archived, cover]);
  });
}
