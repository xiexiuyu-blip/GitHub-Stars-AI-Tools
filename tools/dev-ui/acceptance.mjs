import {updatesFive} from './updates-five.mjs';
import {serviceFive} from './service-five.mjs';
import {channelsFive} from './channels-five.mjs';
import {discoveryFive} from './discovery-five.mjs';
import {claimGroups,qualifierGroups} from './claim-groups.mjs';
import {runReadingFour} from './reading-four.mjs';
import {readingLayout} from './reading-layout.mjs';
import { runModelsThree } from './three-models.mjs';
import { runLibraryThree } from './three-library.mjs';
import { runBatchThree } from './batch-three.mjs';
import { runBatchTwoReview, runQueryReview } from './batch-two-review.mjs';
/** 可重复的浏览器旅程验收；测试已构建页面，所有数据和调用由隔离夹具提供。 */
import { createRequire } from 'node:module';
import { createServer } from 'node:http';
import { readFile, mkdir, writeFile } from 'node:fs/promises';
import path from 'node:path';
import assert from 'node:assert/strict';
import { installFixture } from './acceptance-fixture.js';
import { runTargetChecks } from './library-target.mjs';
import { runReceiptChecks } from './library-receipts.mjs';
import { runReadingChecks } from './library-reading.mjs';
import { runNavigationChecks } from './library-navigation.mjs';
import { runFlowChecks } from './flow.mjs';
import { runBatchTwo } from './batch-two.mjs';
import { runRework } from './local-rework.mjs';
import { runLocal } from './local-captures.mjs';
import { runMacTrial } from './mac-trial.mjs';
import { runDaily } from './daily.mjs';
import { runTrialInbox } from './trial-inbox.mjs';
import { runInboxStar } from './inbox-star.mjs';
import { runInboxChecks } from './inbox-navigation.mjs';
import { runItemProgress } from './item-progress.mjs';
import { runSyncReads } from './sync-reads.mjs';
import { runSyncEntries } from './sync-entries.mjs';
import { runSyncContract } from './sync-contract.mjs';
import { runSyncChecks } from './sync.mjs';
import { runNativeNotice } from './macos-notice-wire.mjs';
import { runMacosNotice } from './macos-notice.mjs';
import { runUpgrade } from './upgrade.mjs';
import { runClearChecks } from './clear-local.mjs';
import { runSessionChecks } from './flow-session.mjs';
import { runSpendChecks } from './spend-controls.mjs';
import { runRestoreChecks } from './restore-checks.mjs';
import { runWindowsLayout } from './windows-layout.mjs';

