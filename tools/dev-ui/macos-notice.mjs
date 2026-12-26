/** REL-02 正式浏览器旅程：使用生产页面，没有控制器、缓存或导航替身。 */
import assert from 'node:assert/strict';
import { foreground, isolated, painted, reopen, snapshot } from './macos-notice-host.mjs';

const DAY = 86_400_000, HOUR = DAY / 24;
const wide = { width: 1280, height: 820 }, narrow = { width: 720, height: 560 };
const button = (p, name) => p.getByRole('button', { name, exact: true });
const panel = p => p.getByRole('region', { name: '应用更新', exact: true });
const prompt = p => p.getByRole('complementary', { name: '新版提醒', exact: true });
const badge = p => button(p, '设置').getByLabel('有新版', { exact: true });
const auto = p => p.getByRole('checkbox', { name: '自动检查新版', exact: true });
const check = p => button(p, '检查新版');
const setTime = (p, at) => p.clock.setFixedTime(new Date(at));
const hostCheck = p => p.evaluate(() => window.__REL02_HOST__.calls.filter(c => c.args.mode === 'check'));
async function checks(p, n) {
  if (n) await p.waitForFunction(n => window.__REL02_HOST__.calls.filter(c => c.args.mode === 'check').length >= n, n);
  await painted(p);
  const calls = await hostCheck(p);
  assert.equal(calls.length, n, '当前页面的原生 check 次数');
  return calls;
}
async function openPanel(p) {
  await button(p, '打开设置').click();
  await button(p, '外观与关于').click();
  const title = p.getByRole('heading', { name: '应用更新', exact: true });
  await title.waitFor();
  await title.scrollIntoViewIfNeeded();
}
async function quiet(p) {
  await painted(p);
  assert.equal(await prompt(p).isVisible(), false, '不应出现被动轻提示');
  assert.equal(await button(p, '查看更新').isVisible(), false);
  assert.equal(await badge(p).isVisible(), false, '设置入口不应标记有新版');
}
async function offered(p, version = '2.2.0-fox.10') {
  await prompt(p).getByText(version, { exact: false }).waitFor();
  assert.equal(await prompt(p).count(), 1, '同一版本只弹一次');
  await badge(p).waitFor();
  assert.equal(await badge(p).count(), 1);
  for (const name of ['查看更新', '稍后提醒', '跳过此版本']) assert(await prompt(p).getByRole('button', { name, exact:true }).isVisible());
}
async function details(p, version = '2.2.0-fox.10') {
  const body = panel(p);
  await body.getByText('请通过原试用渠道获取新版', { exact: true }).waitFor();
  await body.getByText('改进资料预览，保留说明中的 示例。', { exact: false }).waitFor();
  assert.equal(await body.locator('strong', { hasText: '示例' }).count(), 1);
  assert.equal(await body.getByText('**').count(), 0);
  const text = await body.innerText();
  assert.match(text, /当前版本[：:\s]*2\.2\.0-fox\.9/);
  assert.match(text, /最近检查[：:\s]*\d/);
  assert(text.includes(version));
  assert(text.includes('2026-12-18'));
  assert.equal(await body.getByRole('link').count(), 0, '私发包没有下载链接');
  assert.equal(await p.getByRole('button', { name: /立即安装|下载更新|重启应用/ }).count(), 0);
}
async function current(p) {
  const status = panel(p).getByRole('status');
  await status.filter({ hasText: /本机|适配|适用|当前架构/ }).waitFor();
  const text = await status.innerText();
  assert.match(text, /没有|暂无|暂未|未发现|未找到|无可/);
  assert.doesNotMatch(text, /已是最新|全渠道最新|已经是最新/);
  assert.equal(await panel(p).getByText('请通过原试用渠道获取新版').count(), 0);
  await quiet(p);
}
async function tabTo(p, target) {
  // 不用 focus()。Tab 必须真的能抵达可见、没有被覆盖的控件。
  await target.waitFor();
  for (let i = 0; i < 100; i++) {
    if (await target.evaluate(el => el === document.activeElement)) {
      assert(await target.evaluate(el => {
        const b = el.getBoundingClientRect();
        return b.left >= 0 && b.right <= innerWidth + 1 &&
          el.contains(document.elementFromPoint(b.x + b.width/2, b.y + b.height/2));
      }), '键盘已聚焦，但按钮在屏幕外或被遮住');
      return;
    }
    await p.keyboard.press('Tab');
  }
  assert.fail('使用 Tab 无法到达目标控件');
}

