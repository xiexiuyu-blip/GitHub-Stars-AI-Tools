/** INBOX-01：点击的是全局提示和真正的主导航。闸门只冻结 IPC 回执，不代替页面操作。 */
import assert from 'node:assert/strict';
import { archive, held, hold, prepare, release, row, runInboxPagination } from './inbox-pagination.mjs';
import { button, settle } from './flow-helpers.mjs';
import { connect, disconnect } from './flow-session.mjs';

const undo = p => p.getByRole('status').getByRole('button', { name:'撤销', exact:true });
const write = (status, account = 1, id = '214') => [account, id, status];
const ready = [['214', 'ready']];
const archived = [['214', 'archived']];

async function snapshot(p) {
  return p.evaluate(() => {
    const { calls, commits, rows, account, fetches } = window.inboxTest;
    return {
      account, fetches,
      stored: rows.map(({id,status}) => [id,status]),
      ids: [...document.querySelectorAll('b[title^="分页项目-"]')].map(el => el.title.split('-')[1]),
      badges: [...document.querySelectorAll('button')].map(b => b.textContent.trim())
        .filter(s => /^(待处理|失败|已归档)\s*\d+$/.test(s)).map(s => Number(s.match(/\d+$/)[0])),
      writes: calls.filter(c => c.id).map(c => [c.account, c.id, c.status]),
      commits,
      reads: calls.filter(c => !c.id).map(c => [c.account, c.status, c.limit, c.offset]),
    };
  });
}

async function pageState(p, stored, ids, badges, writes, commits = writes) {
  const {reads, account, fetches, ...actual} = await snapshot(p);
  assert.deepEqual(actual, {stored, ids, badges, writes, commits}, JSON.stringify({account, reads, ...actual}));
  return {account, reads, fetches, ...actual};
}

async function leave(p, nav) {
  await nav(p, '今日');
  await p.getByRole('heading', {name:'收集', exact:true}).waitFor({state:'detached'});
}

async function actOnRow(p, label, ifOffered = false) {
  const target = row(p,214);
  const action = target.locator('xpath=../..').getByRole('button', {name:label, exact:true});
  if (ifOffered && (!await action.count() || !await action.isEnabled())) return;
  await target.hover();
  await action.click();
  await settle(p);
}