const args = process.argv.slice(2);
if (args.length && (args.length !== 1 || !['--reading-layers','--spend-review','--reading-truth','--interaction','--reading-handoffs','--b55','--reading-entry','--claim-qualifiers','--claim-groups','--reading-proof','--b5-update','--b5-service','--b5-channels','--b5','--b4','--b4-layout','--b3-nav','--b3-models','--b3-library','--b3','--b2-query','--b2-review','--b2','--rework','--local','--mac-trial','--reading','--daily', '--upgrade', '--sync-entries', '--sync-reads', '--item-progress', '--inbox', '--inbox-star', '--trial-inbox', '--macos-notice', '--macos-notice-wire', '--windows-layout','--clear','--spend'].includes(args[0]))) {
  throw new Error('用法：tools/cards/run.sh ui-test [--reading-layers|--spend-review|--reading-truth|--interaction|--reading-handoffs|--b55|--reading-entry|--claim-qualifiers|--claim-groups|--reading-proof|--b5-update|--b5-service|--b5-channels|--b5|--b4|--b4-layout|--b3-nav|--b3-models|--b3-library|--b3|--b2-query|--b2-review|--b2|--rework|--local|--mac-trial|--daily|--reading|--upgrade|--sync-entries|--sync-reads|--item-progress|--inbox|--inbox-star|--trial-inbox|--macos-notice|--macos-notice-wire|--windows-layout|--clear|--spend]');
}
const upgrade = args[0] === '--upgrade';
const require = createRequire(import.meta.url);
const { chromium } = require(process.env.FSL_PLAYWRIGHT_PATH || 'playwright');
const root = path.resolve(process.env.FSL_BUILD_DIR || 'apps/desktop/dist');
const output = path.resolve(process.env.FSL_ACCEPTANCE_OUT || '/tmp/fsl-acceptance');
await mkdir(output, { recursive: true });
const server = createServer(async (request, response) => {
  try {
    const requested = decodeURIComponent(new URL(request.url, 'http://localhost').pathname);
    const file = path.resolve(root, '.' + (requested === '/' ? '/index.html' : requested));
    if (!file.startsWith(root + path.sep)) { response.writeHead(403).end(); return; }
    const data = await readFile(file);
    const contentType = { '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css', '.woff2': 'font/woff2', '.svg': 'image/svg+xml' }[path.extname(file)] || 'application/octet-stream';
    response.writeHead(200, { 'Content-Type': contentType }); response.end(data);
  } catch { response.writeHead(404).end(); }
});
await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve));
const url = `http://127.0.0.1:${server.address().port}`;
let browser;
const results = [];
try {
  browser = await chromium.launch({ headless: process.env.FSL_BROWSER_HEADED !== '1', ...(process.env.FSL_BROWSER_CHANNEL ? { channel: process.env.FSL_BROWSER_CHANNEL } : {}) });
  const run = async (name, test, options = {}) => {
    const { prepare, prepareData, backend, welcome, desktopPlatform = 'macos', ...contextOptions } = options;
    const context = await browser.newContext({ viewport: { width: 1400, height: 900 }, ...contextOptions });
    if (backend) await context.exposeFunction('captureIPC',backend);
    const firstClick = name === '01-today-and-library';
    if (firstClick) {
      await context.tracing.start({ screenshots: true, snapshots: true });
      await context.addInitScript(() => {
        const frames = window.__firstClickFrames = [];
        let last = -100;
        function sample(at) {
          if (at - last > 50) {
            last = at;
            const target = document.querySelector('button[aria-label="资料库"]');
            const box = target?.getBoundingClientRect();
            frames.push({ at, focused: document.hasFocus(), visibility: document.visibilityState,
              activeTag: document.activeElement?.tagName, disabled: target?.disabled,
              bounds: box && [box.x, box.y, box.width, box.height],
              hit: box && target.contains(document.elementFromPoint(box.x + box.width/2, box.y + box.height/2)) });
            if (frames.length > 160) frames.shift();
          }
          requestAnimationFrame(sample);
        }
        requestAnimationFrame(sample);
      });
    }
    // 按固定顺序装入平台、IPC 与用例夹具，不继承执行机的用户环境。
    const id = JSON.stringify(name);
    const extra = prepareData === undefined ? '' : ',' + JSON.stringify(prepareData);
    const fixture = `(${installFixture})(${id},${JSON.stringify(desktopPlatform)});`;
    await context.addInitScript({ content: prepare ? fixture + `(${prepare})(${id}${extra});` : fixture });
    await context.route('**/*', (route) => route.request().url().startsWith(url + '/') ? route.continue() : route.abort());
    const page = await context.newPage();
    const errors = [];
    page.on('pageerror', (error) => errors.push(error.message));
    page.setDefaultTimeout(5000);
    let failure = false;
    try {
      await page.goto(url);
      if (welcome) await page.getByRole('button', { name: '开始设置' }).waitFor();
      else await page.getByRole('heading', { name: /验收数据/ }).waitFor();
      const evidence = await test(page);
      assert.deepEqual(errors, [], '未处理的页面异常');
      results.push({ name, passed: true, evidence });
    } catch (error) {
      failure = true;
      results.push({ name, passed: false, error: error.message, pageErrors: errors });
      await page.screenshot({ path: path.join(output, `${name}-failed.png`), fullPage: true }).catch(() => {});
      if (firstClick) {
        const frames = await page.evaluate(() => window.__firstClickFrames).catch(() => []);
        await writeFile(path.join(output, '01-actionability.json'), JSON.stringify(frames, null, 2));
      }
    } finally {
      if (firstClick) await context.tracing.stop(failure ? { path: path.join(output, '01-trace.zip') } : {}).catch(() => {});
      await context.close();
    }
    console.log(`${results.at(-1).passed ? 'PASS' : 'FAIL'} ${name}`);
  };
  const nav = (page, label) => page.getByRole('button', { name: label, exact: true }).first().click();
  const find = async (page, query = '制作封面') => {
    await nav(page, '找方案');
    await page.getByRole('textbox', { name: '你想解决什么' }).fill(query);
    await page.getByRole('button', { name: '找', exact: true }).click();
    await page.getByRole('button', { name: '复制交接单给 AI 助手', exact: true }).waitFor();
    await page.waitForFunction(() => window.__FSL_ACCEPTANCE__.calls.some((call) => call.command === 'build_reference_pack_v2'));
  };
  const copyButton = (page) => page.getByRole('button', { name: /^(复制交接单给 AI 助手|已复制)$/ });
  if(args[0]==='--reading-layers') await (await import('./reading-layers.mjs')).readingLayers({run,nav,find,output});
  else if(args[0]==='--spend-review') await (await import('./spend-review.mjs')).runSpendReview({run,nav,output});
  else if(args[0]==='--reading-truth') await (await import('./reading-truth.mjs')).runReadingTruth({run,nav,output});
  else if(args[0]==='--reading-handoffs') await (await import('./reading-handoffs.mjs')).runHandoffs({run,nav,output});
  else if(args[0]==='--interaction') await (await import('./interaction.mjs')).runInteraction({run,nav,output});
  else if (args[0] === '--clear') {
    await runClearChecks({run,nav,find,copyButton,output});
    await runSessionChecks({run:(name,...args) => /^(64|65)-flow-clear-/.test(name) && run(name,...args), nav,find,copyButton});
  } else if (args[0] === '--spend') {
    await runSpendChecks({run,nav,find,copyButton,output});
    await (await import('./spend-review.mjs')).runSpendReview({run,nav,output});
    await runRestoreChecks({run,nav});
  }
  else if (args[0] === '--windows-layout') {
    await runWindowsLayout({run,nav,output});
    await runBatchTwo({run,nav,output},true);
    await runBatchThree({run,nav,output},true);
    await runLibraryThree({run,nav,output},true);
    await runModelsThree({run,output},true);
    await readingLayout({run,output});
    await discoveryFive({run,nav,output},true);
    await channelsFive({run,nav,output},true);
  }
  else if(args[0]==='--b55') await runB55Checks({run,nav});
  else if(args[0]==='--b5-update') await updatesFive({run,nav,output});
  else if(args[0]==='--b5-service') await serviceFive({run,nav,output});
  else if(args[0]==='--b5-channels') await channelsFive({run,nav,output});
  else if(args[0]==='--b5') await discoveryFive({run,nav,output});
  else if(args[0]==='--b4-layout') await readingLayout({run,output});
  else if(args[0]==='--claim-qualifiers') await qualifierGroups({run,nav,output});
  else if(args[0]==='--claim-groups') await claimGroups({run,nav,output});
  else if(args[0]==='--reading-entry') await runReadingFour({run,nav,find,output,entryOnly:true});
  else if(args[0]==='--reading-proof') await runReadingFour({run,nav,find,output},true);
  else if(args[0]==='--b4') await runReadingFour({run,nav,find,output});
  else if (args[0] === '--b3-nav') {
    await runNavigationChecks({run,nav});
    await runMacTrial({run,nav,find,copyButton,output});
    await runBatchThree({run,nav,output});
  }
  else if (args[0] === '--b3-models') await runModelsThree({run,output});
  else if (args[0] === '--b3-library') await runLibraryThree({run,nav,output});
  else if (args[0] === '--b3') {
    await runBatchThree({run,nav,output});
    await runLibraryThree({run,nav,output});
    await runModelsThree({run,output});
  }
  else if (args[0] === '--b2-query') await runQueryReview({run,nav,output});
  else if (args[0] === '--b2-review') await runBatchTwoReview({run,nav,output});
  else if (args[0] === '--b2') {await runBatchTwo({run,nav,output});await runBatchTwoReview({run,nav,output});await runQueryReview({run,nav,output});}
  else if (args[0] === '--rework') await runRework({run,nav,output});
  else if (args[0] === '--local') await runLocal({run,nav,output});
  else if (args[0] === '--mac-trial') await runMacTrial({run,nav,find,copyButton,output});
  else if (args[0] === '--reading') await runReadingChecks({run,nav});
  else if (args[0] === '--daily') await runDaily({run,nav,find,copyButton,output});
  else if (args[0] === '--trial-inbox') await runTrialInbox({run,nav,output});
  else if (args[0] === '--inbox-star') await runInboxStar({run,nav,output});
  else if (args[0] === '--inbox') {
    await runInboxChecks({run,nav});
    await runInboxStar({run,nav,output});
  }
  else if (args[0] === '--macos-notice-wire') await runNativeNotice({run,output});
  else if (args[0] === '--macos-notice') await runMacosNotice({run,nav,output});
  else if (args[0] === '--item-progress') await runItemProgress({run, nav, output});
  else if (args[0] === '--sync-entries') await runSyncEntries({run});
  else if (args[0] === '--sync-reads') {
    for (let i = 1; i <= 5; i++) await runSyncReads({ run, nav }, `136-sync-reads-${i}`);
  } else {
    const suite = upgrade ? runUpgrade : runBaseline;
    await suite({ run, nav, find, copyButton });
  }
} finally {
  if (browser) await browser.close();
  await new Promise((resolve) => server.close(resolve));
  await writeFile(path.join(output, 'results.json'), JSON.stringify({ build: root, fixtureOnly: true, results }, null, 2));
}
console.log(JSON.stringify(results.map(({ name, passed, error }) => ({ name, passed, error })), null, 2));
process.exitCode = results.length > 0 && results.every((result) => result.passed) ? 0 : 1;

