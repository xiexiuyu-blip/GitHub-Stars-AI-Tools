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
  if (!layoutOnly) await resumeAndRestore(ctx);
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
      const messages=[];
      p.on('request',req=>messages.push(req.url()));
      await p.goto(new URL('/restore-error.html',p.url()).href);
      await p.locator('p.hint').waitFor();
      assert.equal(await p.locator('p.hint').innerText(),'应用数据文件夹名为 com.foxwork.fox-stars-lab。');
      assert.equal(await p.getByRole('heading',{name:'恢复未完成，请查看恢复记录。',exact:true}).count(),1);
      assert.equal(await p.locator('script,link,img').count(),0);
      assert.equal(messages.length,1);
      for(const colorScheme of ['light','dark']) {
        await p.emulateMedia({colorScheme});
        assert.ok(await p.evaluate(()=>document.documentElement.scrollWidth<=innerWidth));
        await p.screenshot({path:join(output,name+'-restore-'+colorScheme+'.png'),fullPage:true});
      }
      await p.goto(new URL('/startup-error.html',p.url()).href);
      await p.getByRole('heading',{name:'本机资料库暂时无法打开',exact:true}).waitFor();
      assert.match(await p.locator('main').innerText(),/没有启动同步、AI 任务或本机接口/);
      const help=await p.locator('main').innerText();
      assert.match(help,/完全退出.*Fox Stars Lab/);
      assert.match(help,/macOS.*⌘.*Q/);
      assert.match(help,/Windows.*关闭.*窗口/);
      for(const path of ['~/Library/Application Support/','%APPDATA%\\']){
        assert.ok(help.includes(path+'com.foxwork.fox-stars-lab'),path);
      }
      assert.doesNotMatch(help,/[/\\]Users[/\\]|其他实例/i);
      assert.equal(await p.locator('ol li').count(),3);
      assert.equal(await p.locator('script,link,img,a,iframe,meta[http-equiv]').count(),0);
      assert.equal(messages.length,2);
      assert.ok(await p.evaluate(()=>document.documentElement.scrollWidth<=innerWidth));
      await p.screenshot({path:join(output,name+'-startup.png'),fullPage:true});
    },{desktopPlatform:'windows',viewport,deviceScaleFactor:scale});
  }
}

function resumeHost() {
  const api=window.__TAURI_INTERNALS__,raw=api.invoke;
  window.transactions=[];
  api.invoke=async (cmd,args)=>{
    if(!window.resumeCase) return raw(cmd,args);
    if(cmd==='resume_ai_queue') {
      window.transactions.push(cmd);
      if(window.resumeCase==='write')throw '写入失败';
      return null;
    }
    if(cmd==='get_ai_spend_snapshot') {
      window.transactions.push(cmd);
      if(window.resumeCase==='read')throw '读取失败';
      return {...await raw(cmd,args),pauseAllPaidAi:window.resumeCase==='global',paused:false};
    }
    if(/paused|budget|set_ai_|rerank/.test(cmd))window.transactions.push(cmd);
    return raw(cmd,args);
  };
}
async function resumeAndRestore({run,output}){
  for(const [i,desktopPlatform] of ['macos','windows'].entries()) {
    const name=(335+i)+'-resume-'+desktopPlatform;
    await run(name,async p=>{
      await p.keyboard.press(i?'Control+k':'Meta+k');
      const dialog=p.getByRole('dialog',{name:'搜索与快捷操作',exact:true});
      const input=dialog.getByRole('combobox');
      for(const [mode,text] of [
        ['global','已解除后台整理暂停。「暂停全部付费 AI」仍开启，暂时不会发送付费请求。'],
        ['read','暂时无法确认整理状态，请到「设置 → 额度与自动整理」查看。'],
        ['normal','自动整理已继续'],
        ['write','写入失败'],
      ]) {
        await input.fill('>继续自动整理');
        await p.evaluate(mode=>{window.transactions=[];window.resumeCase=mode;},mode);
        await input.press('Enter');
        await dialog.getByText(text,{exact:true}).waitFor();
        assert.deepEqual(await p.evaluate(()=>window.transactions),mode==='write'?['resume_ai_queue']:['resume_ai_queue','get_ai_spend_snapshot']);
        if(mode==='global')await p.screenshot({path:join(output,name+'.png')});
      }
    },{prepare:resumeHost,desktopPlatform});
  }
}
