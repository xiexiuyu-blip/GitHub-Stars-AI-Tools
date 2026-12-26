/** FLOW-01。每项都在全新的隔离上下文里操作，账号、清库和剪贴板全部由夹具提供。 */
import assert from 'node:assert/strict';
import { button, question, submit, configure, clipboard, settle, format, pendingRead, releaseRead, copyPack, blocked } from './flow-helpers.mjs';

const install = (page) => button(page, '复制「帮我装好并试用」给 AI 助手');
const heading = (page, name) => page.getByRole('heading', { name, exact: true }).waitFor();
const privateInput = 'A 的未提交题目，保留本机副本';
const saved = 'A 的历史任务';
const writes = (page) => page.evaluate(() => window.__FSL_ACCEPTANCE__.clipboardWrites);
const claim = (page) => button(page, '加入当前方案').click();
const selected = (page) => page.getByRole('button', { name: /^从交接单移除 / });
const programs = (page) => format(page, /程序用/);

export async function disconnect(page) {
  await button(page, '打开设置').click();
  await button(page, '断开连接').click();
  await page.locator('input[type=password]').waitFor();
}

export async function connect(page, same = false) {
  await configure(page, { reconnectSame: same });
  await page.locator('input[type=password]').fill('fixture-only');
  await button(page, '连接 GitHub').click();
  await page.getByText(same ? '@fixture-user' : '@fixture-second', { exact: true }).first().waitFor();
  await button(page, '断开连接').waitFor();
}

async function clearData(page) {
  await button(page, '打开设置').click();
  await button(page, '外观与关于').click();
  await button(page, '清空本机数据').click();
  await button(page, '确认清空').click();
  await page.waitForFunction(() => window.__FSL_ACCEPTANCE__.calls.some((c) => c.command === 'clear_local_database'));
  assert.equal(await page.evaluate(() => window.__FSL_ACCEPTANCE__.items.length), 0);
  await settle(page);
}

async function reopenCleanProcess(page) {
  await page.getByRole('heading',{name:'本机数据已清空',exact:true}).waitFor();
  assert.equal(await button(page,'开始设置').count(),0);
  assert.deepEqual(await page.evaluate(() => window.__FSL_ACCEPTANCE__.clear.effects),
    ['资料库','OpenAI 密钥','OpenAI 兼容服务密钥','Anthropic 密钥','检索服务密钥','本机设置','GitHub 令牌','清空进度记录']);
  await page.evaluate(() => window.__FSL_ACCEPTANCE__.newProcess());
  await page.reload();
  await button(page, '先逛逛工作台').click();
}

async function waitForSingle(page) {
  await configure(page, { delayNext: 'copy_item_for_codex' });
  await install(page).press('Enter');
  await pendingRead(page);
}

async function verifyUnchanged(page) {
  const before = await writes(page);
  const original = await clipboard(page);
  await releaseRead(page);
  assert.equal(await clipboard(page), original);
  assert.deepEqual(await writes(page), before, '旧单工具请求不能再次写入');
}

