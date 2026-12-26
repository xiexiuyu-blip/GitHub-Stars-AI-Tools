import assert from 'node:assert/strict';
import { join } from 'node:path';
import { button } from './flow-helpers.mjs';

function populatedLibrary() {
  window.__FSL_ACCEPTANCE__.pagedLibrary = true;
}

async function checkNoticeNavigation(page, notice, width, height) {
  await notice.waitFor();
  const rail = page.getByRole('navigation', { name: '主导航' });
  if (width <= 900) {
    const toast = await notice.boundingBox();
    const nav = await rail.boundingBox();
    assert.ok(toast && nav && toast.y + toast.height <= nav.y,
      `${width}×${height} 新版提醒不应遮挡底部主导航`);
  }
  for (const label of ['收集', '发现', '设置']) {
    await button(rail, label).click({ trial: true });
  }
}

export async function runWindowsLayout({ run, nav, output }) {
  for (const [width, height] of [[1280, 820], [720, 560]]) {
    for (const scale of [1, 1.25, 1.5]) {
      const name = `win-01-${width}x${height}-${scale * 100}`;
      await run(name, async page => {
        const host = await page.evaluate(() => ({
          platform: navigator.platform, hint: navigator.userAgentData?.platform, scale: devicePixelRatio,
        }));
        assert.deepEqual(host, { platform: 'Win32', hint: 'Windows', scale }, '当前文档应是 Windows 浏览器夹具');
        const trigger = button(page, '打开命令面板');
        assert.equal(await trigger.getAttribute('aria-keyshortcuts'), 'Control+K');
        await trigger.getByText('Ctrl+K', { exact: true }).waitFor({ state: 'attached' });
        const notice = page.getByRole('complementary', { name: '新版提醒' });
        // 设备像素比不会压缩 CSS 视口。模拟缩放后的可用客户区，再恢复原截图尺寸。
        if (width === 720 && scale === 1.5) {
          for (const [w, h] of [[853, 547], [768, 560], [900, 560], [901, 560], [1200, 636]]) {
            await page.setViewportSize({ width: w, height: h });
            await checkNoticeNavigation(page, notice, w, h);
          }
          await page.setViewportSize({ width, height });
        }
        await checkNoticeNavigation(page, notice, width, height);
        await button(notice, '关闭本次提示').click();
        await notice.waitFor({ state: 'hidden' });
        await page.keyboard.press('Control+k');
        const dialog = page.getByRole('dialog', { name: '搜索与快捷操作' });
        const query = dialog.getByRole('combobox', { name: '搜索工具或输入快捷操作' });
        await query.waitFor();
        assert.equal(await query.evaluate(el => document.activeElement === el), true);
        assert.match(await query.getAttribute('placeholder'), /搜工具/);
        await query.fill('fixture');
        await dialog.getByRole('option', { name: /fixture\/cover/ }).waitFor();
        await page.screenshot({ path: join(output, name + '-search.png') });
        await page.keyboard.press('Escape');
        await dialog.waitFor({ state: 'hidden' });
        await nav(page, '资料库');
        const first = page.locator('[data-repo-id="paged:1"]');
        await first.waitFor();
        const initial = (await first.boundingBox()).y;
        const rows = page.locator('[data-repo-id^="paged:"]');
        const last = rows.last();
        await last.scrollIntoViewIfNeeded();
        assert.ok(await first.evaluate((el, start) => el.getBoundingClientRect().y < start, initial),
          '长列表滚动后首行位置应变化');
        await page.screenshot({ path: join(output, name + '-library.png') });
        await nav(page, '打开设置');
        const menu = page.getByRole('navigation', { name: '设置分类' });
        for (const label of ['GitHub 账号与同步','AI 接口与模型','额度与自动整理','备份、恢复与导出','MCP 与外部助手','外观与关于']) {
          const choice = button(menu, label);
          await choice.scrollIntoViewIfNeeded();
          assert.ok(await choice.evaluate(el => {
            const b = el.getBoundingClientRect();
            return el.contains(document.elementFromPoint(b.x+b.width/2, b.y+b.height/2));
          }), label+' 应可点击');
          assert.ok(await choice.getByText(label, { exact: true }).evaluate(el => el.scrollWidth <= el.clientWidth), label+' 不应被截断');
        }
        await button(menu, '外观与关于').click();
        await page.getByRole('heading', {name:'外观与通用'}).waitFor();
        await page.screenshot({ path: join(output, name + '-settings.png') });
        const update = page.getByRole('region', { name: '应用更新' });
        const auto = update.getByRole('checkbox', { name: '自动检查新版' });
        assert.ok(await auto.isChecked(), '关闭提醒不应关闭自动检查');
        assert.ok(await button(update, '稍后提醒').isEnabled());
        assert.ok(await button(update, '跳过此版本').isEnabled());
        assert.ok(await button(page, '在文件资源管理器中打开').isEnabled());
        await auto.uncheck();
        const checks = () => page.evaluate(() => window.__FSL_ACCEPTANCE__.calls
          .filter(c => c.command === 'macos_update_notice' && c.args.mode === 'check').length);
        assert.equal(await checks(), 1, '关闭浮层、打开设置都不应重新检查');
        await button(update, '检查新版').click();
        await update.getByRole('heading', { name: '新版本 2.2.2', exact: true }).waitFor();
        assert.equal(await checks(), 2, '关闭自动检查后仍能手查，且只查一次');
        await button(update, '前往下载').click();
        const opens = await page.evaluate(() => window.__FSL_ACCEPTANCE__.calls
          .filter(c => c.command === 'open_external_url').map(c => c.args.url));
        assert.deepEqual(opens, ['https://github.com/xiexiuyu-blip/GitHub-Stars-AI-Tools/releases/tag/v2.2.2']);
        await page.screenshot({ path: join(output, name + '-update.png') });
        return { width, height, deviceScaleFactor: scale, host, shortcut: 'Control+K',
          manualChecks: 1, openedRelease: opens[0], fixtureOnly: true };
      }, { desktopPlatform:'windows', viewport:{width,height}, deviceScaleFactor:scale, prepare:populatedLibrary });
    }
  }
}
