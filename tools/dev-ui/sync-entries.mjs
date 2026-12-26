/** 直接点击应用按钮。凭据、下载、备份和本地读写都留在本页夹具。 */
import assert from 'node:assert/strict';
import { button, configure, settle } from './flow-helpers.mjs';
import { calls } from './library-helpers.mjs';

const sync = 'sync_github_stars';
const readmes = 'fetch_repository_readmes';
const runSettings = (page, title) => page.locator('section').filter({
  has: page.getByRole('heading', { name: title, exact: true }),
}).last();

// 在页面首次读取之前布置旧工作区数据，保留原有调用记录及延迟机制。
function legacyWorkspace(name) {
  const f = window.__FSL_ACCEPTANCE__;
  const host = window.__TAURI_INTERNALS__;
  const invoke = host.invoke;
  let welcome = name === '134-sync-welcome';
  f.reconnectSame = true;
  host.invoke = async (command, args) => {
    const result = await invoke(command, args);
    if (command === 'get_github_auth_state' && welcome) return { hasToken: false, user: null };
    if (command === 'get_app_settings' && welcome) { result.general.showWelcomeOnStartup = true; result.ai.enableAutoSummary = true; }
    if (command === 'save_github_token') welcome = false;
    if (command === 'import_repository_library_gist') return {createdRepositoryCount:2,updatedRepositoryCount:1,tagCount:1};
    if (command === 'get_dashboard_stats') return { totalRepos: 1, totalReadmes: 0, totalAiSummaries: 0 };
    if (command === 'list_repositories') {
      const item = { ...f.items[0], id: 'legacy:1', fullName: 'fixture/old', accountId: '1' };
      const other = { ...item, id: 'legacy:2', accountId: '2' };
      const newer = Array.from({ length: 80 }, (_, i) => ({
        ...item, id: 'recent:' + i, fullName: 'fixture/recent-' + i, description: '参考 fixture/old',
      }));
      const { accountId, keyword, exactFullName, offset, limit } = args.request;
      const candidates = [other, ...newer, ...(f.missingRetry ? [] : [item])];
      const matches = candidates.filter(row => row.accountId === accountId && (exactFullName
        ? row.fullName === keyword : row.fullName.includes(keyword) || row.description?.includes(keyword)));
      if (f.pauseRetry) await new Promise(resolve => { f.finishRetry = resolve; });
      return { ...result, items: matches.slice(offset, offset + limit), totalCount: matches.length };
    }
    if (command === 'get_repository_annotation') return { noteMarkdown: '', readingStatus: 'unread' };
    if (command === 'fetch_repository_readme') return { readme: { rawMarkdown: '本机替身' } };
    if (command === 'fetch_repository_readmes') {
      return { totalCount: 1, fetchedCount: 1, skippedCount: 0, missingCount: 0, failedCount: 0, failures: [] };
    }
    return result;
  };
}

