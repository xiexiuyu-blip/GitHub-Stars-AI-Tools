/** REL-02 专用隔离宿主和取证。只给出原生裁决，不实现调度、提醒、跳过或版本比较。 */
import assert from 'node:assert/strict';
import { writeFile } from 'node:fs/promises';
import path from 'node:path';

// acceptance 将此函数序列化在公共夹具之后、应用启动之前执行。不能依赖模块作用域。
function prepare(name) {
  const id = name.split('-')[0];
  const api = window.__TAURI_INTERNALS__, raw = api.invoke;
  const info = {
    currentVersion: id !== '187' ? '2.2.0-fox.9' :
      new URLSearchParams(location.search).has('upgraded') ? '2.2.0-fox.2' : '2.2.0-fox.1',
    architecture: id === '173' ? 'x86_64' : 'aarch64',
    sourceKey: id === '171' ? null : 'fixture-friends-macos',
  };
  const host = window.__REL02_HOST__ = {
    release: { version: '2.2.0-fox.10', date: '2026-12-18', summary: '改进资料预览，保留说明中的 **示例**。' },
    status: ['173', '187'].includes(id) ? 'current' : 'available',
    error: id === '176' ? '网络不可用，请稍后再试。' : null, hold: ['176', '190', '191'].includes(id), pending: [],
    commands: [], calls: [], focuses: 0, info,
  };
  window.addEventListener('focus', event => { if (event.isTrusted) host.focuses++; });
  api.invoke = async (command, args = {}) => {
    host.commands.push(command);
    if (command === 'plugin:app|version') return info.currentVersion;
    if (command !== 'macos_update_notice') {
      if (/^plugin:(updater|process)\||download.*(?:update|install)|install.*update|relaunch|restart_app/.test(command)) {
        throw new Error('验收禁止安装器和进程操作。');
      }
      return raw(command, args);
    }
    const call = { args: structuredClone(args), installed: info.currentVersion, at: Date.now(), outcome: 'pending' };
    host.calls.push(call);
    if (Object.keys(args).length !== 1 || !['config', 'check'].includes(args.mode)) {
      call.outcome = 'invalid';
      throw new Error('提醒命令只接受检查模式。');
    }
    if (id === '171' && args.mode === 'config' && !host.configRead) {
      host.configRead = true;
      await new Promise(resolve => host.pending.push(resolve));
    }
    const status = !info.sourceKey ? 'unconfigured' : args.mode === 'config' ? 'configured' : host.status;
    const reply = { ...info, status, release: status === 'available' ? { ...host.release } : null };
    if (args.mode === 'check' && info.sourceKey) {
      const error = host.error;
      if (host.hold) await new Promise(resolve => host.pending.push(resolve));
      if (error) { call.outcome = 'rejected'; throw error; }
    }
    call.outcome = status;
    if (reply.release) call.version = reply.release.version;
    return reply;
  };
}

const documentAudit = page => page.evaluate(() => {
  const { calls, commands, focuses } = window.__REL02_HOST__;
  return { calls, commands, focuses };
});
export const painted = page => page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(() => done(true)))));

export async function foreground(page) {
  // Playwright 默认让后台标签也保持焦点。临时关闭该模拟，验证浏览器产生的真实 blur → focus。
  const ctx = page.context(), session = await ctx.newCDPSession(page);
  let other;
  try {
    await session.send('Emulation.setFocusEmulationEnabled', { enabled: false });
    await page.bringToFront();
    other = await ctx.newPage();
    await other.bringToFront();
    // 后台页面可能不再产生动画帧，仍须观察到真实失焦才能归焦。
    await page.waitForFunction(() => !document.hasFocus(), undefined, { polling: 50 });
    const before = await page.evaluate(() => window.__REL02_HOST__.focuses);
    await page.bringToFront();
    await page.waitForFunction(n => document.hasFocus() && window.__REL02_HOST__.focuses > n, before);
    await painted(page);
  } finally {
    await other?.close();
    await session.send('Emulation.setFocusEmulationEnabled', { enabled: true });
    await session.detach();
  }
}