// B 的历史归档项在本次连接从未写过，而且仍有待读原文。区分普通首屏与只读对账。
async function checkSecondConnection(p, nav, writes) {
  const pending = [['214','pending']];
  const b = status => write(status,2);
  const read = [2,'pending',100,0];
  await disconnect(p);
  await connect(p);
  await nav(p,'收集');
  const restore = async () => {
    await p.getByText('已归档 1',{exact:true}).click();
    await row(p,214).waitFor();
    await actOnRow(p,'恢复');
    writes.push(b('pending'));
    await undo(p).waitFor();
    return pageState(p, pending, [], [1,0,0], writes);
  };
  assert.equal((await snapshot(p)).writes.filter(([account]) => account === 2).length, 0);
  const untouchedRestored = await restore();

  // 旧首屏含有可归档的 pending 行。先让撤销提交，再放行旧首屏，新回读仍扣住。
  const reenterWithOld = async () => {
    await leave(p,nav);
    await hold(p,'first',false,'obsolete');
    await nav(p,'收集');
    await held(p,'obsolete');
  };
  await reenterWithOld();
  await hold(p,'first',false,'current');
  await undo(p).click();
  writes.push(b('archived'));
  await held(p,'current');
  await release(p,'obsolete');
  await actOnRow(p,'归档',true);
  const obsolete = await snapshot(p);
  assert.deepEqual([obsolete.stored, obsolete.ids, obsolete.writes, obsolete.commits], [archived, [], writes, writes]);
  assert.equal(obsolete.fetches, untouchedRestored.fetches);
  await release(p,'current');
  await p.getByText('没有待处理的链接。',{exact:true}).waitFor();
  await pageState(p, archived, [], [0,0,1], writes);

  // 同账号同条目同状态，只有连接已换。确实点击仍在的旧提示，不能靠提示超时通过。
  const beforeReconnect = await restore();
  await disconnect(p);
  await connect(p);
  await nav(p,'收集');
  await row(p,214).waitFor();
  await settle(p);
  const beforeClick = await pageState(p, pending, ['214'], [1,0,0], writes);
  assert.equal(beforeClick.account, 2);
  assert.equal(beforeClick.fetches, beforeReconnect.fetches + 1, '普通首屏仍可启动原文读取');
  await undo(p).click();
  await settle(p);
  const sameAccount = await pageState(p, pending, ['214'], [1,0,0], writes);
  assert.deepEqual(sameAccount.reads, beforeClick.reads);

  // 首屏还在等时撤销回原始 pending。写已成功，自动补读也失败，手动重试只能读本地。
  await archive(p,214);
  writes.push(b('archived'));
  await undo(p).waitFor();
  await reenterWithOld();
  const beforeUndo = await snapshot(p);
  await hold(p,'first','late','firstFailure');
  await undo(p).click();
  writes.push(b('pending'));
  await held(p,'firstFailure');
  await hold(p,'first',true);
  await release(p,'firstFailure');
  const retryRead = button(p,'重试');
  await retryRead.waitFor();
  await release(p,'obsolete');
  await retryRead.waitFor();
  const failed = await snapshot(p);
  assert.deepEqual([failed.stored, failed.ids, failed.reads.slice(beforeUndo.reads.length), failed.commits],
    [pending, [], [read, read], writes]);
  await retryRead.click();
  await row(p,214).waitFor();
  await settle(p);
  const retried = await pageState(p, pending, ['214'], [1,0,0], writes);
  const retryIO = {reads:retried.reads.slice(failed.reads.length), fetches:retried.fetches-failed.fetches};
  assert.deepEqual(retryIO, {reads:[read], fetches:0}, '状态写入成功后的重试只能重读当前本地窗口');
  return {untouchedRestored, obsolete, beforeClick, sameAccount, failed, retried, retryIO};
}

