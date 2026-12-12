/** 升级验收。每项独立打开已构建的页面，所有写入只落在当前浏览器上下文的夹具里。 */
import assert from 'node:assert/strict';

const row = (page, name) => page.getByTitle(`fixture/${name}`, { exact: true });
const submit = (page) => page.getByRole('button', { name: '找', exact: true }).click();

async function expectVisible(locator, message) {
  try {
    await locator.waitFor({ state: 'visible' });
  } catch (error) {
    throw new Error(`${message}\n${error.message}`, { cause: error });
  }
}

export async function runSyncCurrentView({ run, nav }) {
  await run('UI-01', async (page) => {
    await nav(page, '资料库');
    await row(page, 'cover').waitFor();
    await page.getByRole('heading', { name: 'cover', exact: true }).waitFor();
    assert.equal(await row(page, 'new-star').count(), 0, '同步前不应存在新收藏');
    await page.getByRole('button', { name: '同步', exact: true }).click();
    await page.waitForFunction(() => window.__FSL_ACCEPTANCE__.items.some((item) => item.id === 'fixture:sync'));
    await expectVisible(row(page, 'new-star'), '同步已写入新收藏，当前资料库却没有展示它');
    assert.equal(await row(page, 'new-star').count(), 1, '同一收藏只能展示一次');
    await page.getByRole('button', { name: /^全部\s*5$/ }).waitFor();
    await page.getByText('详情版本 2 · fixture:1。', { exact: true }).waitFor();
    await page.getByRole('button', { name: '同步', exact: true }).waitFor();
    const reads = await page.evaluate(() => {
      const { calls } = window.__FSL_ACCEPTANCE__;
      return calls.slice(calls.findIndex((call) => call.command === 'sync_github_stars'))
        .filter((call) => ['list_library_view', 'get_library_detail'].includes(call.command)).map((call) => call.command);
    });
    assert.deepEqual(reads, ['list_library_view', 'get_library_detail']);
    return { reads };
  });
}

export async function runUpgrade({ run, nav, find, copyButton }) {
  async function copyPack(page) {
    await page.evaluate(() => { window.__FSL_ACCEPTANCE__.clipboard = ''; });
    await copyButton(page).click();
    await page.waitForFunction(() => window.__FSL_ACCEPTANCE__.clipboard.length > 0);
    return page.evaluate(() => window.__FSL_ACCEPTANCE__.clipboard);
  }

  await runSyncCurrentView({ run, nav });

  await run('UI-02', async (page) => {
    await find(page, '制作封面');
    assert.match(await copyPack(page), /任务：制作封面/);
    await page.getByRole('textbox', { name: '你想解决什么' }).fill('剪辑视频');
    // 允许重新生成或暂时禁用复制。若仍能点，必须验证实际复制出的文本。
    if (!(await copyButton(page).isVisible()) || !(await copyButton(page).isEnabled())) await submit(page);
    const copied = await copyPack(page);
    assert.doesNotMatch(copied, /制作封面/, '换题后仍复制了上一个任务的交接单');
    assert.match(copied, /任务：剪辑视频/, '交接单缺少当前任务');
  });

  await run('UI-03', async (page) => {
    await nav(page, '资料库');
    await row(page, 'cover').waitFor();
    await page.getByRole('button', { name: /^待 AI 整理\s*1$/ }).click();
    await page.getByRole('heading', { name: 'pending', exact: true }).waitFor();
    assert.equal(await row(page, 'cover').count(), 0, '筛选必须先排除目标项目');
    await page.keyboard.press('Meta+k');
    await page.getByRole('combobox').fill('cover');
    await page.getByRole('option', { name: /fixture\/cover/ }).click();
    await page.getByRole('dialog', { name: '搜索与快捷操作' }).waitFor({ state: 'hidden' });
    await expectVisible(page.getByRole('heading', { name: 'cover', exact: true }), '全局搜索选中的项目被资料库原有筛选挡住');
  });

  await run('UI-04', async (page) => {
    await nav(page, '资料库');
    await page.getByRole('button', { name: /^没看\s*81$/ }).click();
    await page.waitForFunction(() => window.__FSL_ACCEPTANCE__.calls.some(
      (call) => call.command === 'list_library_view' && call.args.filters.reading === 'unseen',
    ));
    await row(page, 'paged-80').waitFor();
    assert.equal(await row(page, 'paged-81').count(), 0, '必须从只加载前 80 条的状态开始');
    await row(page, 'paged-1').click();
    await page.keyboard.press('t');
    await page.getByRole('button', { name: /^没看\s*80$/, pressed: true }).waitFor();
    await row(page, 'paged-1').waitFor({ state: 'detached' });
    const first = await page.evaluate(() => window.__FSL_ACCEPTANCE__.items.find((item) => item.fullName === 'fixture/paged-1')?.readingGroup);
    assert.equal(first, 'want', '第一条必须保存为想试');
    await expectVisible(row(page, 'paged-81'), '筛选结果剩 80 条，原第 81 条没有补进第一页');
    const titles = await page.locator('b[title^="fixture/paged-"]').evaluateAll((rows) => rows.map((node) => node.title));
    assert.deepEqual(titles, Array.from({ length: 80 }, (_, i) => `fixture/paged-${i + 2}`), '移出一条后剩余项目应无遗漏、无重复、顺序不变');
  });

  await run('UI-05', async (page) => {
    // 当前页同题重查，区别于基线第 17 项通过命令面板显式开启新任务。
    await find(page);
    await page.getByRole('button', { name: '从交接单移除 fixture/legacy', exact: true }).click();
    await page.getByRole('button', { name: '加入交接单 fixture/archived', exact: true }).click();
    await page.locator('label').filter({ has: page.getByRole('radio', { name: /程序用/ }) }).click();
    const copiedIds = async () => JSON.parse(await copyPack(page)).items.map((item) => item.repoId);
    const manual = ['fixture:1', 'fixture:3'];
    assert.deepEqual(await copiedIds(), manual, '重查前必须已采用人工勾选');
    await submit(page);
    await page.waitForFunction(() => window.__FSL_ACCEPTANCE__.calls.filter((call) => call.command === 'solve_v2').length === 2);
    assert.deepEqual(await copiedIds(), manual, '同题重查丢失了人工勾选或重新加入已取消的工具');
  });
}
