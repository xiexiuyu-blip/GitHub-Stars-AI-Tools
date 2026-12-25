import { dailyViewport } from './daily-viewport.mjs';
import { solveLayout } from './collection-layout.mjs';
import assert from 'node:assert/strict';
import { button } from './flow-helpers.mjs';
import { calls } from './library-helpers.mjs';

function prepare(name) {
  window.__FSL_ACCEPTANCE__.spend.seed({providerConfigured:true,backgroundLimit:200000,paused:true,queued:1});
  const host = window.__TAURI_INTERNALS__, invoke = host.invoke;
  host.invoke = async (cmd,args) => {
    const data = await invoke(cmd,args);
    if (cmd==='get_app_identity') data.dataDir='/fixture/data';
    if (cmd==='get_health_summary') return '错误 /fixture/data';
    if (cmd==='get_dashboard_stats') return {totalRepos:704,totalReadmes:704,totalAiSummaries:623};
    if (cmd==='has_ai_api_key') return true;
    if (cmd==='get_app_settings') Object.assign(data.ai,{provider:'openai',model:'fixture',enableAutoSummary:true});
    if (cmd==='test_ai_connection') {
      await new Promise(resolve=>window.finishProbe=resolve);
      return {model:'fixture',summaryZh:'OK',outputTokens:2};
    }
    if (cmd==='get_ai_automation') Object.assign(data,{paused:true,providerConfigured:true,dailyBudgetTokens:200000,
      activeRepos:704,queued:1,needsOrganizingMissing:81,needsOrganizingOutdated:0,queuedRewrites:42,awaiting:123});
    return data;
  };
}
export async function runDaily({run,nav,find,copyButton,output}) {
  await dailyViewport({run,nav,output});
  await solveLayout({run,find,copyButton,output});
  const settings=async(p,tab)=>{await nav(p,'打开设置');if(tab)await nav(p,tab);};
  const opts={prepare,viewport:{width:720,height:560}};
  await run('195-paused-budget',async p=>{
    await settings(p,'额度与自动整理');
    await p.getByText(/待整理 123 个.*已排队待重写 42 个/).waitFor();
    await p.getByText('后台队列与 24 小时总计',{exact:true}).locator('..').getByText('排队 1 个',{exact:true}).waitFor();
    await p.getByText(/日常 · 已选，暂停中/).waitFor();
    assert.equal((await calls(p,'resume_ai_queue')).length,0);
    await p.screenshot({path:output+'/195.png'});
  },opts);
  await run('196-check-navigation',async p=>{
    await settings(p);
    await nav(p,'去自动整理');
    await p.getByText(/待整理 123 个/).waitFor();
    const cmds=await p.evaluate(()=>window.__FSL_ACCEPTANCE__.calls.map(c=>c.command));
    assert.deepEqual(cmds.filter(c=>/generate_ai|resume_ai|enqueue|set_ai_automation|start_full_scan/.test(c)),[]);
  },opts);
  await run('197-probe-background',async p=>{
    await settings(p,'AI 接口与模型');await nav(p,'测试连接');
    const bg=button(p,'后台运行');await bg.waitFor();assert.equal(await bg.evaluate(b=>getComputedStyle(b).whiteSpace),'nowrap');
    await bg.click();await p.waitForFunction(()=>!!window.finishProbe);await p.evaluate(()=>window.finishProbe());
    await p.getByText(/AI 设置可用/).filter({visible:true}).waitFor();await nav(p,'查看本次测试');
    await p.getByText('测试通过',{exact:true}).waitFor();await nav(p,'关闭');
    assert.equal((await calls(p,'test_ai_connection')).length,1);
    assert.deepEqual(await p.evaluate(()=>{const d=window.__FSL_ACCEPTANCE__.spend.data;return [d.sentProbes,d.probe24h,d.onDemandLimit,d.paused];}),[1,2,0,true]);
  },opts);
  await run('198-profile-choice',async p=>{
    await settings(p,'外观与关于');const mode=p.getByLabel('复制给 AI 的介绍');
    await mode.selectOption('custom');await p.getByLabel('个人介绍',{exact:true}).fill('合成偏好');
    await nav(p,'今日');await settings(p,'外观与关于');assert.equal(await mode.inputValue(),'custom');
    await mode.selectOption('general');assert.equal(await p.locator('textarea[aria-label="个人介绍"]').count(),0);
  },opts);
  await run('199-preview-only',async p=>{
    await find(p);
    const read=()=>p.evaluate(()=>window.__FSL_ACCEPTANCE__.clipboard);
    const before=await read();await nav(p,'仅交接问题（不带工具）');
    assert.equal(await read(),before);await copyButton(p).click();
    assert.notEqual(await read(),before);assert.ok(!(await read()).includes('fixture/cover'));
  });
  await run('200-command-click',async p=>{
    await p.keyboard.press('Control+k');await p.getByPlaceholder(/搜工具/).fill('>');
    await p.getByRole('option',{name:/暂停自动整理/}).click();
    await p.getByText('自动整理已暂停',{exact:true}).waitFor();assert.equal((await calls(p,'pause_ai_queue')).length,1);
  }, { desktopPlatform: 'windows' });
  await run('201-about-directory',async p=>{
    await settings(p,'外观与关于');await nav(p,'在访达中打开');await nav(p,'复制路径');
    const read=()=>p.evaluate(()=>window.__FSL_ACCEPTANCE__.clipboard);
    assert.equal(await read(),'/fixture/data');await nav(p,'复制诊断信息');assert.ok(!(await read()).includes('/fixture'));
    assert.equal((await calls(p,'open_data_directory')).length,1);
    assert.equal(await p.locator('a[href*="fox-product-lab"]').count(),0);
  },opts);
  await run('202-preview-idle',async p=>{
    await nav(p,'收集');const field=p.getByPlaceholder('粘贴一段聊天记录或帖子');
    await field.waitFor();const preview=p.getByLabel('内容预览');
    assert.equal(await preview.count(),0);await field.fill('离线文字');await preview.waitFor();
    await field.fill('');await preview.waitFor({state:'detached'});
  },opts);
}
