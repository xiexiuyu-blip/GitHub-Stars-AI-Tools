import assert from 'node:assert/strict';
import { join } from 'node:path';
import { button } from './flow-helpers.mjs';
import { startBackend } from './local-rework.mjs';

function prepare(name, {total, pending, guest}) {
  const api=window.__TAURI_INTERNALS__,raw=api.invoke;
  window.dailyCalls=[];
  api.invoke=async (cmd,args={})=>{
    window.dailyCalls.push({cmd,args});
    if(guest && cmd==='get_github_auth_state')return {hasToken:false,user:null};
    if(guest && cmd==='get_app_settings')return {...await raw(cmd,args),general:{showWelcomeOnStartup:true}};
    if(guest && ['preview_local_capture','list_local_captures','save_local_capture'].includes(cmd)) return window.captureIPC(cmd,args);
    if(cmd==='macos_update_notice' && name.startsWith('334')) {
      const meta = {sourceKey:'updates',currentVersion:'2.2.2',architecture:'aarch64'};
      if (args.mode==='config')return {...meta,status:'configured'};
      if(window.pauseManual) await new Promise(r=>window.finishManual=r);
      return {...meta,status:'current',partial:!!window.pauseManual};
    }
    const res=await raw(cmd,args);
    if(cmd==='get_today_view')return {...res,picks:[],weekNew:[],counts:{...res.counts,total,cardsPending:pending,weekNew:0}};
    if(cmd==='list_library_view')return {...res,counts:{...res.counts,total}};
    return res;
  };
}
const calls=(p,cmd)=>p.evaluate(k=>window.dailyCalls.filter(c=>c.cmd===k).map(c=>c.args),cmd);
const zero=async p=>assert.deepEqual(await p.evaluate(()=>window.dailyCalls.filter(c=>
  /^(sync_github|star_|fetch_inbox|solve_rerank|regenerate_|test_ai|open_external)/.test(c.cmd))),[]);
export async function runDailyThree({run,nav,output}) {
  for(const [i,[total,pending]] of [[0,0],[4,0],[4,2]].entries()) {
    const name=(330+i)+'-today-empty';
    await run(name,async p=>{
      const action=button(p,total?'查看全部收藏':'去「收集」保存链接');
      await action.waitFor();
      const limits=(await calls(p,'list_library_view')).filter(c=>c.filters.limit===1);
      assert.equal(limits.length,1);
      if(total) {
        await p.getByText(pending?'资料库里共有 4 个已同步收藏；其中还有 2 个没有中文说明（未开启整理前不会自动调用 AI）。':'资料库里共有 4 个已同步收藏，可随时去资料库搜索或按场景浏览。',{exact:true}).waitFor();
        if(pending) {
          await p.getByText('待 AI 整理',{exact:true}).click();
          await p.waitForFunction(()=>window.dailyCalls.some(c=>c.args?.filters?.cardState==='pending'));
        }
        await nav(p,'资料库');
        await p.getByLabel('搜索资料库',{exact:true}).fill('legacy');
        await p.waitForFunction(()=>window.dailyCalls.some(c=>c.args?.filters?.keyword==='legacy'));
        await nav(p,'今日');
      }
      await p.screenshot({path:join(output,name+'.png')});
      await action.click();
      if(total) {
        await p.locator('[data-repo-id="fixture:1"]').waitFor();
        const {filters}= (await calls(p,'list_library_view')).at(-1);
        assert.equal(filters.offset,0);
        assert.equal(filters.cardState,'all');
        assert.equal(filters.sort,'starred');
        for(const key of ['keyword','tag','scenario','reading','form','maintenance']) assert.ok(!filters[key]);
      } else await p.getByLabel('粘贴内容',{exact:true}).waitFor();
      await zero(p);
    },{prepare,prepareData:{total,pending}});
  }
  const {backend,close}=startBackend();
  try {
    await backend('start',{guest:true});
    await run('333-guest-sharex',async p=>{
      await nav(p,'先去收集');
      await nav(p,'今日');
      await p.getByText('先从「收集」开始留住好项目',{exact:true}).waitFor();
      await nav(p,'去收集');
      const sample='试试截图工具 https://github.com/ShareX/ShareX';
      const input=p.getByLabel('粘贴内容',{exact:true});
      await input.fill('已有原文');
      assert.equal(await button(p,'填入示例试试').count(),0);
      await input.clear();
      await p.evaluate(()=>window.dailyCalls=[]);
      await button(p,'填入示例试试').click();
      await p.waitForTimeout(500);
      assert.equal(await input.inputValue(),sample);
      for(const cmd of ['preview_capture','preview_local_capture','save_local_capture']) assert.equal((await calls(p,cmd)).length,0);
      await nav(p,'预览');
      await button(p,'保存到本机（已选 1 项）').click();
      await nav(p,'今日');
      await nav(p,'收集');
      await p.getByLabel('查找本机资料',{exact:true}).fill('ShareX');
      const saved=p.getByText(sample,{exact:true});
      await p.locator('summary').and(saved).click();
      await p.locator('p').and(saved).waitFor();
      assert.equal((await calls(p,'save_local_capture')).length,1);
      await zero(p);
    },{prepare,prepareData:{total:0,pending:0,guest:true},backend,welcome:true});
  } finally {await close();}
  await run('334-notice-duration',async p=>{
    await nav(p,'打开设置');await nav(p,'外观与关于');
    const find=text=>p.getByText(text,{exact:true}).waitFor();
    await find('当前为 v2.2.2，暂未发现适配本机的更高版本。');
    await p.evaluate(()=>window.pauseManual=true);
    await nav(p,'检查新版');
    await find('正在检查适合这台电脑的版本…');
    await nav(p,'GitHub 账号与同步');await nav(p,'外观与关于');
    await find('检查时间有点长，可以继续使用，或点「查看全部发布」。');
    await p.screenshot({path:join(output,'334-slow.png')});
    await p.evaluate(()=>window.finishManual());
    await find('本机为 v2.2.2，暂未发现适配本机的更高版本。部分发布信息暂时无法确认，可点「查看全部发布」核对。');
    assert.equal((await calls(p,'macos_update_notice')).filter(c=>c.mode==='check').length,2);
  },{prepare,prepareData:{total:0,pending:0}});
}