async function runBaseline({ run, nav, find, copyButton }) {
  await run('01-today-and-library', async (page) => {
    await nav(page, '资料库');
    await page.getByText('cover', { exact: true }).first().waitFor();
    await page.screenshot({ path: path.join(output, 'library.png'), fullPage: true });
    assert(await page.getByText('已归档', { exact: true }).count() > 0);
  });
  await run('02-redo-confirm-cancel', async (page) => {
    await nav(page, '资料库');
    await page.getByRole('button', { name: '不太准，让 AI 重写（会花一点钱）', exact: true }).click();
    await page.getByRole('button', { name: '确认，重新整理', exact: true }).waitFor();
    await page.getByRole('button', { name: '先不了', exact: true }).click();
    assert.equal(await page.evaluate(() => window.__FSL_ACCEPTANCE__.calls.filter((call) => call.command === 'regenerate_library_card').length), 0);
  });
  await run('03-plain-search-enter', async (page) => {
    await page.keyboard.press('Meta+k');
    await page.getByPlaceholder(/直接搜工具|搜工具；/).fill('封面工具');
    await page.keyboard.press('Enter');
    await page.getByRole('heading', { name: '资料库', exact: true }).waitFor();
    await page.waitForFunction(() => document.querySelector('input[aria-label="搜索资料库"]')?.value === '封面工具');
  });
  await run('04-palette-escape', async (page) => {
    await page.keyboard.press('Meta+k');
    const input = page.getByPlaceholder(/直接搜工具|搜工具；/);
    await input.waitFor(); await page.keyboard.press('Escape'); await input.waitFor({ state: 'hidden' });
  });
  await run('05-ai-settings-destination', async (page) => {
    await page.getByRole('button', { name: '去设置 AI', exact: true }).first().click();
    await page.getByText('AI 接口与模型', { exact: true }).first().waitFor();
    await page.getByRole('heading', { name: 'AI 接口与模型', exact: true }).waitFor();
  });
  await run('06-pack-updating-blocks-copy', async (page) => {
    await find(page);
    await copyButton(page).click();
    await page.evaluate(() => { window.__FSL_ACCEPTANCE__.delayPacks = true; });
    await page.locator('label').filter({ has: page.getByRole('radio', { name: /程序用/ }) }).click();
    await page.waitForFunction(() => window.__FSL_ACCEPTANCE__.pendingPacks.length > 0);
    assert.equal(await copyButton(page).isEnabled(), false, '更新时禁止复制旧稿');
    await page.evaluate(() => window.__FSL_ACCEPTANCE__.resolvePacks());
    await copyButton(page).click();
    const copied = await page.evaluate(() => window.__FSL_ACCEPTANCE__.clipboard);
    assert.deepEqual(JSON.parse(copied).task, { problem: '制作封面', mode: 'use_tools' });
  });
  await run('07-pack-failure-blocks-copy', async (page) => {
    await find(page); await copyButton(page).click();
    await page.evaluate(() => { window.__FSL_ACCEPTANCE__.failPacks = true; });
    await page.locator('label').filter({ has: page.getByRole('radio', { name: /程序用/ }) }).click();
    await page.getByText('验收：交接单生成失败', { exact: true }).waitFor();
    assert.equal(await copyButton(page).isEnabled(), false);
  });
  await run('08-return-keeps-selection', async (page) => {
    await page.keyboard.press('Meta+k');
    await page.getByPlaceholder(/直接搜工具|搜工具；/).fill('?制作封面');
    await page.keyboard.press('Enter');
    await page.getByRole('button', { name: '加入交接单 fixture/archived', exact: true }).click();
    await nav(page, '今日'); await nav(page, '找方案');
    await page.getByRole('button', { name: '从交接单移除 fixture/archived', exact: true }).waitFor();
    assert.equal(await page.evaluate(() => window.__FSL_ACCEPTANCE__.calls.filter((call) => call.command === 'solve_v2').length), 1);
  });
  await run('09-maintenance-in-solve', async (page) => {
    await find(page);
    assert(await page.getByText('已归档', { exact: true }).count() > 0);
    assert(await page.getByText('疑似停更', { exact: true }).count() > 0);
    await page.getByRole('heading', { name: '当前交接单', exact: true }).waitFor();
    await page.screenshot({ path: path.join(output, 'solve-maintenance.png'), fullPage: true });
  });
  await run('10-readme-refresh-open-detail', async (page) => {
    await nav(page, '资料库');
    await page.getByRole('tab', { name: /项目说明/ }).click();
    await page.getByText('README验收版本1', { exact: true }).waitFor();
    await page.evaluate(() => {
      const state = window.__FSL_ACCEPTANCE__; state.readmeVersion = 2;
      state.emit('task-progress', { taskId: 'fetch-readmes', taskType: 'readme', status: 'succeeded', stage: 'readme', current: 4, total: 4, message: '完成', createdAt: new Date().toISOString() });
    });
    await page.getByText('README验收版本2', { exact: true }).waitFor();
  });
  await run('11-narrow-solve', async (page) => {
    await find(page); await copyButton(page).click();
    assert.equal(await page.evaluate(() => document.documentElement.scrollWidth > window.innerWidth + 1), false, '页面不横向溢出');
    await page.getByText(/^已复制。/).waitFor();
    // 窄屏提示条会覆盖刚点过的复制位置；移开鼠标才恢复其正常消失计时。
    await page.mouse.move(10, 10);
    await page.getByText(/^已复制。/).waitFor({ state: 'hidden', timeout: 10000 });
    await page.screenshot({ path: path.join(output, 'solve-narrow.png'), fullPage: true });
  }, { viewport: { width: 720, height: 600 } });
  await run('12-dark-today', async (page) => {
    assert.equal(await page.evaluate(() => document.documentElement.classList.contains('dark')), true);
    await page.screenshot({ path: path.join(output, 'today-dark.png'), fullPage: true });
  }, { colorScheme: 'dark' });
  await run('13-palette-keyboard-and-focus', async (page) => {
    const opener = page.getByRole('button', { name: '打开命令面板', exact: true });
    await opener.focus(); await page.keyboard.press('Meta+k');
    const input = page.getByRole('combobox', { name: '搜索工具或输入快捷操作', exact: true });
    await input.fill('fixture/');
    await page.getByRole('listbox', { name: '工具搜索结果', exact: true }).getByRole('option', { name: /fixture\/cover(?!-)/ }).waitFor();
    await page.keyboard.press('ArrowDown'); await page.keyboard.press('ArrowDown');
    await page.keyboard.press('ArrowUp');
    assert.match(await page.getByRole('listbox', { name: '工具搜索结果', exact: true }).getByRole('option', { selected: true }).innerText(), /fixture\/cover/);
    await page.keyboard.press('Tab');
    assert.equal(await page.getByRole('button', { name: '关闭', exact: true }).evaluate((element) => element === document.activeElement), true);
    await page.keyboard.press('Tab');
    assert.equal(await input.evaluate((element) => element === document.activeElement), true);
    await page.keyboard.press('Escape');
    assert.equal(await opener.evaluate((element) => element === document.activeElement), true);
    await page.keyboard.press('Meta+k'); await input.fill('fixture/');
    await page.getByRole('listbox', { name: '工具搜索结果', exact: true }).getByRole('option', { name: /fixture\/cover(?!-)/ }).waitFor();
    await page.keyboard.press('ArrowDown'); await page.keyboard.press('ArrowDown'); await page.keyboard.press('Enter');
    await page.waitForFunction(() => document.querySelector('input[aria-label="搜索资料库"]')?.value === 'fixture/legacy');
  });
  await run('14-pack-race-uses-latest-selection', async (page) => {
    await find(page); await copyButton(page).click();
    await page.evaluate(() => { window.__FSL_ACCEPTANCE__.delayPacks = true; });
    await page.locator('label').filter({ has: page.getByRole('radio', { name: /程序用/ }) }).click();
    await page.waitForFunction(() => window.__FSL_ACCEPTANCE__.pendingPacks.length === 1);
    await page.getByRole('button', { name: '加入交接单 fixture/archived', exact: true }).click();
    await page.waitForFunction(() => window.__FSL_ACCEPTANCE__.pendingPacks.length === 2);
    await page.evaluate(() => { const pending = window.__FSL_ACCEPTANCE__.pendingPacks.pop(); pending.resolve(pending.output); });
    await copyButton(page).click();
    const copied = await page.evaluate(() => window.__FSL_ACCEPTANCE__.clipboard);
    // 疑似停更的 fixture/legacy 不再自动预选，仅默认预选 fixture/cover + 手动加入 fixture/archived 共 2 项
    assert.equal(JSON.parse(copied).items.length, 2);
    assert.deepEqual(JSON.parse(copied).items.map((item) => item.repoId), ['fixture:1', 'fixture:3']);
    await page.evaluate(() => window.__FSL_ACCEPTANCE__.resolvePacks());
    await copyButton(page).click();
    assert.equal(await page.evaluate(() => window.__FSL_ACCEPTANCE__.clipboard), copied, '旧请求不能盖掉当前勾选');
  });
  await run('15-new-question-with-same-tools', async (page) => {
    await find(page); await copyButton(page).click();
    await find(page, '制作第二张海报'); await copyButton(page).click();
    const copied = await page.evaluate(() => window.__FSL_ACCEPTANCE__.clipboard);
    assert(copied.includes('制作第二张海报')); assert(!copied.includes('制作封面'));
  });
  await run('16-palette-stale-response', async (page) => {
    await page.evaluate(() => { window.__FSL_ACCEPTANCE__.delaySearches = true; });
    await page.keyboard.press('Meta+k');
    const input = page.getByRole('combobox', { name: '搜索工具或输入快捷操作', exact: true });
    await input.fill('cover');
    await page.waitForFunction(() => window.__FSL_ACCEPTANCE__.pendingSearches.length === 1);
    await input.fill('legacy');
    await page.waitForFunction(() => window.__FSL_ACCEPTANCE__.pendingSearches.length === 2);
    await page.evaluate(() => { const pending = window.__FSL_ACCEPTANCE__.pendingSearches.pop(); pending.resolve(pending.output); });
    await page.getByRole('option', { name: /fixture\/legacy/ }).waitFor();
    await page.evaluate(() => { const pending = window.__FSL_ACCEPTANCE__.pendingSearches.pop(); pending.resolve(pending.output); });
    assert.equal(await page.getByRole('option', { name: /fixture\/cover/ }).count(), 0);
    await page.keyboard.press('ArrowDown'); await page.keyboard.press('Enter');
    await page.waitForFunction(() => document.querySelector('input[aria-label="搜索资料库"]')?.value === 'fixture/legacy');
  });
  await run('17-explicit-same-question-is-new-task', async (page) => {
    await page.keyboard.press('Meta+k');
    await page.getByRole('combobox', { name: '搜索工具或输入快捷操作', exact: true }).fill('?制作封面'); await page.keyboard.press('Enter');
    await page.getByRole('button', { name: '加入交接单 fixture/archived', exact: true }).click();
    await nav(page, '今日'); await page.keyboard.press('Meta+k');
    await page.getByRole('combobox', { name: '搜索工具或输入快捷操作', exact: true }).fill('?制作封面'); await page.keyboard.press('Enter');
    await page.getByRole('button', { name: '加入交接单 fixture/archived', exact: true }).waitFor();
    assert.equal(await page.evaluate(() => window.__FSL_ACCEPTANCE__.calls.filter((call) => call.command === 'solve_v2').length), 2);
  });
  await run('18-pack-retry', async (page) => {
    await page.evaluate(() => { window.__FSL_ACCEPTANCE__.failPacks = true; });
    await find(page);
    await page.getByText('验收：交接单生成失败', { exact: true }).waitFor();
    assert.equal(await copyButton(page).isEnabled(), false);
    await page.evaluate(() => { window.__FSL_ACCEPTANCE__.failPacks = false; });
    await page.getByRole('button', { name: /重试/ }).click();
    await copyButton(page).click();
    assert((await page.evaluate(() => window.__FSL_ACCEPTANCE__.clipboard)).includes('制作封面'));
  });
  await run('19-solve-pending-ai-settings', async (page) => {
    await find(page);
    await page.getByText('fixture/pending', { exact: true }).click();
    await page.getByRole('dialog').getByRole('button', { name: '去设置 AI', exact: true }).click();
    await page.getByRole('heading', { name: 'AI 接口与模型', exact: true }).waitFor();
  });
  await run('20-redo-confirmation-request', async (page) => {
    await nav(page, '资料库');
    await page.getByRole('button', { name: '不太准，让 AI 重写（会花一点钱）', exact: true }).click();
    await page.getByRole('button', { name: '确认，重新整理', exact: true }).click();
    await page.getByText('验收：还没配置 AI 服务', { exact: true }).waitFor();
    const calls = await page.evaluate(() => window.__FSL_ACCEPTANCE__.calls.filter((call) => call.command === 'regenerate_library_card'));
    assert.equal(calls.length, 1); assert.equal(calls[0].args.confirmed, true);
  });
  await run('21-discover-stale-search', async (page) => {
    await nav(page, '发现');
    await nav(page,'中文找工具');await nav(page,'纯关键词基础搜索');
    await page.evaluate(() => { window.__FSL_ACCEPTANCE__.delayDiscoverSearch = true; });
    const input = page.getByPlaceholder(/搜开源项目或关键词/);
    const searchBtn = page.getByRole('button', { name: '搜索', exact: true });
    await input.fill('alpha');
    await searchBtn.click();
    await page.waitForFunction(() => window.__FSL_ACCEPTANCE__.pendingDiscoverSearches.length === 1);
    await page.getByRole('button', { name: 'mcp server', exact: true }).click();
    await page.waitForFunction(() => window.__FSL_ACCEPTANCE__.pendingDiscoverSearches.length === 2);
    await page.evaluate(() => {
      const latest = window.__FSL_ACCEPTANCE__.pendingDiscoverSearches.pop();
      latest.resolve(latest.output);
    });
    await page.getByText('search-mcp server', { exact: true }).waitFor();
    await page.evaluate(() => {
      const stale = window.__FSL_ACCEPTANCE__.pendingDiscoverSearches.pop();
      stale.resolve(stale.output);
    });
    await page.waitForTimeout(30);
    assert.equal(await page.getByText('search-mcp server', { exact: true }).count(), 1);
    assert.equal(await page.getByText('search-alpha', { exact: true }).count(), 0);
  });
  await run('22-discover-feed-switch-no-stale', async (page) => {
    await nav(page, '发现');
    await page.getByText('daily-star', { exact: true }).waitFor();
    await page.evaluate(() => { window.__FSL_ACCEPTANCE__.delayDiscoverFeed = true; });
    await page.getByRole('button', { name: '本周热门', exact: true }).click();
    await page.getByText('正在读取「本周热门」…').waitFor();
    assert.equal(await page.getByText('daily-star', { exact: true }).count(), 0);
    await page.evaluate(() => {
      const pending = window.__FSL_ACCEPTANCE__.pendingDiscoverFeeds.pop();
      pending.resolve(pending.output);
    });
    await page.getByText('weekly-star', { exact: true }).waitFor();
  });
  await run('23-library-load-more-after-insert', async (page) => {
    await page.evaluate(() => { window.__FSL_ACCEPTANCE__.pagedLibrary = true; });
    await nav(page, '资料库');
    await page.getByText('paged-1', { exact: true }).first().waitFor();
    const loadMoreBtn = page.getByRole('button', { name: '加载更多', exact: true });
    await loadMoreBtn.waitFor();
    await loadMoreBtn.click();
    await page.getByText('paged-159', { exact: true }).first().waitFor();
    await loadMoreBtn.waitFor();
    await loadMoreBtn.click();
    await page.getByText('paged-239', { exact: true }).first().waitFor();
    await loadMoreBtn.waitFor();
    await loadMoreBtn.click();
    await page.getByText('paged-250', { exact: true }).first().waitFor();
    assert.equal(await loadMoreBtn.count(), 0);
  });
  await run('24-capture-post-fallback-and-sources', async (page) => {
    const post = 'https://x.com/fixture/status/42';
    const another = 'https://x.com/fixture/status/43';
    const keep = 'https://github.com/fixture/skills/blob/main/cover/SKILL.md';
    const skip = 'https://github.com/fixture/skills/blob/main/other/SKILL.md';
    await nav(page, '收集');
    const input = page.getByRole('textbox', { name: '粘贴内容' });
    await input.fill(post);
    await page.getByRole('button', { name: '加入收集箱（1）', exact: true }).click();
    await page.getByRole('button', { name: '补贴正文', exact: true }).click();
    const dialog = page.getByRole('dialog', { name: '原文与候选' });
    await dialog.getByRole('textbox', { name: '正文', exact: true }).fill(`封面和其他工具\n${keep}\n${skip}`);
    await dialog.getByRole('button', { name: '保存正文', exact: true }).click();
    const choose = dialog.getByRole('checkbox', { name: /main\/cover\/SKILL.md/ });
    await choose.check();
    assert.equal(await dialog.getByRole('checkbox', { name: /main\/other\/SKILL.md/ }).isChecked(), false);
    await dialog.getByRole('button', { name: '确认所选', exact: true }).click();
    await dialog.getByText('新收 1 条，记录了 1 个出处。').waitFor();
    assert.equal(await dialog.getByRole('checkbox', { name: /main\/cover\/SKILL.md/ }).count(), 0);
    await dialog.locator('[aria-label="已关联"]').waitFor();
    await page.screenshot({ path: path.join(output, 'capture-post-candidates.png'), fullPage: true });
    await dialog.getByRole('button', { name: '关闭', exact: true }).click();
    await page.getByText('出处 1 条', { exact: true }).waitFor();
    assert.equal(await page.getByText(skip, { exact: true }).count(), 0);

    await input.fill(`${another}\n另一条原帖也推荐了同一个 Skill\n${keep}`);
    await page.getByRole('button', { name: '保存正文', exact: true }).click();
    assert.equal(await dialog.getByRole('link', { name: '打开原链接' }).getAttribute('href'), another);
    await dialog.getByText('已在收集箱', { exact: true }).waitFor();
    await choose.check();
    await dialog.getByRole('button', { name: '确认所选', exact: true }).click();
    await dialog.getByText('已为现有条目新增 1 个出处。').waitFor();
    await dialog.getByRole('button', { name: '关闭', exact: true }).click();
    await page.getByText('出处 2 条', { exact: true }).click();
    assert.equal(await page.getByText(keep, { exact: true }).count(), 1);
    await page.getByRole('button', { name: post, exact: true }).click();
    await dialog.getByText(/封面和其他工具/).waitFor();
  }, { viewport: { width: 720, height: 600 } });
  await run('25-capture-plain-text', async (page) => {
    await nav(page, '收集');
    const text = '这个工作流可以留到下次试。\n第二段保留原文。';
    await page.getByRole('textbox', { name: '粘贴内容' }).fill(text);
    await page.getByRole('button', { name: '保存正文', exact: true }).click();
    const dialog = page.getByRole('dialog', { name: '原文与候选' });
    await dialog.getByText('这段正文没有可提取的链接。').waitFor();
    await dialog.getByRole('button', { name: '关闭', exact: true }).click();
    await nav(page, '今日');
    await nav(page, '收集');
    await page.getByRole('button', { name: '查看原文', exact: true }).click();
    assert.equal(await dialog.getByText('这个工作流可以留到下次试。 第二段保留原文。', { exact: true }).textContent(), text);
  });
  await runSpendChecks({run,nav,find,copyButton,output});
  await (await import('./spend-review.mjs')).runSpendReview({run,nav,output});
  await runRestoreChecks({run,nav});
  await runClearChecks({run,nav,find,copyButton,output});
  await runMacosNotice({run,nav,output});
  await runUpgrade({ run, nav, find, copyButton });
  await runSyncChecks({ run, nav });
  await runSyncContract({ run, nav });
  await runSyncEntries({ run });
  await runSyncReads({ run, nav });
  await runItemProgress({run,nav,output});
  await runInboxChecks({run,nav});
  await runInboxStar({run,nav,output});
  await runTrialInbox({run,nav,output});
  await runDaily({run,nav,find,copyButton,output});
  await runMacTrial({run,nav,find,copyButton,output});
  await runLocal({run,nav,output});
  await runRework({run,nav,output});
  await runBatchTwo({run,nav,output});
  await runBatchTwoReview({run,nav,output});
  await runQueryReview({run,nav,output});
  await runBatchThree({run,nav,output});
  await runLibraryThree({run,nav,output});
  await runModelsThree({run,output});
  await runReadingFour({run,nav,find,output});
  await readingLayout({run,output});
  await discoveryFive({run,nav,output});
  await channelsFive({run,nav,output});
  await serviceFive({run,nav,output});
  await updatesFive({run,nav,output});
  await runReadingFour({run,nav,find,output},true);
  await claimGroups({run,nav,output});
  await qualifierGroups({run,nav,output});
  await runNavigationChecks({ run, nav });
  await runTargetChecks({ run, nav });
  await runReadingChecks({ run, nav });
  await runReceiptChecks({ run, nav, find });
  await runFlowChecks({ run, nav, find, copyButton });
  await runB55Checks({ run, nav });
  await (await import('./interaction.mjs')).runInteraction({run,nav,output});
  await (await import('./reading-truth.mjs')).runReadingTruth({run,nav,output});
  await (await import('./reading-handoffs.mjs')).runHandoffs({run,nav,output});
  await (await import('./reading-layers.mjs')).readingLayers({run,nav,find,output});
}