export async function reopen(t, { upgraded = false } = {}) {
  // 关闭整个页面；新页面没有旧 JS 堆或 sessionStorage，只共享浏览器配置文件内的持久化数据。
  const old = t.page, ctx = old.context(), url = new URL(old.url());
  if (upgraded) url.searchParams.set('upgraded', '1');
  t.documents.push(await documentAudit(old));
  await old.close();
  t.page = await ctx.newPage();
  t.page.setDefaultTimeout(5000);
  t.page.on('pageerror', e => t.errors.push(e.message));
  await t.page.goto(url.href);
  await t.page.getByRole('heading', { name: /验收数据/ }).waitFor();
  return t.page;
}

export async function snapshot(t, label) {
  const filename = t.id + '-' + label + '.png';
  await t.page.screenshot({ path: path.join(t.output, filename), animations: 'disabled' });
  t.images.push(filename);
}

function receipts(docs, assets, browserDownloads) {
  const commands = docs.flatMap(d => d.commands);
  const count = rx => commands.filter(c => rx.test(c)).length;
  return {
    commands: Object.fromEntries([...new Set(commands)].map(c => [c, commands.filter(v => v === c).length])),
    noticeCalls: docs.flatMap(d => d.calls), documentCount: docs.length,
    foregroundEvents: docs.map(d => d.focuses), webRequests: assets,
    downloads: count(/download/i) + browserDownloads,
    installs: count(/install/i), restarts: count(/restart|relaunch/i),
    updater: count(/^plugin:updater\|/), externalOpens: count(/^plugin:(opener|shell)\|open|^open_external_url$/),
  };
}

export function isolated(run, output, name, colorScheme, viewport, test) {
  return run(name, async page => {
    const t = { id: name.split('-')[0], output, page, images: [], documents: [], errors: [] };
    const ctx = page.context(), origin = new URL(page.url()).origin, seen = new Set(), assets = [];
    let browserDownloads = 0, result;
    const watch = p => p.on('download', () => { browserDownloads++; });
    watch(page);
    ctx.on('page', watch);
    const request = req => {
      if (seen.has(req)) return;
      seen.add(req);
      const url = new URL(req.url()), kind = req.resourceType();
      if (!['https:', 'http:'].includes(url.protocol)) return;
      if (url.origin !== origin || ['xhr', 'fetch', 'eventsource'].includes(kind)) {
        // 只保留类别；不收集 URL 参数、请求头或第三方资源内容。公共 runner 已阻断外站。
        assets.push({ external: url.origin !== origin, kind, method: req.method(), package: /\.(?:dmg|pkg|zip|exe|msi)$/i.test(url.pathname) });
      }
    };
    ctx.on('request', request);
    for (const req of await page.requests()) request(req);
    try {
      assert.deepEqual(await page.evaluate(() => [innerWidth, innerHeight]), [viewport.width, viewport.height]);
      assert.equal(await page.locator('html').evaluate(el => getComputedStyle(el).colorScheme), colorScheme);
      await test(t);
      assert.deepEqual(t.errors, [], '重开页面不得有未处理异常');
    } catch (error) {
      if (!t.page.isClosed()) await snapshot(t, 'failure');
      throw error;
    } finally {
      if (!t.page.isClosed()) t.documents.push(await documentAudit(t.page));
      result = { ...receipts(t.documents, assets, browserDownloads), colorScheme, viewport, images: t.images, pageErrors: t.errors };
      await writeFile(path.join(output, t.id + '-audit.json'), JSON.stringify(result, null, 2));
      ctx.off('request', request);
      ctx.off('page', watch);
    }
    for (const entry of result.noticeCalls) {
      assert.deepEqual(Object.keys(entry.args), ['mode'], '不接受 URL、凭据、设备或业务参数');
      assert(['config','check'].includes(entry.args.mode));
    }
    for (const key of ['downloads','installs','restarts','updater','externalOpens']) assert.equal(result[key], 0, key);
    assert.deepEqual(assets.filter(a => a.package || ['fetch','xhr','eventsource'].includes(a.kind)), [], '提醒不能从页面请求清单或安装包');
    return result;
  }, { prepare, colorScheme, viewport, timezoneId: 'UTC', acceptDownloads: false, serviceWorkers: 'block' });
}
