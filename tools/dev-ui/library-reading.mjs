/** 实际根据阅读状态筛选、按请求偏移取页。23 的插入专用夹具不参与。 */
import assert from 'node:assert/strict';
import { button, configure, pendingRead, releaseRead, settle } from './flow-helpers.mjs';
import { calls, filters, heading, initPages, more, ordered, row, unseen } from './library-helpers.mjs';
import { connect, disconnect } from './flow-session.mjs';

const undo = (page) => button(page, '撤销').click();
const writes = (page) => calls(page, 'set_library_reading');
const actual = (page) => page.evaluate(() => window.__FSL_ACCEPTANCE__.items.filter((i) => i.readingGroup === 'unseen').length);
async function mark(page, n) {
  await row(page, n).click();
  await heading(page, `paged-${n}`);
  await page.keyboard.press('t');
}
async function verify(page, n, except, limit) {
  const count = n - except.length;
  await unseen(page, count).waitFor();
  await page.getByText(`${count} 个`, { exact: true }).waitFor();
  await settle(page);
  assert.equal(await actual(page), count);
  await ordered(page, n, except, limit);
  assert.equal(await button(page, '加载更多').count(), Number(count > limit));
  if (count === 0) {
    await page.getByText('这一类还没有。', { exact: true }).waitFor();
    assert.equal(await page.getByRole('heading', { name: /^paged-/ }).count(), 0);
  }
}
export async function runReadingChecks({ run, nav }) {
  for (const [index, n] of [0, 1, 79, 80, 81].entries()) {
    await run(`${93 + index}-lib-pages-size-${n}`, async (page) => {
      await initPages(page, nav, n);
      await verify(page, n, [], 80);
      if (!n) {
        await page.keyboard.press('t');
        assert.deepEqual(await writes(page), []);
        return;
      }
      const last = Math.min(n, 80);
      await mark(page, last);
      await verify(page, n, [last], 80);
      await undo(page);
      await verify(page, n, [], 80);
      if (n > 80) {
        await more(page);
        await row(page, 81).waitFor();
        await verify(page, n, [], 160);
      }
      assert.deepEqual((await writes(page)).map((w) => w.group), ['want', 'unseen']);
    });
  }

  await run('98-lib-pages-expand-undo', async (page) => {
    await initPages(page, nav, 161);
    await more(page);
    await row(page, 160).waitFor();
    await verify(page, 161, [], 160);
    await mark(page, 80);
    await verify(page, 161, [80], 160);
    const after = await filters(page);
    assert.equal(after.limit, 160);
    await undo(page);
    await verify(page, 161, [], 160);
    await more(page);
    await row(page, 161).waitFor();
    await verify(page, 161, [], 240);
    await mark(page, 120);
    await verify(page, 161, [120], 240);
    await undo(page);
    await row(page, 161).waitFor();
    await verify(page, 161, [], 240);
    return { after, last: await filters(page) };
  });

  await run('99-lib-pages-late-count', async (page) => {
    await initPages(page, nav, 81);
    await configure(page, { delayNext: 'list_library_view' });
    await mark(page, 1);
    await pendingRead(page);
    await mark(page, 2);
    await verify(page, 81, [1, 2], 80);
    await releaseRead(page);
    await verify(page, 81, [1, 2], 80);
  });

  await run('100-lib-pages-late-append', async (page) => {
    await initPages(page, nav, 161);
    await configure(page, { delayNext: 'list_library_view' });
    await more(page);
    await pendingRead(page);
    assert.equal((await filters(page)).offset, 80);
    await mark(page, 1);
    await verify(page, 161, [1], 80);
    await releaseRead(page);
    await verify(page, 161, [1], 80);
    await more(page);
    await row(page, 161).waitFor();
    await verify(page, 161, [1], 160);
  });

  for (const [name, failure] of [['101-lib-pages-zero', 'zero'], ['102-lib-pages-reject', 'reject']]) {
    await run(name, async (page) => {
      await initPages(page, nav, 1);
      await configure(page, { readingFailure: failure });
      const before = (await calls(page, 'list_library_view')).length;
      await mark(page, 1);
      await page.waitForFunction(() => window.__FSL_ACCEPTANCE__.calls.some((c) => c.command === 'set_library_reading'));
      await settle(page);
      assert.equal(await button(page, '撤销').count(), 0);
      assert.equal(await page.getByText(/已标为「想试」/).count(), 0);
      await page.getByText(/没有改动|保存失败/).waitFor();
      await verify(page, 1, [], 80);
      await heading(page, 'paged-1');
      assert.equal((await calls(page, 'list_library_view')).length, before + 1);
    });
  }

  await run('103-lib-pages-retry', async (page) => {
    await initPages(page, nav, 161);
    await more(page);
    await row(page, 160).waitFor();
    await configure(page, { failNext: 'list_library_view' });
    await mark(page, 80);
    await button(page, '重试刷新').waitFor();
    await ordered(page, 161, [80], 159);
    assert.equal(await actual(page), 160);
    await button(page, '重试刷新').click();
    await verify(page, 161, [80], 160);
    assert.equal((await writes(page)).length, 1);
    assert.deepEqual(await calls(page, 'sync_github_stars'), []);
  });

  await run('104-lib-sync-cold', async (page) => {
    // 今日首屏也会读取场景，这里只计入资料库首读、同步重读、手动重试。
    await page.waitForFunction(() => window.__FSL_ACCEPTANCE__.calls.some((c) => c.command === 'list_scenarios'));
    const before = (await calls(page, 'list_scenarios')).length;
    await configure(page, { delayNext: 'list_scenarios' });
    await nav(page, '资料库');
    await pendingRead(page);
    await heading(page, 'cover');
    const loading = page.getByText('正在读取…', { exact: true });
    await loading.waitFor();
    await configure(page, { failNext: 'list_scenarios' });
    await button(page, '同步').click();
    await button(page, '重试刷新').waitFor();
    await releaseRead(page);
    assert.equal(await loading.count(), 0, '失败后不得仍显示正在读取');
    await heading(page, 'cover');
    await button(page, '重试刷新').click();
    await button(page, /^图文设计\s*5$/).waitFor();
    await page.getByTitle('fixture/new-star', { exact: true }).waitFor();
    assert.equal(await loading.count(), 0);
    assert.equal((await calls(page, 'sync_github_stars')).length, 1);
    const reads = (await calls(page, 'list_scenarios')).length - before;
    assert.equal(reads, 3);
    return { today: before, library: reads, syncs: 1 };
  });

  await run('105-lib-pages-reverse-writes', async (page) => {
    await initPages(page, nav, 161);
    await configure(page, { delayNext: 'set_library_reading' });
    await mark(page, 1);
    await pendingRead(page);
    await mark(page, 2);
    await unseen(page, 159).waitFor();
    await heading(page, 'paged-3');
    await row(page, 42).click();
    await heading(page, 'paged-42');
    await releaseRead(page);
    await verify(page, 161, [1, 2], 80);
    await heading(page, 'paged-42');
    assert.equal((await writes(page)).length, 2);
  });

  await run('106-lib-pages-undo-zero', async (page) => {
    await initPages(page, nav, 1);
    await mark(page, 1);
    await verify(page, 1, [1], 80);
    await configure(page, { readingFailure: 'zero' });
    await undo(page);
    await page.getByText(/没有改动/).waitFor();
    await verify(page, 1, [1], 80);
    assert.equal((await writes(page)).length, 2);
  });

  await run('107-lib-pages-undo-session', async (page) => {
    await initPages(page, nav, 81);
    await mark(page, 1);
    await unseen(page, 80).waitFor();
    await nav(page, '今日');
    await nav(page, '资料库');
    await heading(page, 'paged-2');
    await undo(page);
    await verify(page, 81, [], 80);
    await mark(page, 1);
    await unseen(page, 80).waitFor();
    await disconnect(page);
    await connect(page);
    await undo(page);
    await settle(page);
    assert.equal((await writes(page)).length, 3, '旧账号的撤销不能在新连接写入');
  });

  const status = (page, name) => page.getByRole('group', { name: '我的状态' }).getByRole('button', { name, pressed: true, exact: true });
  await run('108-lib-pages-late-detail', async (page) => {
    await nav(page, '资料库');
    await heading(page, 'paged-1');
    await configure(page, { delayNext: 'get_library_detail' });
    await row(page, 2).click();
    await pendingRead(page);
    await configure(page, { failNext: 'list_library_view' });
    await page.keyboard.press('t');
    await button(page, '重试刷新').waitFor();
    await releaseRead(page);
    await heading(page, 'paged-2');
    await status(page, '想试').waitFor();
    await button(page, '重试刷新').click();
    await button(page, /^想试\s*1$/).waitFor();
    assert.equal((await writes(page)).length, 1);
  });

  await run('109-lib-pages-today-undo', async (page) => {
    await initPages(page, nav, 1);
    await mark(page, 1);
    await unseen(page, 0).waitFor();
    await nav(page, '今日');
    await heading(page, 'paged-1');
    await status(page, '想试').waitFor();
    await undo(page);
    await status(page, '没看').waitFor();
    assert.equal(await actual(page), 1);
    await nav(page, '资料库');
    await mark(page, 1);
    await unseen(page, 0).waitFor();
    await nav(page, '今日');
    await heading(page, 'paged-1');
    await button(page, '在用').click();
    await status(page, '在用').waitFor();
    await button(page, '撤销').nth(1).waitFor();
    await button(page, '撤销').first().click();
    await settle(page);
    assert.equal((await writes(page)).length, 4);
    assert.equal(await page.evaluate(() => window.__FSL_ACCEPTANCE__.items[0].readingGroup), 'in_use');
  });

  await run('110-lib-pages-narrow-empty', async (page) => {
    await initPages(page, nav, 1);
    await page.setViewportSize({ width: 720, height: 560 });
    await mark(page, 1);
    await page.getByText('这一类还没有。', { exact: true }).waitFor();
    await undo(page);
    await row(page, 1).waitFor();
    await row(page, 1).click();
    await status(page, '没看').waitFor();
  });

  await run('111-lib-pages-serial', async (page) => {
    await nav(page, '资料库');
    await heading(page, 'paged-1');
    await configure(page, { delayNext: 'set_library_reading' });
    await page.keyboard.press('t');
    await pendingRead(page);
    await page.keyboard.press('u');
    assert.equal((await writes(page)).length, 1);
    await releaseRead(page);
    await status(page, '在用').waitFor();
    await undo(page);
    await status(page, '想试').waitFor();
    assert.deepEqual((await writes(page)).map(({ group }) => group), ['want', 'in_use', 'want']);
  });

  await run('112-lib-pages-undo-after-error', async (page) => {
    await nav(page, '资料库');
    await heading(page, 'paged-1');
    await page.keyboard.press('t');
    await status(page, '想试').waitFor();
    await configure(page, { readingFailure: 'reject' });
    await page.keyboard.press('u');
    await page.getByText(/保存失败/).waitFor();
    await configure(page, { readingFailure: null });
    await undo(page);
    await status(page, '没看').waitFor();
    assert.deepEqual((await writes(page)).map(({ group }) => group), ['want', 'in_use', 'unseen']);
  });

  await run('113-lib-pages-restore-retry', async (page) => {
    await initPages(page, nav, 161);
    await more(page);
    await row(page, 120).click();
    await heading(page, 'paged-120');
    await nav(page, '今日');
    await heading(page, 'paged-1');
    await configure(page, { failNext: 'list_library_view' });
    await nav(page, '资料库');
    await page.getByText(/读取失败|列表刷新失败/).waitFor();
    assert.equal(await page.getByText('这一类还没有。', { exact: true }).count(), 0);
    await button(page, '重试').click();
    await heading(page, 'paged-120');
    await verify(page, 161, [], 160);
    assert.deepEqual(await calls(page, 'sync_github_stars'), []);
  });
}
