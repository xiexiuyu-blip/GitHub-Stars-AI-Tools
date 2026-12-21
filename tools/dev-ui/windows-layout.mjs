import assert from 'node:assert/strict';
import { join } from 'node:path';
import { button } from './flow-helpers.mjs';

function populatedLibrary() {
  window.__FSL_ACCEPTANCE__.pagedLibrary = true;
}

export async function runWindowsLayout({ run, nav, output }) {
  for (const [width, height] of [[1280, 820], [720, 560]]) {
    for (const scale of [1, 1.25, 1.5]) {
      const name = `win-01-${width}x${height}-${scale * 100}`;
      await run(name, async page => {
        assert.equal(await page.evaluate(() => devicePixelRatio), scale);
        await page.keyboard.press('Control+k');
        const query = page.getByPlaceholder(/搜工具/);
        await query.waitFor();
        await query.fill('fixture');
        await page.screenshot({ path: join(output, name + '-search.png') });
        await page.keyboard.press('Escape');
        await query.waitFor({ state: 'hidden' });
        await nav(page, '资料库');
        const first = page.locator('[data-repo-id="paged:1"]');
        await first.waitFor();
        const initial = (await first.boundingBox()).y;
        const rows = page.locator('[data-repo-id^="paged:"]');
        const last = rows.last();
        await last.scrollIntoViewIfNeeded();
        assert.ok(await first.evaluate((el, start) => el.getBoundingClientRect().y < start, initial),
          '长列表滚动后首行位置应变化');
        await nav(page, '打开设置');
        const menu = page.getByRole('navigation', { name: '设置分类' });
        for (const label of ['账号与同步','AI 设置','自动整理','备份与导出','外部连接','外观与关于']) {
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
        return { width, height, deviceScaleFactor: scale, platform: 'Windows 浏览器夹具，不代表真机 DPI' };
      }, { desktopPlatform:'windows', viewport:{width,height}, deviceScaleFactor:scale, prepare:populatedLibrary });
    }
  }
}