export async function runInboxChecks({run, nav}) {
  await runInboxPagination({run, nav});

  await run('160-inbox-undo-after-navigation', async p => {
    const writes = [];
    const evidence = {};
    await nav(p,'收集');
    await row(p,214).waitFor();
    await pageState(p, ready, ['214'], [1,0,0], writes);

    // 正对照：在原页撤销、离开后先撤销再进来，都不能丢弃仍有效的操作。
    for (const mode of ['stay','away','returnedArchived']) {
      await archive(p,214);
      writes.push(write('archived'));
      await undo(p).waitFor();
      await pageState(p, archived, [], [0,0,1], writes);
      if (mode !== 'stay') await leave(p,nav);
      if (mode === 'returnedArchived') {
        await nav(p,'收集');
        await p.getByText('已归档 1',{exact:true}).click();
        await row(p,214).waitFor();
        await pageState(p, archived, ['214'], [0,0,1], writes);
        await hold(p,'first');
      }
      const before = (await snapshot(p)).reads.length;
      await undo(p).click();
      writes.push(write('ready'));
      await settle(p);
      if (mode === 'away') {
        const away = await snapshot(p);
        assert.deepEqual({reads:away.reads.slice(before), writes:away.writes, stored:away.stored},
          {reads:[], writes, stored:ready});
        await nav(p,'收集');
      }
      if (mode === 'returnedArchived') {
        // 不先等新查询：若失效的「恢复」仍可点，实际点击，捕获第三次错误写入。
        await actOnRow(p,'恢复',true);
        await pageState(p, ready, [], [1,0,0], writes);
        await release(p,'first');
        await p.getByText('还没有归档的链接。',{exact:true}).waitFor();
      } else {
        await row(p,214).waitFor();
      }
      const state = await pageState(p, ready, mode === 'returnedArchived' ? [] : ['214'], [1,0,0], writes);
      const afterUndo = state.reads.slice(before);
      assert.deepEqual(afterUndo, [[1, mode === 'returnedArchived' ? 'archived' : 'pending', 100, 0]]);
      evidence[mode] = {...state, afterUndo};
    }
    await p.getByText('待处理 1',{exact:true}).click();
    await row(p,214).waitFor();
    evidence.pending = await pageState(p, ready, ['214'], [1,0,0], writes);
    evidence.secondConnection = await checkSecondConnection(p,nav,writes);
    return evidence;
  }, {prepare});

  await run('161-inbox-return-pending-failures-and-account', async p => {
    const evidence = {};
    const writes = [write('archived')];
    await nav(p,'收集');
    await archive(p,214);
    await undo(p).waitFor();
    await leave(p,nav);
    await hold(p,'first',false,'old');
    await nav(p,'收集');
    await held(p,'old');
    const before = (await snapshot(p)).reads.length;
    await hold(p,'first',false,'fresh');
    await undo(p).click();
    writes.push(write('ready'));
    await settle(p);
    const frozen = await snapshot(p);
    assert.deepEqual(frozen.reads.slice(before), [[1,'pending',100,0]], JSON.stringify(frozen));
    await release(p,'fresh');
    await row(p,214).waitFor();
    await pageState(p, ready, ['214'], [1,0,0], writes);
    await release(p,'old');
    evidence.afterOld = await pageState(p, ready, ['214'], [1,0,0], writes);

    await archive(p,214);
    writes.push(write('archived'));
    await leave(p,nav);
    await nav(p,'收集');
    await p.getByText('已归档 1',{exact:true}).click();
    await row(p,214).waitFor();
    await hold(p,'write',true);
    await undo(p).click();
    const commits = [...writes];
    writes.push(write('ready'));
    const retryUndo = button(p,'重试撤销');
    await retryUndo.waitFor();
    evidence.writeFailed = await pageState(p, archived, ['214'], [0,0,1], writes, commits);
    await hold(p,'first',true);
    await retryUndo.click();
    writes.push(write('ready'));
    commits.push(write('ready'));
    const retryRead = button(p,'重试');
    await retryRead.waitFor();
    await actOnRow(p,'恢复',true);
    evidence.readFailed = await pageState(p, ready, [], [1,0,0], writes, commits);
    await retryRead.click();
    await p.getByText('还没有归档的链接。',{exact:true}).waitFor();
    evidence.readRetried = await pageState(p, ready, [], [1,0,0], writes, commits);
    assert.deepEqual(evidence.readRetried.reads.slice(evidence.readFailed.reads.length), [[1,'archived',100,0]]);

    // A 和 B 故意使用相同的行 ID；只比 ID 或只看是否显示成功都抓不到跨账号误写。
    await p.getByText('待处理 1',{exact:true}).click();
    await archive(p,214);
    writes.push(write('archived')); commits.push(write('archived'));
    await undo(p).waitFor();
    await disconnect(p);
    await connect(p);
    await nav(p,'收集');
    await row(p,314).waitFor();
    if (await undo(p).count()) await undo(p).click();
    await settle(p);
    evidence.accountB = await pageState(p, [['214','pending'],['314','ready']], ['214','314'], [2,0,0], writes, commits);

    // B 的写已提交但还没回执；A 的首屏不能被它阻塞，也不能凭它发起重读或出现新撤销。
    await hold(p,'write');
    await archive(p,314);
    await held(p,'write');
    writes.push(write('archived',2,'314')); commits.push(write('archived',2,'314'));
    await disconnect(p);
    await connect(p,true);
    await nav(p,'收集');
    await p.getByText('已归档 1',{exact:true}).click();
    await row(p,214).waitFor();
    const readsA = (await snapshot(p)).reads;
    await release(p,'write');
    evidence.oldReceipt = await pageState(p, archived, ['214'], [0,0,1], writes, commits);
    assert.deepEqual(evidence.oldReceipt.reads, readsA);
    assert.equal(await undo(p).count(), 0);
    return evidence;
  }, {prepare});
}
