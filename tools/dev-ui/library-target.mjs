/** 具体项目在同步中改名、移除和重新出现。 */
import assert from 'node:assert/strict';
import { button, configure, pendingRead, releaseRead, settle } from './flow-helpers.mjs';
import { calls, filters, heading, initPages, more, row, search, unseen } from './library-helpers.mjs';

const missing = (page) => page.getByText(/这个项目已不在资料库/);
const similar = (page) => page.getByTitle('fixture/cover-extra', { exact: true });
async function openExact(page, remove = false) {
  await page.evaluate(() => {
    const { items } = window.__FSL_ACCEPTANCE__;
    items.unshift({ ...items[0], id: 'fixture:0', fullName: 'fixture/cover-extra', oneLiner: '近似项目' });
  });
  await page.keyboard.press('Meta+k');
  await page.getByRole('combobox', { name: '搜索工具或输入快捷操作', exact: true }).fill('cover');
  const choice = page.getByRole('option', { name: /fixture\/cover(?!-)/ });
  await choice.waitFor();
  if (remove) await page.evaluate(() => {
    const f = window.__FSL_ACCEPTANCE__;
    f.removed = f.items.splice(1, 1);
  });
  await choice.click();
  if (remove) await missing(page).waitFor();
  else await heading(page, 'cover');
}
const rename = (page) => page.evaluate(() => {
  const { items } = window.__FSL_ACCEPTANCE__;
  items[1] = { ...items[1], fullName: 'fixture/renamed', oneLiner: '更新过的项目' };
});
const reinsert = (page, offPage) => page.evaluate((later) => {
  const { items, removed } = window.__FSL_ACCEPTANCE__;
  if (later) {
    for (let i = 0; i < 175; i++) items.push({ ...items[0], id: 'other:' + i, fullName: 'fixture/item-' + i });
    items.push(...removed);
  } else items.splice(1, 0, ...removed);
  removed.length = 0;
}, offPage);
const sync = (page) => button(page, '同步').click();
async function check(page, title, id) {
  await heading(page, title);
  await button(page, '同步').waitFor();
  await settle(page);
  assert.equal(await missing(page).count(), 0);
  assert.equal((await calls(page, 'get_library_detail')).at(-1).id, id);
  return { title, id, filters: await filters(page) };
}

export async function runTargetChecks({ run, nav }) {
  await run('114-lib-sync-rename-after-open', async (page) => {
    await openExact(page);
    await rename(page);
    await sync(page);
    const result = await check(page, 'renamed', 'fixture:1');
    assert.equal(await search(page).inputValue(), '');
    assert.equal(result.filters.selectedId, 'fixture:1');
    return result;
  });

  for (const [name, later] of [['115-lib-sync-reappear', false], ['116-lib-sync-reappear-off-page', true]]) {
    await run(name, async (page) => {
      await openExact(page, true);
      await reinsert(page, later);
      const before = (await calls(page, 'get_library_detail')).length;
      await sync(page);
      const result = await check(page, 'cover', 'fixture:1');
      assert.deepEqual((await calls(page, 'get_library_detail')).slice(before).map(({ id }) => id), ['fixture:1']);
      assert.equal(result.filters.selectedId, 'fixture:1');
      if (later) {
        await page.getByText(/当前项目已移到后面的页面/).waitFor();
        assert.equal(await page.getByTitle('fixture/cover', { exact: true }).count(), 0);
      }
      return result;
    });
  }

  await run('117-lib-pages-return-insert', async (page) => {
    await initPages(page, nav, 161);
    await more(page);
    await row(page, 120).click();
    await heading(page, 'paged-120');
    const position = () => row(page, 120).evaluate((node) => {
      const list = node.closest('[data-repo-id]').parentElement;
      const top = node.getBoundingClientRect().top - list.getBoundingClientRect().top;
      if (top < 0 || top >= list.clientHeight) throw new Error('原选项在视口外');
      return top;
    });
    await settle(page);
    const before = await position();
    await page.keyboard.press('Meta+k');
    await page.getByRole('combobox', { name: '搜索工具或输入快捷操作', exact: true }).fill('paged-160');
    await page.getByRole('option', { name: /fixture\/paged-160/ }).click();
    await heading(page, 'paged-160');
    await page.evaluate(() => {
      const { items } = window.__FSL_ACCEPTANCE__;
      for (const n of [401, 402]) items.unshift({ ...items[0], id: 'paged:' + n, fullName: 'fixture/paged-' + n });
    });
    await button(page, '返回原列表').click();
    await heading(page, 'paged-120');
    await unseen(page, 163).waitFor();
    await settle(page);
    const after = await position();
    assert(Math.abs(before - after) <= 1, `插入两项后漂移 ${after - before} 像素`);
    assert.equal((await filters(page)).limit, 160);
    return { before, after };
  });

  await run('118-lib-sync-manual-wins', async (page) => {
    await openExact(page);
    await rename(page);
    await configure(page, { delayNext: 'list_library_view' });
    await sync(page);
    await pendingRead(page);
    await similar(page).click();
    await heading(page, 'cover-extra');
    await releaseRead(page);
    await page.getByRole('button', { name: /^全部\s*6$/ }).waitFor();
    assert.equal(await search(page).inputValue(), 'fixture/cover');
    return check(page, 'cover-extra', 'fixture:0');
  });

  await run('119-lib-sync-reappeared-manual', async (page) => {
    await openExact(page, true);
    await page.keyboard.press('j');
    await heading(page, 'cover-extra');
    await reinsert(page, false);
    await sync(page);
    await page.getByText('详情版本 2 · fixture:0。', { exact: true }).waitFor();
    return check(page, 'cover-extra', 'fixture:0');
  });

  await run('120-lib-sync-typed-wins', async (page) => {
    await openExact(page);
    await rename(page);
    await configure(page, { delayNext: 'list_library_view' });
    await sync(page);
    await pendingRead(page);
    await search(page).fill('legacy');
    await releaseRead(page);
    await heading(page, 'legacy');
    assert.equal(await search(page).inputValue(), 'legacy');
    assert.equal((await filters(page)).keyword, 'legacy');
  });

  await run('128-lib-pages-narrow-return', async (page) => {
    await page.evaluate(() => window.__FSL_ACCEPTANCE__.items.splice(161));
    await nav(page, '资料库');
    await row(page, 1).waitFor();
    await more(page);
    const selected = row(page, 120);
    await selected.evaluate((element) => element.scrollIntoView({ block: 'center' }));
    const position = () => selected.evaluate((element) => {
      const list = element.closest('[data-repo-id]').parentElement;
      return element.getBoundingClientRect().top - list.getBoundingClientRect().top;
    });
    await settle(page);
    const before = await position();
    assert(before > 0 && before < 560);
    await selected.click();
    await heading(page, 'paged-120');
    await page.keyboard.press('Meta+k');
    await page.getByRole('combobox', { name: '搜索工具或输入快捷操作', exact: true }).fill('paged-160');
    await page.getByRole('option', { name: /fixture\/paged-160/ }).click();
    await heading(page, 'paged-160');
    await button(page, '返回原列表').click();
    await heading(page, 'paged-120');
    await button(page, '返回').click();
    await selected.waitFor();
    await settle(page);
    const after = await position();
    assert(Math.abs(before - after) <= 1, `窄屏返回后第 120 行从 ${before} 漂到 ${after}`);
    assert.equal(await row(page, 160).count(), 1);
    assert.equal(await row(page, 161).count(), 0);
    return { before, after };
  }, { viewport: { width: 720, height: 560 } });
}
