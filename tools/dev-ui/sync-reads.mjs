/** ARCH-02 对照。记录旧页读取，不把旧开销写成必须保留的行为。 */
import assert from 'node:assert/strict';
import { button, settle } from './flow-helpers.mjs';

function sample() {
  const f = window.__FSL_ACCEPTANCE__;
  const host = window.__TAURI_INTERNALS__;
  const invoke = host.invoke;
  const item = f.items[0];
  f.items.splice(0, f.items.length, ...Array.from({ length: 5001 }, (_, n) => ({
    ...item, accountId: '1', id: 'fixture:' + n, fullName: 'fixture/item-' + n,
    htmlUrl: 'https://example.invalid/' + n,
  })));
  f.reads = [];
  host.invoke = async (command, args) => {
    const result = await invoke(command, args);
    if (command === 'get_today_view') result.weekNew = result.weekNew.slice(0, 60);
    if (command === 'list_repositories') {
      const { offset, limit, accountId } = args.request;
      const items = f.items.slice(offset, offset + limit);
      f.reads.push({ command, accountId, offset, limit, rows: items.length });
      return { items, totalCount: f.items.length, offset, limit };
    }
    if (command === 'list_library_view') {
      const { offset, limit } = args.filters;
      f.reads.push({ command, offset, limit, rows: result.items.length, total: result.totalCount });
    }
    if (command === 'get_repository_annotation') return { noteMarkdown: '', readingStatus: 'unread' };
    return result;
  };

  // 以页面自身时钟记录首次命中可点击行的绘制帧，避开驱动器轮询开销。
  function measure(phase, selector, start) {
    f.firstRowMs = null;
    function check() {
      const row = document.querySelector(selector);
      if (row) {
        const box = row.getBoundingClientRect();
        const at = document.elementFromPoint(box.left + box.width / 2, box.top + box.height / 2);
        if (box.width && box.height && row.contains(at)) {
          f.phase = phase;
          f.firstRowMs = Math.round(performance.now() - start);
          return;
        }
      }
      requestAnimationFrame(check);
    }
    requestAnimationFrame(check);
  }
  measure('startup', '[data-repo-id="fixture:0"]', 0);
  document.addEventListener('click', (event) => {
    const label = event.target.closest('button')?.textContent.trim();
    if (label?.endsWith('资料库')) measure('library', 'b[title="fixture/item-0"]', performance.now());
    if (label === '同步') measure('synced', 'b[title="fixture/new-star"]', performance.now());
  }, true);
}

async function snapshot(page, phase) {
  await page.waitForFunction((phase) => window.__FSL_ACCEPTANCE__.phase === phase, phase);
  await settle(page);
  return page.evaluate(() => {
    const f = window.__FSL_ACCEPTANCE__;
    const calls = {};
    for (const { command } of f.calls.splice(0)) {
      if (!command.startsWith('plugin:')) calls[command] = (calls[command] ?? 0) + 1;
    }
    return { n: f.items.length, firstRowMs: f.firstRowMs, calls, requests: f.reads.splice(0) };
  });
}

export async function runSyncReads({ run, nav }, name = '136-sync-reads') {
  await run(name, async (page) => {
    const startup = await snapshot(page, 'startup');
    await nav(page, '资料库');
    await page.getByTitle('fixture/item-0', { exact: true }).waitFor();
    const library = await snapshot(page, 'library');
    await button(page, '同步').click();
    await page.getByTitle('fixture/new-star', { exact: true }).waitFor();
    await button(page, '同步').waitFor();
    const synced = await snapshot(page, 'synced');
    assert.deepEqual([startup.n, library.n, synced.n], [5001, 5001, 5002]);
    assert.equal(synced.calls.sync_github_stars, 1);
    assert.equal(synced.calls.list_library_view, 1);
    const refresh = synced.requests.find((r) => r.command === 'list_library_view');
    assert(refresh.rows > 0 && refresh.rows <= 160 && refresh.total === 5002);
    for (const stage of [startup, library, synced]) {
      const legacy = stage.requests.filter(r => r.command === 'list_repositories');
      stage.legacy = { calls: stage.calls.list_repositories ?? 0, rows: legacy.reduce((n,r)=>n+r.rows,0) };
    }
    assert.deepEqual([startup.legacy, library.legacy, synced.legacy],
      Array.from({length:3}, () => ({calls:0, rows:0})));
    // 今日封面和同步后的当前详情仍需按项目读取 README。
    assert.deepEqual([startup.calls.get_repository_detail, synced.calls.get_repository_detail], [3, 1]);
    for (const stage of [startup, synced]) {
      for (const key of ['get_repository_annotation','list_repository_languages',
        'get_repository_filter_counts','list_github_recommendation_candidates','list_tags',
        'batch_generate_repository_ai_documents','generate_ai_tag_network']) {
        assert.equal(stage.calls[key] ?? 0, 0, key);
      }
    }
    return { startup, library, synced };
  }, { prepare: sample });
}
