import assert from 'node:assert/strict';
import { join } from 'node:path';
import { button, settle } from './flow-helpers.mjs';

const sizes = [{ width: 720, height: 560 }, { width: 1280, height: 820 }];
const labels = ['GitHub 账号与同步', 'AI 接口与模型', '额度与自动整理', '备份、恢复与导出', 'MCP 与外部助手', '外观与关于'];
const box = locator => locator.evaluate(el => {
  const { x, y, right, bottom, width, height } = el.getBoundingClientRect();
  return { x, y, width, height, hit: x >= 0 && y >= 0 && right <= innerWidth && bottom <= innerHeight &&
    el.contains(document.elementFromPoint(x + width / 2, y + height / 2)) };
});
const photo = (page, output, name) => page.screenshot({ path: join(output, name + '.png') });

function prepare() {
  const host = window.__TAURI_INTERNALS__, raw = host.invoke;
  host.invoke = async (cmd, args) => {
    if (cmd === 'get_library_detail' && args.id === 'fixture:2' && window.failDetail) {
      window.failDetail = false;
      throw Error('模拟本机读取失败');
    }
    return raw(cmd, args);
  };
}

export async function dailyViewport({ run, nav, output }) {
  for (const [i, viewport] of sizes.entries()) {
    const options = { viewport, prepare }, width = viewport.width;
    await run(236+i+'-settings-labels', async p => {
      const rail = p.getByRole('navigation', { name: '主导航' });
      assert.ok((await box(button(rail, '设置'))).hit);
      await button(rail, '设置').click();
      const menu = p.getByRole('navigation', { name: '设置分类' });
      await button(menu, labels[0]).waitFor();
      await p.evaluate(() => document.fonts.ready);
      const clipped = [];
      for (const label of labels) {
        await p.keyboard.press('Tab');
        const choice = button(menu, label);
        assert.ok(await choice.evaluate(el => el === document.activeElement), 'Tab 顺序：'+label);
        assert.ok((await box(choice)).hit, label+' 焦点必须可见');
        if (await choice.getByText(label, { exact: true }).evaluate(el => el.scrollWidth > el.clientWidth))
          clipped.push(label);
      }
      await photo(p, output, 'settings-'+width);
      await p.keyboard.press('Enter');
      await p.getByRole('heading', {name:'外观与通用'}).waitFor();
      assert.deepEqual(clipped, [], '分类名称不能靠悬停才读全');
    }, options);

    await run(238+i+'-settings-return-to-top', async p => {
      await nav(p, '打开设置'); await nav(p, '外观与关于');
      const jump = button(p, '先去备份');
      await jump.scrollIntoViewIfNeeded();
      await jump.press('Enter');
      const action = button(p, '现在备份');
      await action.waitFor(); await settle(p);
      const position = await box(action);
      await photo(p, output, 'backup-'+width);
      assert.equal(await button(p,'备份、恢复与导出').getAttribute('aria-current'), 'page');
      assert.ok(position.hit, '跳转后应直接看见本机备份入口：'+JSON.stringify(position));
      assert.ok(await p.evaluate(() => document.querySelector('.settings-page')?.contains(document.activeElement)),
        '卸载原按钮后焦点必须留在新设置页');
      return position;
    }, options);

    await run(240+i+'-detail-back-and-retry', async p => {
      await nav(p, '资料库');
      const row = p.locator('[data-repo-id="fixture:2"]');
      await row.waitFor();
      const back = button(p,'返回');
      let opening, returnedFocus;
      if (width === 720) {
        const firstRow = p.locator('[data-repo-id="fixture:1"]');
        await firstRow.click();
        await p.getByRole('heading',{name:'cover',exact:true}).waitFor();
        opening = await box(back);
        await photo(p, output, 'detail-open-'+width);
        await back.press('Enter'); await firstRow.waitFor(); await settle(p);
        returnedFocus = await firstRow.evaluate(el => el.parentElement.contains(document.activeElement));
      }
      await p.evaluate(() => { window.failDetail = true; });
      await row.click();
      await p.getByText('模拟本机读取失败', {exact:true}).waitFor();
      const errorExit = width === 720 ? (await back.count() > 0 && (await box(back)).hit) : (await box(row)).hit;
      await photo(p, output, 'detail-error-'+width);
      await button(p, '重试').click();
      const heading = p.getByRole('heading',{name:'legacy',exact:true});
      await heading.waitFor();
      if (width === 720) {
        const first = await box(back);
        const lower = p.getByRole('tab', {name:'社区'});
        await lower.scrollIntoViewIfNeeded(); await settle(p);
        const after = await box(back);
        await photo(p, output, 'detail-read-'+width);
        assert.ok(first.hit && after.hit, '阅读前后均无需滚动寻找返回：'+JSON.stringify({first,after}));
        assert.deepEqual({ firstVisible:opening.hit, returnedFocus, errorExit },
          {firstVisible:true, returnedFocus:true, errorExit:true}, '首次打开、返回焦点及读取失败的出口');
        await back.press('Enter'); await row.waitFor();
      } else {
        assert.ok(errorExit && (await box(row)).hit, '宽窗阅读和失败时保留可操作列表');
        assert.equal(await back.count(), 0);
        await photo(p, output, 'detail-read-'+width);
      }
      return { errorExit };
    }, options);

    await run(242+i+'-capture-actions', async p => {
      await nav(p, '收集');
      const field = p.getByRole('textbox', {name:'粘贴内容'});
      await field.waitFor();
      assert.equal(await p.getByLabel('内容预览').count(), 0);
      await field.fill('合成的离线收集文字');
      const save = button(p, '保存正文');
      await save.waitFor();
      const beforeScroll = await box(save);
      await save.scrollIntoViewIfNeeded(); await settle(p);
      const after = await box(save);
      assert.ok(after.hit && after.height >= 24 && after.width >= 48, '保存操作不能被遮挡或压成一条缝');
      await photo(p, output, 'capture-actions-'+width);
      await save.click();
      await p.getByRole('dialog', {name:'原文与候选'}).getByText('这段正文没有可提取的链接。').waitFor();
      await button(p, '关闭').click();
      return { beforeScroll, after };
    }, options);
  }
}