export async function runSessionChecks({ run, nav, find, copyButton }) {
  const json = async (page) => JSON.parse(await copyPack(page, copyButton));
  async function empty(page) {
    await question(page).waitFor();
    await settle(page);
    assert.equal(await question(page).inputValue(), '');
    assert.equal(await selected(page).count(), 0);
    assert.equal(await page.getByText('fixture/cover', { exact: true }).count(), 0);
    await blocked(page, copyButton);
  }
  async function checkSecond(page) {
    await nav(page, '找方案');
    await programs(page);
    const data = await json(page);
    assert.deepEqual(data.items.map((item) => item.repoId), ['second:1']);
    assert.deepEqual(data.task, { problem: '第二账号的工具', mode: 'use_tools' });
    assert.equal(JSON.stringify(data).includes(privateInput), false);
    return data.task;
  }

  await run('60-flow-account-unsubmitted-add', async (page) => {
    await nav(page, '找方案');
    await question(page).fill(privateInput);
    await disconnect(page);
    await connect(page);
    await nav(page, '资料库');
    await heading(page, 'second');
    await claim(page);
    return checkSecond(page);
  });

  await run('61-flow-account-saved-open', async (page) => {
    await find(page, saved);
    assert.equal(await button(page, '加入交接单 fixture/legacy').count(), 1);
    await programs(page);
    const first = await json(page);
    assert.equal(first.task.problem, saved);
    assert.deepEqual(first.items.map((item) => item.repoId), ['fixture:1']);
    await disconnect(page);
    await connect(page);
    const before = await page.evaluate(() => window.__FSL_ACCEPTANCE__.calls.length);
    await nav(page, '找方案');
    await empty(page);
    assert.equal(await page.evaluate((n) => window.__FSL_ACCEPTANCE__.calls.slice(n).some((c) => c.command === 'build_reference_pack_v2'), before), false);
  });

  await run('62-flow-disconnect-same-id', async (page) => {
    await find(page, saved);
    await disconnect(page);
    await nav(page, '找方案');
    await empty(page);
    await question(page).fill('离线输入');
    await button(page, '打开设置').click();
    await connect(page, true);
    await nav(page, '找方案');
    await empty(page);
  });

  await run('63-flow-expire-in-place', async (page) => {
    await find(page, saved);
    await configure(page, { delayPacks: true, expireSync: true });
    await programs(page);
    await page.waitForFunction(() => window.__FSL_ACCEPTANCE__.pendingPacks.length === 1);
    await button(page, '同步').click();
    await page.waitForFunction(() => window.__FSL_ACCEPTANCE__.calls.some((c) => c.command === 'sync_github_stars'));
    await settle(page);
    await page.evaluate(() => window.__FSL_ACCEPTANCE__.resolvePacks());
    await empty(page);
    await nav(page, '今日');
    await nav(page, '找方案');
    await empty(page);
  });

  await run('64-flow-clear-with-token-failure', async (page) => {
    await find(page, saved);
    await configure(page, { failNext: 'clear_github_token' });
    await clearData(page);
    await page.getByRole('alert').filter({hasText:'GitHub 令牌'}).waitFor();
    assert.equal(await page.evaluate(async () => (await window.__TAURI_INTERNALS__.invoke('get_github_auth_state')).hasToken),true);
    assert.equal(await button(page,'开始设置').count(),0);
    await button(page,'只重试未完成的步骤').click();
    await reopenCleanProcess(page);
    await nav(page, '找方案');
    await empty(page);
  });

  await run('65-flow-clear-offline', async (page) => {
    await disconnect(page);
    await nav(page, '找方案');
    await question(page).fill('离线私有题目');
    await clearData(page);
    await reopenCleanProcess(page);
    await nav(page, '找方案');
    await empty(page);
  });

  await run('66-flow-same-account', async (page) => {
    await find(page, saved);
    // B-42：疑似停更的 fixture/legacy 默认不自动预选，显式加入后再验证主备顺序与同步后保持不变。
    await button(page, '加入交接单 fixture/legacy').click();
    await button(page, '设为主参考').click();
    await programs(page);
    const initial = await json(page);
    assert.deepEqual(initial.items.map((item) => item.repoId), ['fixture:2', 'fixture:1']);
    for (const failNext of ['', 'sync_github_stars']) {
      await configure(page, { failNext });
      await button(page, '同步').click();
      await button(page, '同步').waitFor();
      await nav(page, '今日');
      await nav(page, '找方案');
      assert.deepEqual(await json(page), initial);
    }
  });

  await run('67-flow-late-search-today-add', async (page) => {
    await nav(page, '找方案');
    await configure(page, { delayNext: 'solve_v2' });
    await question(page).fill(privateInput);
    await submit(page);
    await pendingRead(page);
    await disconnect(page);
    await connect(page);
    await nav(page, '今日');
    await heading(page, 'second');
    await claim(page);
    await releaseRead(page);
    return checkSecond(page);
  });

  for (const [id, from] of [['68', '资料库'], ['69', '今日']]) {
    await run(`${id}-flow-single-after-navigation`, async (page) => {
      await find(page, '剪辑视频');
      await nav(page, from);
      await heading(page, 'cover');
      await install(page).click();
      await page.waitForFunction(() => window.__FSL_ACCEPTANCE__.clipboard === '工具 fixture:1');
      await waitForSingle(page);
      await nav(page, '找方案');
      const pack = await copyPack(page, copyButton);
      assert.match(pack, /剪辑视频/);
      await verifyUnchanged(page);
    });
  }

  await run('70-flow-single-after-account', async (page) => {
    await heading(page, 'cover');
    await waitForSingle(page);
    await disconnect(page);
    await connect(page);
    await nav(page, '资料库');
    await heading(page, 'second');
    await install(page).click();
    await page.waitForFunction(() => window.__FSL_ACCEPTANCE__.clipboard === '工具 second:1');
    await verifyUnchanged(page);
  });

  await run('71-flow-copy-instructions', async (page) => {
    await nav(page, '资料库');
    await heading(page, 'cover');
    await waitForSingle(page);
    await button(page, '复制怎么试').click();
    assert.match(await clipboard(page), /打开演示/);
    await verifyUnchanged(page);
  });

  await run('72-flow-copy-change-selection', async (page) => {
    await nav(page, '资料库');
    await heading(page, 'cover');
    await waitForSingle(page);
    await page.getByTitle('fixture/legacy', { exact: true }).click();
    await heading(page, 'legacy');
    await verifyUnchanged(page);
    await page.keyboard.press('c');
    await page.waitForFunction(() => window.__FSL_ACCEPTANCE__.clipboard === '工具 fixture:2');
  });

  await run('73-flow-newer-single', async (page) => {
    await heading(page, 'cover');
    await waitForSingle(page);
    await install(page).click();
    await page.waitForFunction(() => window.__FSL_ACCEPTANCE__.clipboard === '工具 fixture:1');
    await verifyUnchanged(page);
  });

  await run('74-flow-explicit-existing', async (page) => {
    await find(page, saved);
    await nav(page, '资料库');
    await heading(page, 'cover');
    await claim(page);
    await nav(page, '找方案');
    await configure(page, { defaults: ['fixture:3'] });
    await submit(page);
    await programs(page);
    // B-42：初始预选不含疑似停更的 fixture/legacy。
    assert.deepEqual((await json(page)).items.map((item) => item.repoId), ['fixture:1']);
  });

  await run('75-flow-single-summary', async (page) => {
    await find(page, '剪辑视频。不要上传原片。');
    await page.getByText('fixture/cover', { exact: true }).first().click();
    await install(page).click();
    await page.waitForFunction(() => window.__FSL_ACCEPTANCE__.clipboard === '工具 fixture:1 任务：剪辑视频。');
    assert.equal(await page.getByRole('dialog').getByText(/只带题目摘要/).count(), 1);
  });

  await run('76-flow-drawer-newer-pack', async (page) => {
    await find(page, saved);
    await page.getByText('fixture/cover', { exact: true }).first().click();
    await waitForSingle(page);
    await copyButton(page).press('Enter');
    await page.waitForFunction(() => window.__FSL_ACCEPTANCE__.clipboard.includes('A 的历史任务'));
    await verifyUnchanged(page);
  });

  await run('77-flow-narrow-return', async (page) => {
    await nav(page, '资料库');
    await page.getByTitle('fixture/cover', { exact: true }).click();
    await heading(page, 'cover');
    await waitForSingle(page);
    await button(page, '返回').click();
    await verifyUnchanged(page);
  }, { viewport: { width: 800, height: 820 } });

  // 同一 ID 断开再连也是新连接。旧请求只能结束自己的等待状态。
  for (const [id, same, gist] of [['78', false, false], ['79', true, false], ['80', false, true]]) {
    await run(`${id}-flow-stale-credential-${gist ? 'gist' : same ? 'same-id' : 'switch'}`, async (page) => {
      await button(page, '打开设置').click();
      await configure(page, { delayFailure: gist ? 'export_annotation_gist' : 'fetch_repository_readmes' });
      if (gist) await button(page, '备份、恢复与导出').click();
      await button(page, gist ? '备份我的标记' : '下载项目说明').click();
      await pendingRead(page);
      if (gist) await button(page, 'GitHub 账号与同步').click();
      await button(page, '断开连接').click();
      await connect(page, same);
      await nav(page, '找方案');
      const fresh = '刚连接后的任务，不能丢失';
      await question(page).fill(fresh);
      await releaseRead(page);
      const value = await question(page).inputValue();
      await button(page, '打开设置').click();
      await settle(page);
      const connected = await page.getByText(same ? '@fixture-user' : '@fixture-second', { exact: true }).first().isVisible();
      assert.deepEqual({ value, connected }, { value: fresh, connected: true });
      assert.equal(await page.getByText(/Token 无效或权限不足/).count(), 0);
      await nav(page, '找方案');
      assert.equal(await question(page).inputValue(), fresh);
      await blocked(page, copyButton);
    });
  }

  for (const expired of [true, false]) {
    await run(expired ? '81-flow-current-credential' : '82-flow-readme-network-failure', async (page) => {
      await button(page, '打开设置').click();
      await configure(page, {
        delayFailure: 'fetch_repository_readmes',
        failureMessage: expired ? 'Token 无效或权限不足（HTTP 401）' : '验收：网络暂不可用',
      });
      await button(page, '下载项目说明').click();
      await pendingRead(page);
      await find(page, saved);
      await releaseRead(page);
      if (expired) await empty(page);
      else assert.match(await copyPack(page, copyButton), /A 的历史任务/);
      await button(page, '打开设置').click();
      await button(page, expired ? '连接 GitHub' : '断开连接').waitFor();
    });
  }

  await run('83-flow-late-disconnect', async (page) => {
    await button(page, '打开设置').click();
    await configure(page, { delayFailure: 'fetch_repository_readmes' });
    await button(page, '下载项目说明').click();
    await pendingRead(page);
    await configure(page, { delayNext: 'clear_github_token' });
    await button(page, '断开连接').click();
    await page.waitForFunction(() => window.__FSL_ACCEPTANCE__.pendingReads.length === 2);
    // 当前连接先因 401 断开。新连接建立后，旧的「断开连接」才回执。
    await releaseRead(page);
    await connect(page);
    await nav(page, '找方案');
    await question(page).fill('新连接的任务');
    await releaseRead(page);
    assert.equal(await question(page).inputValue(), '新连接的任务');
    await button(page, '打开设置').click();
    await page.getByText('@fixture-second', { exact: true }).first().waitFor();
  });
}
