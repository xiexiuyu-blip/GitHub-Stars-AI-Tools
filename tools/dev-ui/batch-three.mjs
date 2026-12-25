import assert from 'node:assert/strict';
import { join } from 'node:path';
import { button, settle } from './flow-helpers.mjs';
import { runDailyThree } from './three-daily.mjs';
import { calls } from './library-helpers.mjs';

const focused = locator => locator.evaluate(el => el === document.activeElement);
const labels = ['GitHub 账号与同步','AI 接口与模型','额度与自动整理','备份、恢复与导出','MCP 与外部助手','外观与关于'];
export async function runBatchThree(ctx, layoutOnly = false) {
  const {run,nav,output} = ctx;
  if (!layoutOnly) for (const [i,desktopPlatform] of ['macos','windows'].entries()) {
    await run((322+i)+'-in-use-'+desktopPlatform, async p => {
      if (i) await nav(p,'资料库');
      const row=p.locator('[data-repo-id="fixture:1"]');
      await row.waitFor();
      await row.click();
      await p.keyboard.press('u');
      const active=p.getByRole('group',{name:'我的状态',exact:true}).getByRole('button',{name:'在用',exact:true,pressed:true});
      await active.waitFor();
      for (const flags of [{isComposing:true},{keyCode:229},{repeat:true}]) {
        await row.evaluate((el,flags)=>el.dispatchEvent(new KeyboardEvent('keydown',{key:'u',bubbles:true,...flags})),flags);
      }
      await nav(p,'找方案');
      await nav(p,'资料库');
      await row.click();
      await active.waitFor();
      const input=p.getByLabel('搜索资料库',{exact:true});
      await input.focus();
      await p.keyboard.press('u');
      await p.keyboard.press(i?'Control+k':'Meta+k');
      assert.equal(await input.inputValue(),'u');
      assert.equal(await p.getByRole('dialog').count(),0);
      assert.deepEqual(await calls(p,'set_library_reading'),[{ids:['fixture:1'],group:'in_use'}]);
    },{desktopPlatform});
  }
  if (!layoutOnly) await runDailyThree(ctx);
  let id=324;
  for (const [w,h] of [[720,560],[1280,820]]) for (const scale of [1,1.25,1.5]) {
    const viewport={width:Math.round(w/scale),height:Math.round(h/scale)};
    const name=(id++)+'-settings-keys-'+w+'-'+scale*100;
    await run(name,async p=>{
      for(const label of ['查看通知和任务状态','快速操作']) {
        const trigger=button(p,label);
        await trigger.click();
        await p.keyboard.press('Escape');
        assert.equal(await trigger.getAttribute('aria-expanded'),'false');
        assert.ok(await focused(trigger));
      }
      const trigger=button(p,'快速操作');
      await trigger.click();
      await p.keyboard.press('Control+k');
      const palette=p.getByRole('combobox',{name:'搜索工具或输入快捷操作',exact:true});
      await palette.fill('>');
      await p.keyboard.press('Escape');
      assert.equal(await trigger.getAttribute('aria-expanded'),'true');
      assert.ok(await focused(trigger));
      await p.getByText('管理按需 AI 额度、后台整理开关与单次补齐。',{exact:true}).click();
      const tabs=p.getByRole('navigation',{name:'设置分类',exact:true});
      await button(tabs,labels[2]).waitFor();
      assert.equal(await button(tabs,labels[2]).getAttribute('aria-current'),'page');
      await p.evaluate(()=>document.fonts.ready);
      const cols=await tabs.evaluate(el=>getComputedStyle(el).gridTemplateColumns.split(' ').length);
      assert.equal(cols,viewport.width>=1024?1:viewport.width>=640?3:2);
      for (const label of labels) {
        const tab=button(tabs,label);
        assert.equal(await tab.getAttribute('title'),label);
        assert.ok(await tab.getByText(label,{exact:true}).evaluate(el=>el.scrollWidth<=el.clientWidth+1 && el.scrollHeight<=el.clientHeight+1));
        await tab.click();
        await settle(p);
        assert.equal(await tab.getAttribute('aria-current'),'page');
      }
      await p.screenshot({path:join(output,name+'.png')});
    },{desktopPlatform:'windows',viewport,deviceScaleFactor:scale});
  }
}
