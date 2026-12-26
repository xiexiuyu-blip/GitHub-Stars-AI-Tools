import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdtemp, readFile, writeFile } from 'node:fs/promises';
import { join } from 'node:path';

const cases = [
  [177, 'unbound-before', 'reconcile'],
  [178, 'unbound-after-rename', 'blocked'],
  [179, 'first-reopen', 'reconcile'],
  [180, 'unstarred-reopen', 'reconcile'],
  [181, 'unstarred-kept-reopen', 'reconcile'],
  [182, 'imported-reopen', 'reconcile'],
  [183, 'external-restar-kept-true', 'detail'],
  [184, 'external-restar-kept-false', 'reconcile'],
  [185, 'cancelled-kept-true', 'star'],
  [186, 'cancelled-kept-false', 'star'],
];

async function databaseSamples(output) {
  let source = process.env.FSL_INBOX_REWORK_ROWS;
  if (!source) {
    source = join(await mkdtemp(join(output, 'sqlite-')), 'rows.json');
    execFileSync('tools/cards/run.sh', ['rust-test', 'browser_rows_for_inbox_rework'], {
      env: { ...process.env, FSL_INBOX_REWORK_ROWS: source }, stdio: 'inherit',
    });
  }
  const records = JSON.parse(await readFile(source, 'utf8'));
  const byName = new Map(records.map(r => [r.test, r]));
  assert.equal(byName.size, records.length, '原生列表样本重名');
  for (const [, name] of cases) {
    const sample = byName.get(name);
    assert.ok(sample, '缺少本轮数据库样本：' + name);
    assert.deepEqual(sample.page.items.find(r => r.id === sample.row.id), sample.row);
  }
  return byName;
}

function prepare(_name, {sample, sibling}) {
  if (sibling && new URLSearchParams(location.search).has('retained-sibling')) sample = sibling;
  const api = window.__TAURI_INTERNALS__, raw = api.invoke;
  window.__reviewCalls = [];
  api.invoke = async (command, args = {}) => {
    if (command === 'list_inbox') {
      return args.status === sample.bucket ? sample.page :
        {counts: sample.page.counts, items: [], totalCount: 0};
    }
    if (command === 'list_library_view' && sample.detail) {
      const page = await raw(command, args);
      return {...page, items: [sample.detail], totalCount: 1};
    }
    if (command === 'get_library_detail' && sample.detail && args.id === sample.detail.id) {
      window.__reviewCalls.push({command, args});
      return sample.detail;
    }
    if (command === 'star_inbox_repository' || command === 'reconcile_inbox_repository') {
      window.__reviewCalls.push({command, args});
      throw Error('隔离宿主已记录点击，未连接外部服务。');
    }
    return raw(command, args);
  };
}

export async function runInboxRecheck({run, nav, output}) {
  const samples = await databaseSamples(output);
  for (const [id, name, expected] of cases) {
    const sample = samples.get(name);
    await run(id + '-' + name, async page => {
      await nav(page, '收集');
      if (sample.bucket === 'imported') {
        await page.getByRole('group', {name:'收集箱筛选'})
          .getByRole('button', {name:'已入库 ' + sample.page.counts.imported, exact:true}).click();
      } else assert.equal(sample.bucket, 'pending');
      const row = page.locator('[data-inbox-item-id="' + sample.row.id + '"]');
      await row.waitFor();
      await row.scrollIntoViewIfNeeded();
      const button = label => row.getByRole('button', {name:label, exact:true});
      const star = button('在 GitHub 收藏'), check = button('补本机同步'), detail = button('查看资料库');
      const counts = {star:await star.count(), reconcile:await check.count(), detail:await detail.count()};
      if (id === 177) await row.locator('summary', { hasText: '核对详情' }).click();
      const message = await row.innerText();
      const before = await page.evaluate(() => window.__reviewCalls);
      const screenshot = id + '-' + name + '.png';
      await page.screenshot({path:join(output, screenshot)});
      if (counts.star || counts.reconcile || counts.detail) {
        await (counts.star ? star : counts.reconcile ? check : detail).click();
        await page.waitForFunction(n => window.__reviewCalls.length > n, before.length);
      }
      const calls = await page.evaluate(() => window.__reviewCalls);
      const evidence = {bucket:sample.bucket, row:sample.row, message, counts, before, calls, screenshot};
      await writeFile(join(output, id + '-ipc.json'), JSON.stringify(evidence, null, 2));
      assert.deepEqual(before, [], '展示不能自行执行仓库操作');
      assert.deepEqual(counts, {star:Number(expected === 'star'), reconcile:Number(expected === 'reconcile'),
        detail:Number(expected === 'detail' || id === 185)});
      if (expected === 'blocked') {
        assert.match(message, /核对/);
        assert.deepEqual(calls, []);
      } else if (expected === 'detail') {
        assert.equal(sample.detail.id, 'acct:42');
        assert.deepEqual(calls, [{command:'get_library_detail', args:{id:sample.detail.id}}]);
      } else {
        const command = expected === 'star' ? 'star_inbox_repository' : 'reconcile_inbox_repository';
        assert.deepEqual(calls, [{command, args:{request:{accountId:'1', itemId:sample.row.id}}}]);
        if (id === 177) assert.match(message, /GitHub ID 42/);
        if (id >= 179 && id <= 182) assert.match(message, /核对/);
        if (id === 184) assert.doesNotMatch(message, /GitHub 上未收藏/);
        if (id >= 185) assert.match(message, /GitHub 上未收藏/);
      }
      if (id === 184) {
        const sibling = samples.get('external-restar-retained-sibling');
        assert.equal(sibling.row.retainedLocally, true);
        assert.equal(sibling.row.repositoryId, null);
        const other = await page.context().newPage();
        try {
          const url = new URL(page.url());
          url.searchParams.set('retained-sibling', '1');
          await other.goto(url.href);
          await nav(other, '收集');
          const entry = other.locator('[data-inbox-item-id="' + sibling.row.id + '"]');
          const reconcile = entry.getByRole('button', {name:'补本机同步', exact:true});
          await reconcile.waitFor();
          assert.equal(await entry.getByRole('button', {name:'查看资料库', exact:true}).count(), 0);
          assert.equal(await entry.getByRole('button', {name:'在 GitHub 收藏', exact:true}).count(), 0);
          const screenshot = '184-retained-sibling.png';
          await other.screenshot({path:join(output, screenshot)});
          assert.deepEqual(await other.evaluate(() => window.__reviewCalls), []);
          await reconcile.click();
          await other.waitForFunction(() => window.__reviewCalls.length > 0);
          const calls = await other.evaluate(() => window.__reviewCalls);
          assert.deepEqual(calls, [{command:'reconcile_inbox_repository', args:{request:{accountId:'1',itemId:sibling.row.id}}}]);
          evidence.retainedSibling = {row:sibling.row, calls, screenshot};
        } finally { await other.close(); }
      }
      return evidence;
    }, {prepare, prepareData:{sample, sibling:id === 184 ? samples.get('external-restar-retained-sibling') : null}, viewport:{width:860,height:660}});
  }
}
