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
