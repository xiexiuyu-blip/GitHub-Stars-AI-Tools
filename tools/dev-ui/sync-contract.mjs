/** Rust 序列化、TypeScript 和实际窗口入口共用同一份样本。 */
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { button, settle } from './flow-helpers.mjs';
import { calls, heading } from './library-helpers.mjs';

const wire = JSON.parse(readFileSync(new URL('./sync-wire.json', import.meta.url), 'utf8'));

export async function runSyncContract({ run, nav }) {
  await run('131-sync-wire', async (page) => {
    await nav(page, '资料库');
    await heading(page, 'cover');
    const reads = async () => (await calls(page, 'list_library_view')).length;
    const before = await reads();
    // 替身只更新数据。由本用例单独投递 Rust 样本，避免生产前端和替身同时拼错事件仍能通过。
    await page.evaluate((wire) => {
      const f = window.__FSL_ACCEPTANCE__;
      Object.assign(f, { omitEvent: true, pauseClassification: true, omitClassification: true, pauseReturn: true });
      const host = window.__TAURI_INTERNALS__;
      const invoke = host.invoke;
      host.invoke = async (command, args) => {
        const result = await invoke(command, args);
        return command === wire.command ? wire.summary : result;
      };
    }, wire);
    await button(page, '同步').click();
    await page.waitForFunction(() => Boolean(window.__FSL_ACCEPTANCE__.classify));
    assert.deepEqual(await calls(page, wire.command), [wire.args]);
    const emit = (event, payload) => page.evaluate(([event, payload]) => {
      window.__FSL_ACCEPTANCE__.emit(event, payload);
    }, [event, payload]);
    const commit = wire.progress.syncCommit;
    for (const wrong of [{ accountId: '2' }, { requestId: commit.requestId + 1 }]) {
      await emit(wire.progressEvent, { ...wire.progress, syncCommit: { ...commit, ...wrong } });
    }
    await settle(page);
    assert.equal(await reads(), before);
    await emit(wire.progressEvent, wire.progress);
    await page.getByTitle('fixture/new-star', { exact: true }).waitFor();
    assert.equal(await reads(), before + 1);
    await page.evaluate(() => window.__FSL_ACCEPTANCE__.classify());
    await page.waitForFunction(() => Boolean(window.__FSL_ACCEPTANCE__.finish));
    await emit(wire.scenarioEvent, commit);
    await page.getByText('详情版本 3 · fixture:1。', { exact: true }).waitFor();
    await emit(wire.progressEvent, wire.progress);
    await page.evaluate(() => window.__FSL_ACCEPTANCE__.finish());
    await button(page, '同步').waitFor();
    await settle(page);
    assert.equal(await reads(), before + 2);
    return { requestId: commit.requestId, accountId: commit.accountId, phaseReads: 2 };
  });

  await run('132-sync-legacy-summary', async (page) => {
    await nav(page, '资料库');
    await heading(page, 'cover');
    const before = (await calls(page, 'list_library_view')).length;
    await page.evaluate((wire) => {
      const f = window.__FSL_ACCEPTANCE__;
      f.omitEvent = true;
      const host = window.__TAURI_INTERNALS__;
      const invoke = host.invoke;
      const { accountId, scenariosChanged, ...legacy } = wire.summary;
      const replies = [{ ...wire.summary, accountId: '2' }, { ...legacy, accountLogin: 'other' }, legacy];
      host.invoke = async (command, args) => {
        const result = await invoke(command, args);
        return command === wire.command ? replies.shift() : result;
      };
    }, wire);
    for (const expected of [0, 0, 1]) {
      await button(page, '同步').click();
      await button(page, '同步').waitFor();
      await settle(page);
      assert.equal((await calls(page, 'list_library_view')).length, before + expected);
      assert.equal(await page.getByTitle('fixture/new-star', { exact: true }).count(), expected);
    }
    const ids = (await calls(page, wire.command)).map((args) => args.requestId);
    assert.deepEqual(ids, [1, 2, 3]);
    return { ids, accepted: '仅缺少 accountId 且登录名一致的旧摘要' };
  });
}