export async function runSyncEntries({ run }) {
  await run('133-sync-settings-retry-backup', async (page) => {
    await button(page, '打开设置').click();
    await configure(page, { failNext: 'check_runtime_readiness' });
    await button(page, '开始检查').click();
    await page.getByText(/没能读出现在的状态/).waitFor();
    assert.equal((await calls(page, 'check_runtime_readiness')).length, 1);
    assert.equal((await calls(page, sync)).length, 0);

    await configure(page, { failNext: sync });
    await runSettings(page, '同步收藏').getByRole('button', { name: '重新同步', exact: true }).click();
    await button(page, '重试同步').click();
    await button(page, '同步').waitFor();
    await button(runSettings(page, '运行诊断'), '重新同步').click();
    await button(page, '同步').waitFor();
    const ids = (await calls(page, sync)).map((args) => args.requestId);
    assert.deepEqual(ids, [1, 2, 3]);

    await button(page, '备份、恢复与导出').click();
    await button(page, '现在备份').click();
    await page.getByText('已备份', { exact: true }).waitFor();
    assert.equal((await calls(page, 'create_backup_now')).length, 1);
    for (const key of ['get_backup_status', 'list_backups']) assert((await calls(page, key)).length >= 2);
    for (const key of ['request_restore_backup', 'export_annotation_gist', readmes]) assert.equal((await calls(page, key)).length, 0);
    assert.equal((await calls(page, sync)).length, 3);
    await page.getByPlaceholder('粘贴 Gist ID').fill('fixture-only');
    await button(page,'导入整个清单').click();
    await page.getByRole('main').getByText(/清单已导入：新增 2 个工具/).waitFor();
    assert.deepEqual(await calls(page,'import_repository_library_gist'),[{request:{gistId:'fixture-only'}}]);
    await button(page,'GitHub 账号与同步').click();
    await runSettings(page, '同步收藏').getByRole('button', { name: '重新同步', exact: true }).waitFor();
    const counts=await calls(page,'get_dashboard_stats');
    assert.ok(counts.length>=3 && counts.every(c=>c.request.accountId==='1'));
    for(const key of ['list_repositories','get_repository_annotation','generate_ai_tag_network',
      'batch_generate_repository_ai_documents','export_repository_library_gist']) assert.equal((await calls(page,key)).length,0);
    return { ids, localBackup: 1, settingsReads:counts.length };
  }, { prepare: legacyWorkspace });

  await run('134-sync-welcome', async (page) => {
    await button(page, '开始设置').click();
    await page.locator('input[type=password]').fill('fixture-only');
    await button(page, '验证并同步收藏').click();
    await button(page, '开始同步').waitFor();
    assert.equal((await calls(page, 'save_github_token')).length, 1);
    assert.equal((await calls(page, sync)).length, 0);
    await button(page, '开始同步').click();
    await page.getByRole('heading', { name: '一切就绪' }).waitFor();
    await page.waitForFunction(() => window.__FSL_ACCEPTANCE__.calls.some((c) => c.command === 'fetch_repository_readmes'));
    const order = await page.evaluate(() => window.__FSL_ACCEPTANCE__.calls.map((c) => c.command)
      .filter((key) => ['save_github_token', 'sync_github_stars', 'fetch_repository_readmes', 'batch_generate_repository_ai_documents'].includes(key)));
    assert.deepEqual(order, ['save_github_token', sync, readmes]);
    assert.equal((await calls(page, readmes))[0].request.onlyMissing, true);
    await button(page, '进入工作台').click();
    await button(page, '同步').waitFor();
    assert.equal((await calls(page, sync)).length, 1);
    return { order };
  }, { prepare: legacyWorkspace, welcome: true });

  await run('135-sync-single-readme-retry', async (page) => {
    await button(page, '同步').waitFor();
    assert.equal((await calls(page, 'get_repository_annotation')).length, 0);
    assert.equal((await calls(page, 'list_repositories')).length, 0);
    const failure = (taskId) => page.evaluate((taskId) => window.__FSL_ACCEPTANCE__.emit('task-progress', {
      taskId, taskType: 'readme', status: 'failed', stage: 'error', current: 0, total: 1,
      message: '隔离测试下载失败', repositoryName: 'fixture/old',
    }), taskId);
    await failure('readme-follow');
    await settle(page);
    assert.equal(await button(page, '重试当前项目说明').count(), 0);
    await failure('fetch-repository-readme');
    await button(page, '重试当前项目说明').click();
    await page.waitForFunction(() => window.__FSL_ACCEPTANCE__.calls.some(c => c.command === 'list_repositories'));
    const lookups = await calls(page,'list_repositories');
    assert.equal(lookups.length,1);
    assert.deepEqual(lookups[0].request.keyword,'fixture/old');
    assert.equal(lookups[0].request.accountId,'1');
    assert.equal(lookups[0].request.limit,80);
    assert.equal(lookups[0].request.offset, 0);
    assert.equal(lookups[0].request.exactFullName, true);
    await page.waitForFunction(() => window.__FSL_ACCEPTANCE__.calls.some(c => c.command === 'fetch_repository_readme'));
    const retry = await calls(page, 'fetch_repository_readme');
    assert.deepEqual(retry, [{ request: { repositoryId: 'legacy:1', accountId: '1' } }]);
    for (const key of [sync, readmes, 'generate_repository_ai_document']) assert.equal((await calls(page, key)).length, 0);

    // 另一个账号仍有同名项目，当前账号没有时不得改用相似项或跨账号下载。
    await configure(page, { missingRetry: true });
    await failure('fetch-repository-readme');
    await button(page, '重试当前项目说明').click();
    await page.getByText(/未找到对应项目/).first().waitFor();
    assert.equal((await calls(page, 'list_repositories')).length, 2);
    assert.deepEqual(await calls(page, 'fetch_repository_readme'), retry);

    // 查询尚未返回就切号，旧结果必须失效。
    await configure(page, { missingRetry: false, pauseRetry: true, reconnectSame: false });
    await button(page, '重试当前项目说明').click();
    await page.waitForFunction(() => Boolean(window.__FSL_ACCEPTANCE__.finishRetry));
    await button(page, '打开设置').click();
    await button(page, '断开连接').click();
    await page.locator('input[type=password]').fill('fixture-only');
    await button(page, '连接 GitHub').click();
    await page.getByText('@fixture-second', { exact: true }).first().waitFor();
    await page.evaluate(() => window.__FSL_ACCEPTANCE__.finishRetry());
    await settle(page);
    const requests = (await calls(page, 'list_repositories')).map(c => c.request);
    assert.deepEqual(requests, Array(3).fill(lookups[0].request));
    assert.deepEqual(await calls(page, 'fetch_repository_readme'), retry);
    return { retry, newerMatches: 80, requests, missingDownloads: 0, staleDownloads: 0 };
  }, { prepare: legacyWorkspace });
}