export async function runMacosNotice({ run, nav, output }) {
  const test = (name, theme, size, fn) => isolated(run, output, name, theme, size, fn);

  await test('171-macos-notice-unconfigured', 'light', wide, async t => {
    const p = t.page;
    await openPanel(p);
    await p.waitForFunction(() => window.__REL02_HOST__.pending.length === 1);
    assert.equal(await p.getByText(/这个版本不会自动检查更新|由开发者重新安装/).count(), 0);
    assert(await check(p).isDisabled());
    await panel(p).getByText('正在读取更新设置…', { exact: true }).waitFor();
    await releaseOne(p);
    await p.getByText('暂未配置更新来源', { exact: false }).waitFor();
    assert(await auto(p).isDisabled());
    assert.equal(await auto(p).isChecked(), false);
    assert.match(await panel(p).innerText(), /当前版本[：:\s]*2\.2\.0-fox\.9/);
    assert.doesNotMatch(await panel(p).innerText(), /已是最新|已经是最新/);
    await quiet(p);
    await check(p).click();
    await panel(p).getByText('暂未配置更新来源', { exact:false }).waitFor();
    await foreground(p);
    assert((await p.evaluate(() => window.__REL02_HOST__.calls)).some(c => c.args.mode === 'config'));
    await checks(p, 0);
    await quiet(p);
    await snapshot(t, 'unconfigured');
  });

  await test('172-macos-notice-available-keyboard', 'dark', narrow, async t => {
    const p = t.page;
    await offered(p);
    await checks(p, 1);
    await snapshot(t, 'startup-prompt');
    await tabTo(p, button(p, '查看更新'));
    await p.keyboard.press('Enter');
    await details(p);
    assert.equal(await prompt(p).isVisible(), false);
    assert(await button(p, '外观与关于').isVisible(), '查看更新应回到原设置入口');
    await tabTo(p, check(p));
    await p.keyboard.press('Enter');
    await checks(p, 2);
    await details(p);
    await snapshot(t, 'keyboard-panel');
    const [first] = await hostCheck(p);
    await nav(p, '今日');
    await setTime(p, first.at + 2 * DAY);
    await foreground(p);
    await checks(p, 3);
    assert.equal(await prompt(p).isVisible(), false, '已查看的同版不重复弹出');
  });

  await test('173-macos-notice-cadence-opt-out', 'dark', wide, async t => {
    let p = t.page;
    await openPanel(p);
    await current(p);
    const [first] = await checks(p, 1);
    await setTime(p, first.at + DAY - 60_000);
    await foreground(p);
    await checks(p, 1);
    await setTime(p, first.at + DAY + 60_000);
    await foreground(p);
    await checks(p, 2);
    await current(p);
    assert(await auto(p).isChecked());
    await auto(p).uncheck();
    assert.equal(await auto(p).isChecked(), false);
    await setTime(p, first.at + 3 * DAY);
    p = await reopen(t);
    await openPanel(p);
    assert.equal(await auto(p).isChecked(), false, '关闭自动检查应跨重开保存');
    await foreground(p);
    await checks(p, 0);
    await check(p).click();
    await checks(p, 1);
    await current(p);
    assert.equal(await auto(p).isChecked(), false);
    await snapshot(t, 'manual-current-auto-off');
  });

  await test('174-macos-notice-later-reopen', 'light', narrow, async t => {
    let p = t.page;
    await offered(p);
    const [first] = await checks(p, 1);
    const clickedAt = first.at + 3 * HOUR;
    await setTime(p, clickedAt);
    await button(p, '稍后提醒').click();
    await quiet(p);
    await setTime(p, first.at + DAY - 60_000);
    p = await reopen(t);
    await openPanel(p);
    await details(p);
    const history = await panel(p).getByRole('status').innerText();
    assert.match(history, /上次检查记录，尚未重新核实/);
    assert.match(history, /已暂缓自动提醒/);
    await quiet(p);
    await checks(p, 0);
    await snapshot(t, 'history-before-manual');

    // 历史已过期，但从点击稍后起仍差一分钟，不能恢复提示或过期说明。
    await setTime(p, clickedAt + DAY - 60_000);
    p = await reopen(t);
    await openPanel(p);
    await quiet(p);
    await foreground(p);
    await quiet(p);
    await checks(p, 0);
    assert.equal(await panel(p).getByText('请通过原试用渠道获取新版').count(), 0);
    await check(p).click();
    await checks(p, 1);
    await details(p);
    await quiet(p);
    await snapshot(t, 'manual-during-snooze');
    await nav(p, '今日');
    // 也越过刚才那次手动检查的 24h，不能永久屏蔽该版。
    await setTime(p, clickedAt + 2 * DAY + 60_000);
    await foreground(p);
    await offered(p);
    await snapshot(t, 'snooze-expired');
  });

  await test('175-macos-notice-skip-next-version', 'light', wide, async t => {
    let p = t.page;
    await offered(p);
    const [first] = await checks(p, 1);
    await button(p, '跳过此版本').click();
    await quiet(p);
    await setTime(p, first.at + 2 * DAY);
    p = await reopen(t);
    await checks(p, 1);
    await quiet(p);
    await openPanel(p);
    await check(p).click();
    await checks(p, 2);
    await details(p);
    await quiet(p);
    await snapshot(t, 'manual-skipped-version');
    await nav(p, '今日');
    await p.evaluate(() => { window.__REL02_HOST__.release.version = '2.2.0-fox.11'; });
    await setTime(p, first.at + 4 * DAY);
    await foreground(p);
    await checks(p, 3);
    await offered(p, '2.2.0-fox.11');
    await snapshot(t, 'next-version-prompt');
    await button(p, '查看更新').click();
    await details(p, '2.2.0-fox.11');
  });

  await test('176-macos-notice-failure-dedupe', 'dark', wide, async t => {
    const p = t.page;
    // 启动 check 悬挂时实际切页、输入和同步。失败回执不应弹提示或抢走用户工作。
    await nav(p, '收集');
    await p.getByRole('textbox', { name: '粘贴内容' }).fill('合成验收草稿，不提交');
    await nav(p, '资料库');
    await p.getByTitle('fixture/cover', { exact:true }).waitFor();
    await button(p, '同步').click();
    await p.waitForFunction(() => window.__FSL_ACCEPTANCE__.lastSync?.status === 'succeeded');
    const [first] = await checks(p, 1);
    await setTime(p, first.at + 2 * DAY);
    await foreground(p);
    await checks(p, 1);
    await releaseOne(p);
    await quiet(p);
    assert.doesNotMatch(await p.locator('body').innerText(), /网络不可用|更新.*(?:失败|出错)|(?:无法|未能)检查.*新版/);
    await p.getByTitle('fixture/cover', { exact:true }).waitFor();
    await snapshot(t, 'quiet-offline');
    await openPanel(p);
    await p.evaluate(() => { window.__REL02_HOST__.error = '检查太频繁，请稍后再试。'; });
    await check(p).click();
    await checks(p, 2);
    // 手动回执仍未放行，再制造一次已到期的前台检查。禁用按钮与控制器合并请求均可。
    await setTime(p, first.at + 4 * DAY);
    await foreground(p);
    if (await check(p).isEnabled()) await check(p).click();
    await checks(p, 2);
    await releaseOne(p);
    await panel(p).getByRole('status').filter({ hasText: /频繁|稍后|失败|没能|未能/ }).waitFor();
    await snapshot(t, 'manual-error');
    await p.evaluate(() => { const h = window.__REL02_HOST__; h.hold = false; h.error = '检查超时，请稍后再试。'; });
    await check(p).click();
    await checks(p, 3);
    await panel(p).getByRole('status').filter({ hasText: /超时|稍后|失败|没能|未能/ }).waitFor();
    await p.evaluate(() => { window.__REL02_HOST__.error = null; });
    await check(p).click();
    await checks(p, 4);
    await details(p);
    await snapshot(t, 'retry-available');
  });

  await test('187-macos-notice-upgrade-opt-out', 'light', wide, async t => {
    let p = t.page;
    await openPanel(p);
    await current(p);
    assert.match(await panel(p).innerText(), /当前版本[：:\s]*2\.2\.0-fox\.1/);
    const [first] = await checks(p, 1);
    assert(await auto(p).isChecked());
    await auto(p).uncheck();
    await snapshot(t, 'disabled-before-upgrade');
    await setTime(p, first.at + 2 * DAY);
    p = await reopen(t);
    await openPanel(p);
    assert.equal(await auto(p).isChecked(), false);
    await checks(p, 0);

    p = await reopen(t, { upgraded:true });
    await openPanel(p);
    assert.match(await panel(p).innerText(), /当前版本[：:\s]*2\.2\.0-fox\.2/);
    const configs = () => p.evaluate(() => window.__REL02_HOST__.calls.filter(c => c.args.mode === 'config').length);
    const started = await configs();
    assert(started > 0);
    await foreground(p);
    await p.waitForFunction(n => window.__REL02_HOST__.calls.filter(c => c.args.mode === 'config').length > n, started);
    await snapshot(t, 'upgraded-after-focus');
    await checks(p, 0);
    assert.equal(await auto(p).isChecked(), false);
    await quiet(p);
    await check(p).click();
    await checks(p, 1);
    await current(p);
    assert.equal(await auto(p).isChecked(), false);
    await snapshot(t, 'upgraded-manual');
  });
  await test('193-macos-notice-choice-panel', 'light', wide, async t => {
    let p = t.page;
    const choice = name => button(panel(p), name);
    const skipped = async () => {
      await details(p);
      assert(await choice('已跳过此版本').isDisabled());
      assert(await choice('稍后提醒').isDisabled());
    };
    const actionable = async version => {
      await details(p, version);
      assert(await choice('稍后提醒').isEnabled());
      assert(await choice('跳过此版本').isEnabled());
    };
    await offered(p);
    await button(p, '查看更新').click();
    await details(p);
    await choice('稍后提醒').click();
    assert(await choice('稍后提醒').isDisabled(), '暂缓期间不能重复暂缓');
    assert.match(await panel(p).getByRole('status').innerText(), /暂缓.*24 小时/);
    await panel(p).getByText('安装前请先备份资料。', { exact: true }).waitFor();
    await snapshot(t, 'snoozed');
    await choice('跳过此版本').click();
    await skipped();
    await auto(p).uncheck();
    await check(p).click();
    await checks(p, 2);
    await skipped();
    p = await reopen(t);
    await openPanel(p);
    await skipped();
    await foreground(p);
    await checks(p, 0);
    await quiet(p);
    await snapshot(t, 'skipped-after-reopen');

    await p.evaluate(() => { window.__REL02_HOST__.release.version = '2.2.0-fox.11'; });
    await check(p).click();
    await checks(p, 1);
    await actionable('2.2.0-fox.11');
    await choice('跳过此版本').click();

    await p.evaluate(() => { window.__REL02_HOST__.info.sourceKey = 'fixture-other-macos'; });
    await check(p).click();
    await checks(p, 2);
    await actionable('2.2.0-fox.11');
    await choice('跳过此版本').click();

    await p.evaluate(() => { window.__REL02_HOST__.info.architecture = 'x86_64'; });
    await check(p).click();
    await checks(p, 3);
    await actionable('2.2.0-fox.11');
    await snapshot(t, 'choice-after-scope-change');
  });
}

async function releaseOne(p) {
  assert.equal(await p.evaluate(() => window.__REL02_HOST__.pending.length), 1, '只应有一笔在途原生检查');
  await p.evaluate(() => window.__REL02_HOST__.pending.shift()());
  await painted(p);
}
