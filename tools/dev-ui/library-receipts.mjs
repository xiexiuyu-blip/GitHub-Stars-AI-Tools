/** 不同页面的同一项目。delayNext 在数据已写入之后挂起回执。 */
import assert from 'node:assert/strict';
import { button, configure, pendingRead, releaseRead, settle } from './flow-helpers.mjs';
import { calls, heading, initPages, row, unseen } from './library-helpers.mjs';

const status = (root, name) => root.getByRole('group', { name: '我的状态' })
  .getByRole('button', { name, exact: true, pressed: true }).waitFor();
const changes = async (page) => (await calls(page, 'set_library_reading')).map(({ group }) => group);
const saved = (page) => page.evaluate(() => window.__FSL_ACCEPTANCE__.items.find((item) => item.id === 'fixture:1').readingGroup);
const notice = (page, group) => page.getByRole('status').filter({ hasText: `已标为「${group}」` });
const undo = (page) => button(page, '撤销').click();

async function want(page, nav, delay = false) {
  await nav(page, '资料库');
  await heading(page, 'cover');
  if (delay) await configure(page, { delayNext: 'set_library_reading' });
  await page.keyboard.press('t');
  if (delay) await pendingRead(page);
  else await button(page, '撤销').waitFor();
  assert.equal(await saved(page), 'want');
}

async function drawer(page, find, delay = false) {
  await find(page, '制作封面');
  if (delay) await configure(page, { delayNext: 'get_library_detail' });
  await page.getByRole('main').getByText('fixture/cover', { exact: true }).first().click();
  const box = page.getByRole('dialog', { name: 'fixture/cover 的详情' });
  if (delay) await pendingRead(page);
  else await status(box, '想试');
  return box;
}

export async function runReceiptChecks({ run, nav, find }) {
  await run('121-lib-drawer-newer-write', async (page) => {
    await want(page, nav, true);
    const box = await drawer(page, find);
    // 抽屉读取已证实 T 落库，第二次写入必须能在旧回执放行前完成。
    await button(box, '在用').click();
    await page.waitForFunction(() => window.__FSL_ACCEPTANCE__.items[0].readingGroup === 'in_use');
    await status(box, '在用');
    await button(page, '关闭详情').click();
    await nav(page, '资料库');
    await status(page, '在用');
    await releaseRead(page);
    const old = notice(page, '想试');
    const stale = await old.count();
    // 若错误地出现旧撤销，实际点击，不能用未找到完整提示正文来判通过。
    if (stale) await button(old, '撤销').click();
    await settle(page);
    assert.equal(await saved(page), 'in_use', '旧撤销覆盖了抽屉的新状态');
    assert.equal(stale, 0, '过期写入不能再给出成功提示或撤销');
    await status(page, '在用');
    assert.deepEqual(await changes(page), ['want', 'in_use']);
    await button(notice(page, '在用'), '撤销').click();
    await status(page, '想试');
    assert.equal(await saved(page), 'want');
    return { stale, changes: await changes(page) };
  });

  for (const [name, delay] of [['122-lib-undo-drawer', false], ['123-lib-undo-drawer-late-detail', true]]) {
    await run(name, async (page) => {
      await want(page, nav);
      const box = await drawer(page, find, delay);
      await undo(page);
      await page.waitForFunction(() => window.__FSL_ACCEPTANCE__.items[0].readingGroup === 'unseen');
      if (delay) await releaseRead(page);
      await status(box, '没看');
      assert.deepEqual(await changes(page), ['want', 'unseen']);
      return { saved: await saved(page), shown: '没看' };
    });
  }

  for (const [name, failure] of [['124-lib-queued-reject', 'reject'], ['125-lib-queued-zero', 'zero']]) {
    await run(name, async (page) => {
      await want(page, nav, true);
      await configure(page, { readingFailure: failure });
      await page.keyboard.press('u');
      assert.deepEqual(await changes(page), ['want']);
      await releaseRead(page);
      await page.getByText(/没有改动|保存失败/).waitFor();
      await status(page, '想试');
      assert.equal(await button(page, '撤销').count(), 1);
      assert.equal(await notice(page, '在用').count(), 0);
      await configure(page, { readingFailure: null });
      await undo(page);
      await status(page, '没看');
      assert.equal(await saved(page), 'unseen');
      assert.deepEqual(await changes(page), ['want', 'in_use', 'unseen']);
      return { failure, changes: await changes(page) };
    });
  }

  await run('126-lib-pages-today-count', async (page) => {
    await initPages(page, nav, 1);
    await page.keyboard.press('t');
    await unseen(page, 0).waitFor();
    await nav(page, '今日');
    await heading(page, 'paged-1');
    const stat = page.getByRole('button', { name: /^想试.*你标的/ }).first();
    const before = await stat.innerText();
    assert.match(before, /1/);
    await configure(page, { delayNext: 'get_today_view' });
    await undo(page);
    await pendingRead(page);
    await stat.click();
    await page.waitForFunction(() => window.__FSL_ACCEPTANCE__.calls.some((c) => c.args?.filters?.reading === 'want'));
    await releaseRead(page);
    const after = await stat.innerText();
    const count = await page.evaluate(() => window.__FSL_ACCEPTANCE__.items.filter((i) => i.readingGroup === 'want').length);
    assert.equal(count, 0);
    assert.equal(await row(page, 1).count(), 0);
    assert.equal(await page.getByRole('heading', { name: 'paged-1' }).count(), 0);
    assert.match(after, /0/);
    assert.deepEqual(await changes(page), ['want', 'unseen']);
    assert.equal((await calls(page, 'sync_github_stars')).length, 0);
    return { before, after, count };
  });

  await run('127-lib-drawer-early-failure', async (page) => {
    await want(page, nav, true);
    const box = await drawer(page, find);
    await configure(page, { readingFailure: 'reject' });
    await button(box, '在用').click();
    await page.getByText(/保存失败/).waitFor();
    await releaseRead(page);
    await status(box, '想试');
    await configure(page, { readingFailure: null });
    await undo(page);
    await status(box, '没看');
    assert.deepEqual(await changes(page), ['want', 'in_use', 'unseen']);
  });

  for (const [name, fail] of [['129-lib-undo-during-failure', true], ['130-lib-undo-during-success', false]]) {
    await run(name, async (page) => {
      await want(page, nav);
      await status(page, '想试');
      await configure(page, fail
        ? { delayFailure: 'set_library_reading', failureMessage: '隔离验收：保存失败' }
        : { delayNext: 'set_library_reading' });
      await page.keyboard.press('u');
      await pendingRead(page);
      await button(notice(page, '想试'), '撤销').click();
      assert.deepEqual(await changes(page), ['want', 'in_use']);
      await releaseRead(page);
      if (fail) await page.getByText(/保存失败/).waitFor();
      const current = fail ? '想试' : '在用';
      await status(page, current);
      const beforeUndo = await saved(page);
      assert.equal(beforeUndo, fail ? 'want' : 'in_use');
      assert.deepEqual(await changes(page), ['want', 'in_use'], '不能自动撤销挂起的写入');
      assert.equal(await button(page, '撤销').count(), 1, '保存完成后只保留当前有效的撤销');
      await button(notice(page, current), '撤销').click();
      await status(page, fail ? '没看' : '想试');
      const afterUndo = await saved(page);
      assert.equal(afterUndo, fail ? 'unseen' : 'want');
      assert.deepEqual(await changes(page), ['want', 'in_use', afterUndo]);
      return { beforeUndo, afterUndo, changes: await changes(page) };
    });
  }
}