async function runB55Checks({ run, nav }) {
  await run('446-readme-relative-links', async (page) => {
    await nav(page, '资料库');
    await page.getByRole('tab', { name: /项目说明/ }).click();
    await page.evaluate(() => {
      const state = window.__FSL_ACCEPTANCE__;
      state.readmeSourcePath = 'README.md';
      state.readmeMarkdown = [
        '# 相对链接回归',
        '',
        '[安装说明](docs/install.md)',
        '',
        '[跳到详情](#details-anchor)',
        '',
        '[危险脚本](javascript:alert(1))',
        '',
        '## details-anchor',
        '',
        '> [!NOTE]',
        '> 注意事项正文。',
      ].join('\n');
      state.emit('task-progress', { taskId: 'fetch-readmes', taskType: 'readme', status: 'succeeded', stage: 'readme', current: 4, total: 4, message: '完成', createdAt: new Date().toISOString() });
    });
    const install = page.getByRole('link', { name: '安装说明', exact: true });
    await install.waitFor();
    assert.equal(await install.getAttribute('href'), 'https://github.com/fixture/cover/blob/HEAD/docs/install.md');
    const anchor = page.getByRole('link', { name: '跳到详情', exact: true });
    assert.equal(await anchor.getAttribute('href'), '#details-anchor');
    assert.equal(await page.getByRole('link', { name: '危险脚本', exact: true }).count(), 0);
    assert.equal(await page.locator('.readme-rendered span').filter({ hasText: /^危险脚本$/ }).count(), 1);
    assert.equal(await page.locator('.readme-rendered blockquote[data-alert="NOTE"] .reader-alert-badge').textContent(), '注意');
    const quote = await page.locator('.readme-rendered blockquote').innerText();
    assert.ok(!quote.includes('[!NOTE]') && quote.includes('注意事项正文。'), quote);
    await page.evaluate(() => {
      const state = window.__FSL_ACCEPTANCE__;
      state.readmeSourcePath = 'docs/README.md';
      state.readmeMarkdown = '# 子目录说明\n\n[同级指南](./guide.md)\n\n[上级日志](../CHANGELOG.md)\n';
      state.emit('task-progress', { taskId: 'fetch-readmes', taskType: 'readme', status: 'succeeded', stage: 'readme', current: 4, total: 4, message: '完成', createdAt: new Date().toISOString() });
    });
    const guide = page.getByRole('link', { name: '同级指南', exact: true });
    await guide.waitFor();
    assert.equal(await guide.getAttribute('href'), 'https://github.com/fixture/cover/blob/HEAD/docs/guide.md');
    assert.equal(await page.getByRole('link', { name: '上级日志', exact: true }).getAttribute('href'), 'https://github.com/fixture/cover/blob/HEAD/CHANGELOG.md');
  });
  await run('447-large-font-narrow-layout', async (page) => {
    const selectSize = async (label, scale) => {
      await nav(page, '设置');
      await nav(page, '外观与关于');
      await nav(page, label);
      await page.waitForFunction(expected => getComputedStyle(document.documentElement)
        .getPropertyValue('--reading-scale').trim() === expected, scale);
    };
    const measure = async () => {
      await nav(page, '资料库');
      const row = page.locator('[data-repo-id="fixture:1"]:visible');
      const tab = page.getByRole('tab', { name: /项目说明/ }).first();
      await row.or(tab).first().waitFor();
      if (await row.isVisible()) await row.click();
      await tab.click();
      const paragraph = page.locator('.readme-rendered p').first();
      await paragraph.waitFor();
      const size = el => el.evaluate(node => parseFloat(getComputedStyle(node).fontSize));
      return {
        text: await size(paragraph),
        title: await size(page.getByRole('heading', {name:'cover', exact:true}).first()),
      };
    };
    const normal = await measure();
    await selectSize('小', '0.92');
    const small = await measure();
    await selectSize('大', '1.15');
    const large = await measure();
    await page.locator('.readme-rendered p').first().scrollIntoViewIfNeeded();
    await page.screenshot({ path: path.join(output, '447-large-font-narrow-layout.png') });
    for (const key of ['text', 'title']) {
      assert.ok(small[key] < normal[key] && normal[key] < large[key], JSON.stringify({key, small, normal, large}));
    }
    for (const label of ['今日', '资料库', '找方案', '收集', '发现']) {
      await nav(page, label);
      const overflow = await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth);
      assert.ok(overflow <= 1, `${label} 在大字号+720×560下横向溢出 ${overflow}px`);
    }
    const labelWidth = await page.locator('.app-search-label').evaluate((el) => el.getBoundingClientRect().width);
    assert.ok(labelWidth >= 42, `窄窗搜索文字宽度不足: ${labelWidth}`);
    return { small, normal, large, labelWidth };
  }, { viewport: { width: 720, height: 560 } });
}
