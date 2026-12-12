/** SYNC-01 的隔离旅程。用显式放行控制命令、读取和事件的顺序。 */
import assert from 'node:assert/strict';

const button = (page, name) => page.getByRole('button', { name, exact: true });
const row = (page, name) => page.getByTitle(`fixture/${name}`, { exact: true });
const heading = (page, name) => page.getByRole('heading', { name, exact: true }).waitFor();
const detail = (page, version, id = 'fixture:1') => page.getByText(`详情版本 ${version} · ${id}。`, { exact: true }).waitFor();
const sync = (page) => button(page, '同步').click();
const configure = (page, options) => page.evaluate((options) => { Object.assign(window.__FSL_ACCEPTANCE__, options); }, options);
const settle = (page) => page.evaluate(() => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(() => done()))));
const calls = (page, command) => page.evaluate((command) => window.__FSL_ACCEPTANCE__.calls.filter((call) => call.command === command).length, command);
const pending = (page) => page.waitForFunction(() => window.__FSL_ACCEPTANCE__.pendingReads.length === 1);
async function release(page) {
  await page.evaluate(() => window.__FSL_ACCEPTANCE__.pendingReads.shift()());
  await settle(page);
}

export async function runSyncChecks({ run, nav }) {
  await run('26-sync-auto-today', async (page) => {
    await detail(page, 1);
    await page.waitForFunction(() => Boolean(window.__FSL_ACCEPTANCE__.commit));
    assert.equal(await calls(page, 'sync_github_stars'), 1);
    const focused = page.getByRole('button', { name: /最近 7 天新收藏/, pressed: true });
    await focused.focus();
    const start = await page.evaluate(() => {
      const f = window.__FSL_ACCEPTANCE__;
      const index = f.calls.length;
      f.commit();
      return index;
    });
    await page.getByText('new-star', { exact: true }).waitFor();
    await page.getByRole('button', { name: /最近 7 天新收藏\s*5/, pressed: true }).waitFor();
    await detail(page, 2);
    await button(page, '同步中').waitFor();
    assert(await focused.evaluate((node) => node === document.activeElement), '自动刷新不能抢走焦点');
    await page.evaluate(() => {
      const f = window.__FSL_ACCEPTANCE__;
      f.emit('task-progress', f.lastSync);
      f.finish();
    });
    await button(page, '同步').waitFor();
    await settle(page);
    const reads = await page.evaluate((index) => window.__FSL_ACCEPTANCE__.calls.slice(index)
      .map((c) => c.command).filter((cmd) => ['get_today_view', 'list_library_view', 'get_library_detail', 'get_github_auth_state'].includes(cmd)), start);
    assert.deepEqual(reads.sort(), ['get_library_detail', 'get_today_view', 'list_library_view']);
    return { reads };
  });

  await run('27-sync-filter-retry', async (page) => {
    await nav(page, '资料库');
    await row(page, 'cover').waitFor();
    const input = page.getByRole('textbox', { name: '搜索资料库' });
    await input.fill('legacy');
    await heading(page, 'legacy');
    await button(page, '不太准，让 AI 重写（会花一点钱）').click();
    await row(page, 'legacy').click();
    await button(page, '先不了').waitFor();
    await configure(page, { failNext: 'get_library_detail' });
    await sync(page);
    await page.getByText(/收藏已同步，列表刷新失败/).waitFor();
    await detail(page, 1, 'fixture:2');
    await button(page, /^全部\s*4$/).waitFor();
    await button(page, '重试刷新').click();
    await button(page, /^全部\s*5$/).waitFor();
    await detail(page, 2, 'fixture:2');
    await page.getByText(/新增.*筛选/).first().waitFor();
    assert.equal(await input.inputValue(), 'legacy');
    assert.equal(await row(page, 'new-star').count(), 0);
    await button(page, '先不了').waitFor();
    assert.equal(await calls(page, 'sync_github_stars'), 1);
    assert.equal(await calls(page, 'regenerate_library_card'), 0);
  });

  await run('28-sync-consecutive', async (page) => {
    await nav(page, '资料库');
    await detail(page, 1);
    const lists = await calls(page, 'list_library_view');
    await configure(page, { delayNext: 'get_library_detail' });
    await sync(page);
    await pending(page);
    await button(page, /^全部\s*4$/).waitFor();
    await detail(page, 1);
    await page.evaluate(() => {
      const f = window.__FSL_ACCEPTANCE__;
      f.items.splice(f.items.findIndex((i) => i.id === 'fixture:3'), 1);
      f.firstStamp = f.lastSync.createdAt;
      f.omitEvent = true;
    });
    await sync(page);
    await detail(page, 3);
    await page.getByText('正在准备同步收藏', { exact: true }).waitFor({ state: 'detached' });
    assert(await page.evaluate(() => window.__FSL_ACCEPTANCE__.firstStamp === window.__FSL_ACCEPTANCE__.lastSync.createdAt));
    await release(page);
    await detail(page, 3);
    assert.equal(await row(page, 'archived').count(), 0);
    assert.equal(await row(page, 'new-star').count(), 1);
    assert.equal(await calls(page, 'list_library_view'), lists + 2);
    await configure(page, { failNext: 'sync_github_stars' });
    await sync(page);
    await button(page, '查看通知和任务状态').click();
    await page.getByText(/同步没完成/).first().waitFor();
    assert.equal(await calls(page, 'list_library_view'), lists + 2);
    await detail(page, 3);
  });

  await run('29-sync-stale-reads', async (page) => {
    await nav(page, '资料库');
    await detail(page, 1);
    await configure(page, { delayNext: 'list_library_view' });
    await sync(page);
    await pending(page);
    await button(page, /^待 AI 整理\s*1$/).click();
    await heading(page, 'pending');
    await release(page);
    assert.equal(await row(page, 'new-star').count(), 0);
    await heading(page, 'pending');
    await nav(page, '今日');
    await detail(page, 2, 'fixture:sync');
    await page.getByRole('button', { name: /^待 AI 整理/ }).click();
    await heading(page, 'pending');
    await page.evaluate(() => {
      const f = window.__FSL_ACCEPTANCE__;
      const pending = f.items.find((item) => !item.hasCard);
      f.items.push({ ...pending, id: 'fixture:extra', fullName: 'fixture/extra' });
      f.failNext = 'get_today_view';
    });
    await sync(page);
    await page.getByText(/收藏已同步，列表刷新失败/).waitFor();
    await heading(page, 'pending');
    assert.equal(await row(page, 'extra').count(), 0);
    await button(page, '重试刷新').click();
    await row(page, 'extra').waitFor();
    await page.getByRole('button', { name: /^待 AI 整理\s*2/, pressed: true }).waitFor();
    await heading(page, 'pending');
    await page.getByText(/收藏已同步，列表刷新失败/).waitFor({ state: 'detached' });
    assert.equal(await calls(page, 'sync_github_stars'), 2);
  });

  await run('30-sync-scroll', async (page) => {
    await nav(page, '资料库');
    await row(page, 'paged-80').waitFor();
    await button(page, '加载更多').click();
    await row(page, 'paged-160').waitFor();
    await button(page, '加载更多').click();
    await row(page, 'paged-240').click();
    await heading(page, 'paged-240');
    // 顶栏提示改变了列表容器在窗口内的位置，锚点以实际滚动容器为准。
    const y = () => row(page, 'paged-240').evaluate((node) => {
      const list = node.closest('[data-repo-id]').parentElement;
      const offset = node.getBoundingClientRect().top - list.getBoundingClientRect().top;
      if (offset < 0 || offset >= list.clientHeight) throw new Error('选中项目移出了可见范围');
      return offset;
    });
    const before = await y();
    await page.keyboard.press('Meta+k');
    await page.getByRole('combobox').fill('>同步');
    await page.keyboard.press('Enter');
    await detail(page, 2, 'paged:240');
    await row(page, 'new-star').waitFor();
    assert(Math.abs((await y()) - before) <= 1, '保留翻页后的滚动锚点');
    assert.equal(await row(page, 'paged-240').count(), 1);
    await page.evaluate(() => {
      const f = window.__FSL_ACCEPTANCE__;
      f.items.splice(f.items.findIndex((i) => i.id === 'paged:240'), 1);
    });
    await sync(page);
    await heading(page, 'paged-241');
    assert.equal(await row(page, 'paged-240').count(), 0);
  });

  await run('31-sync-account', async (page) => {
    await nav(page, '资料库');
    await detail(page, 1);
    await page.getByRole('textbox', { name: '搜索资料库' }).fill('legacy');
    await heading(page, 'legacy');
    await configure(page, { pauseReturn: true, omitEvent: true });
    await sync(page);
    await page.waitForFunction(() => Boolean(window.__FSL_ACCEPTANCE__.finish));
    await button(page, '打开设置').click();
    await button(page, '断开连接').click();
    await page.locator('input[type=password]').fill('fixture-only');
    await button(page, '连接 GitHub').click();
    await page.getByText('@fixture-second', { exact: true }).first().waitFor();
    await nav(page, '资料库');
    await heading(page, 'second');
    const before = await calls(page, 'list_library_view');
    await page.evaluate(() => {
      const f = window.__FSL_ACCEPTANCE__;
      f.emit('task-progress', f.lastSync);
      f.finish();
    });
    await settle(page);
    await heading(page, 'second');
    assert.equal(await calls(page, 'list_library_view'), before, '旧账号的事件和命令返回均应丢弃');
    assert.equal(await page.getByRole('textbox', { name: '搜索资料库' }).inputValue(), '');
  });

  await run('32-sync-during-edit', async (page) => {
    await nav(page, '资料库');
    await detail(page, 1);
    await configure(page, { delayNext: 'get_library_detail' });
    await sync(page);
    await pending(page);
    await row(page, 'legacy').click();
    await detail(page, 2, 'fixture:2');
    await configure(page, { readmeVersion: 3 });
    await row(page, 'cover').click();
    await detail(page, 3);
    await release(page);
    await detail(page, 3);
    await button(page, /^全部\s*5$/).waitFor();

    await configure(page, { delayNext: 'get_library_detail' });
    await sync(page);
    await pending(page);
    await page.keyboard.press('t');
    await button(page, /^想试\s*1$/).waitFor();
    await release(page);
    await button(page, /^想试\s*1$/).waitFor();
    await detail(page, 4);
    await heading(page, 'cover');
  });

  await run('33-sync-bulk', async (page) => {
    await nav(page, '资料库');
    await detail(page, 1);
    await button(page, /^没看\s*4$/).click();
    await button(page, /^没看\s*4$/).waitFor();
    await detail(page, 1);
    const before = await calls(page, 'list_library_view');
    await sync(page);
    await detail(page, 2);
    await button(page, /^全部\s*255$/).waitFor();
    await row(page, 'new-star').waitFor();
    assert((await calls(page, 'list_library_view')) - before <= 2, '大批新增不能导致前台遍历全库');
    await heading(page, 'cover');
    await page.getByText(/当前项目已移到后面的页面/).waitFor();
    await button(page, '加载更多').click();
    await row(page, 'paged-239').waitFor();
    await button(page, '加载更多').click();
    await row(page, 'cover').waitFor();
    assert.equal(await row(page, 'cover').count(), 1);
    await heading(page, 'cover');
    await page.getByText(/当前项目已移到后面的页面/).waitFor({ state: 'detached' });
    await page.keyboard.press('t');
    await row(page, 'cover').waitFor({ state: 'detached' });
    await heading(page, 'new-star');
    assert.equal(await page.getByText(/当前项目已移到后面的页面/).count(), 0);
  });
}
