import assert from 'node:assert/strict';
import { button, configure, pendingRead, releaseRead, settle } from './flow-helpers.mjs';
import { connect, disconnect } from './flow-session.mjs';
import { calls, filters, heading, initPages, more, ordered, row, search, unseen } from './library-helpers.mjs';
import { runSearchTarget } from './upgrade.mjs';

const back = (page) => button(page, '返回原列表');
const open = async (page, text) => {
  await page.keyboard.press('Meta+k');
  await page.getByRole('combobox').fill(text);
};
const addSimilar = (page) => page.evaluate(() => {
  const { items } = window.__FSL_ACCEPTANCE__;
  items.unshift({ ...items[0], id: 'fixture:0', fullName: 'fixture/cover-extra', oneLiner: '近似项目' });
});
const coverOption = (page) => page.getByRole('option', { name: /fixture\/cover(?!-)/ });
const position = (page) => row(page, 120).evaluate((node) => {
  const list = node.closest('[data-repo-id]').parentElement;
  const y = node.getBoundingClientRect().top - list.getBoundingClientRect().top;
  if (y < 0 || y >= list.clientHeight) throw new Error('第 120 项应在可视范围内');
  return y;
});

export async function runNavigationChecks({ run, nav }) {
  await runSearchTarget({ run, nav });
  await run('84-lib-keyboard-id', async (page) => {
    await addSimilar(page);
    const opener = button(page, '打开命令面板');
    await opener.focus();
    await open(page, 'cover');
    await coverOption(page).waitFor();
    await page.keyboard.press('ArrowDown');
    await page.keyboard.press('ArrowDown');
    assert(await coverOption(page).getAttribute('aria-selected') === 'true');
    await page.keyboard.press('Enter');
    await heading(page, 'cover');
    assert(await opener.evaluate((el) => el === document.activeElement));
    assert.equal((await calls(page, 'get_library_detail')).at(-1).id, 'fixture:1');
    assert.equal(await search(page).inputValue(), 'fixture/cover');
  });

  await run('85-lib-mouse-repeat', async (page) => {
    await addSimilar(page);
    await nav(page, '资料库');
    await heading(page, 'cover-extra');
    for (let i = 0; i < 2; ++i) {
      await search(page).focus();
      await open(page, 'cover');
      await coverOption(page).click();
      await heading(page, 'cover');
      assert(await search(page).evaluate((el) => el === document.activeElement));
      await page.getByTitle('fixture/cover-extra', { exact: true }).click();
      await heading(page, 'cover-extra');
    }
    await open(page, 'cover');
    await coverOption(page).waitFor();
    await page.keyboard.press('Enter');
    await page.waitForFunction(() => document.querySelector('input[aria-label="搜索资料库"]').value === 'cover');
    assert.equal(await back(page).count(), 0, '未选中时回车仍搜词');
  });

  await run('86-lib-pages-return', async (page) => {
    await initPages(page, nav, 161);
    await search(page).fill('paged-');
    await page.waitForFunction(() => window.__FSL_ACCEPTANCE__.calls.some((c) => c.args?.filters?.keyword === 'paged-'));
    await more(page);
    await row(page, 120).click();
    await heading(page, 'paged-120');
    const before = await position(page);
    const check = async () => {
      await heading(page, 'paged-120');
      await unseen(page, 161).waitFor();
      assert.equal(await search(page).inputValue(), 'paged-');
      assert.equal((await filters(page)).sort, 'relevance');
      assert.equal((await filters(page)).reading, 'unseen');
      await ordered(page, 161, [], 160);
      assert(Math.abs(await position(page) - before) <= 1, '切页或返回后第 120 项位置应保持');
    };
    await nav(page, '今日');
    await nav(page, '资料库');
    await check();
    await page.evaluate(() => {
      const { items } = window.__FSL_ACCEPTANCE__;
      items.push({ ...items[0], id: 'other', fullName: 'fixture/excluded', readingGroup: 'want' });
    });
    await open(page, 'excluded');
    await page.getByRole('option', { name: /fixture\/excluded/ }).click();
    await heading(page, 'excluded');
    await nav(page, '今日');
    await nav(page, '资料库');
    await heading(page, 'excluded');
    await back(page).click();
    await check();
    return { before, after: await position(page), filters: await filters(page) };
  });

  await run('87-lib-removed-hit', async (page) => {
    await addSimilar(page);
    await open(page, 'cover');
    await coverOption(page).waitFor();
    await page.evaluate(() => {
      const f = window.__FSL_ACCEPTANCE__;
      f.removed = f.items.splice(1, 1);
    });
    const before = (await calls(page, 'get_library_detail')).length;
    await coverOption(page).click();
    await page.getByText(/这个项目已不在资料库/).waitFor();
    const reads = (await calls(page, 'list_library_view')).length;
    await button(page, '同步').click();
    await page.waitForFunction((count) => window.__FSL_ACCEPTANCE__.calls.filter((c) => c.command === 'list_library_view').length > count, reads);
    await settle(page);
    await page.getByText(/这个项目已不在资料库/).waitFor();
    assert.deepEqual((await calls(page, 'get_library_detail')).slice(before), []);
    assert.equal(await page.getByRole('heading', { name: /^cover/ }).count(), 0);
  });

  await run('88-lib-narrow', async (page) => {
    await open(page, 'legacy');
    await page.getByRole('option', { name: /fixture\/legacy/ }).click();
    await heading(page, 'legacy');
    assert.equal(await page.getByTitle('fixture/legacy', { exact: true }).isVisible(), false);
  }, { viewport: { width: 720, height: 560 } });

  await run('89-lib-late-navigation', async (page) => {
    await nav(page, '资料库');
    await heading(page, 'cover');
    await configure(page, { delayNext: 'list_library_view' });
    await open(page, 'legacy');
    await page.getByRole('option', { name: /legacy/ }).click();
    await pendingRead(page);
    await open(page, 'archived');
    await page.getByRole('option', { name: /archived/ }).click();
    await heading(page, 'archived');
    await releaseRead(page);
    await heading(page, 'archived');
    assert.equal((await calls(page, 'get_library_detail')).some(({ id }) => id === 'fixture:2'), false);
    await back(page).click();
    await heading(page, 'cover');
  });

  await run('90-lib-change-account', async (page) => {
    await nav(page, '资料库');
    await heading(page, 'cover');
    await configure(page, { delayNext: 'get_library_detail' });
    await open(page, 'legacy');
    await page.getByRole('option', { name: /legacy/ }).click();
    await pendingRead(page);
    await disconnect(page);
    await connect(page);
    await nav(page, '资料库');
    await heading(page, 'second');
    await releaseRead(page);
    await heading(page, 'second');
    assert.equal(await search(page).inputValue(), '');
    assert.equal(await back(page).count(), 0);
  });

  await run('91-lib-renamed-id', async (page) => {
    await addSimilar(page);
    await open(page, 'cover');
    await coverOption(page).waitFor();
    await page.evaluate(() => {
      const { items } = window.__FSL_ACCEPTANCE__;
      const target = items.splice(1, 1)[0];
      target.fullName = 'fixture/renamed';
      for (let i = 0; i < 80; ++i) items.push({ ...items[0], id: 'similar:' + i, fullName: 'fixture/alternative-' + i });
      items.push(target);
    });
    const before = (await calls(page, 'get_library_detail')).length;
    await coverOption(page).click();
    await heading(page, 'renamed');
    assert.deepEqual((await calls(page, 'get_library_detail')).slice(before).map((c) => c.id), ['fixture:1']);
    assert.equal((await filters(page)).selectedId, 'fixture:1');
    assert.equal(await search(page).inputValue(), '');
    await more(page);
    assert.equal(await page.getByTitle('fixture/renamed', { exact: true }).count(), 1);
    await heading(page, 'renamed');
  });

  await run('92-lib-pages-sync-switch', async (page) => {
    await initPages(page, nav, 161);
    await more(page);
    await row(page, 160).waitFor();
    await configure(page, { delayNext: 'list_library_view' });
    await button(page, '同步').click();
    await pendingRead(page);
    await row(page, 120).click();
    await heading(page, 'paged-120');
    await nav(page, '今日');
    await releaseRead(page);
    await nav(page, '资料库');
    await heading(page, 'paged-120');
    await unseen(page, 162).waitFor();
    await position(page);
  });
}
