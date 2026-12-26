import assert from 'node:assert/strict';
import {button,settle} from './flow-helpers.mjs';

function prepare(name) {
  const host=window.__TAURI_INTERNALS__, base=host.invoke;
  const state=window.__FSL_ACCEPTANCE__;
  const tag='v2.2.1';
  if (name.startsWith('207')) localStorage.setItem('fsl.trial-notice.auto.v1:["friends-macos-v1:old","aarch64"]','off');
  host.invoke=async (key,args)=>{
    const result=await base(key,args);
    if(key==='mcp_setup_status')return {node:'/fixture/node',script:'/fixture/App.app/Contents/Resources/fox-stars-lab-mcp-server.mjs',hasSearchToken:!!state.ready};
    if(key==='get_local_api_status')return {enabled:true,listening:true};
    if(key==='open_external_url' && state.failBrowser)throw Error('离线：/fixture/private-note');
    if(key==='macos_update_notice'){
      const config={status:'configured',currentVersion:'2.2.0',architecture:'aarch64',sourceKey:'github-releases-v1'};
      if(state.unsupported)return {...config,status:'unsupported',architecture:'x86_64',sourceKey:null};
      if(args.mode==='config')return config;
      return state.empty ? {...config,status:'missing'}:{...config,status:'available',release:{tag,version:'2.2.1',date:'2026-12-10',summary:'安装包已就绪'}};
    }
    return result;
  };
}
export async function runMacTrial({run,nav,find,copyButton,output}){
 const options={prepare};
 const release='https://github.com/xiexiuyu-blip/GitHub-Stars-AI-Tools/releases/tag/v2.2.1';
 const checks=p=>p.evaluate(()=>window.__FSL_ACCEPTANCE__.calls.filter(c=>c.command==='macos_update_notice'&&c.args.mode==='check').length);
 const opened=p=>p.evaluate(()=>window.__FSL_ACCEPTANCE__.calls.filter(c=>c.command==='open_external_url').map(c=>c.args.url));
 await run('203-mcp-setup',async p=>{
   await nav(p,'打开设置');await nav(p,'MCP 与外部助手');
   await p.getByText(/请先复制上方的只读检索口令/).waitFor();
   assert.ok(await button(p,'复制只读配置').isDisabled());
   await p.evaluate(()=>window.__FSL_ACCEPTANCE__.ready=true);await nav(p,'重新检测');await nav(p,'复制只读配置');
   const conf=await p.evaluate(()=>JSON.parse(window.__FSL_ACCEPTANCE__.clipboard).mcpServers.stars);
   assert.equal(conf.env.FSL_MCP_READ_TOKEN,'');assert.ok(conf.args[0].includes('.app/Contents/Resources/'));
 },options);
 await run('206-platform-tag',async p=>{
   await nav(p,'前往下载');assert.deepEqual(await opened(p),[release]);
   await nav(p,'查看更新');await p.evaluate(()=>window.__FSL_ACCEPTANCE__.failBrowser=true);
   await nav(p,'前往下载');await p.getByText(release,{exact:false}).waitFor();
   assert.deepEqual(await opened(p),[release,release]);assert.equal(await checks(p),1);
   const panel=p.getByRole('region',{name:'应用更新'});
   const alert=panel.getByRole('alert').filter({hasText:release});
   assert.ok(await alert.isVisible());assert.doesNotMatch(await alert.innerText(),/private-note/);
   await p.screenshot({path:output+'/206-open-failed.png'});
   await p.evaluate(()=>window.__FSL_ACCEPTANCE__.failBrowser=false);
   await button(panel,'前往下载').click();await settle(p);
   assert.deepEqual(await opened(p),[release,release,release]);assert.equal(await checks(p),1);
   await p.screenshot({path:output+'/206-open-retry.png'});
   assert.equal(await alert.isVisible(),false,'在同一面板重试成功后不应保留打开失败提示');
 },options);
 await run('235-dismiss-narrow-notice',async p=>{
   const prompt=p.getByRole('complementary',{name:'新版提醒'});
   await prompt.waitFor();
   await find(p);
   const prefs=()=>p.evaluate(()=>Object.entries(localStorage).filter(([key])=>key.startsWith('fsl.trial-notice.')));
   const before=await prefs();
   const close=button(prompt,'关闭本次提示');
   await close.waitFor({timeout:3000});
   await close.click();
   await prompt.waitFor({state:'hidden'});
   await p.evaluate(()=>window.dispatchEvent(new Event('focus')));
   await copyButton(p).click();
   await p.waitForFunction(()=>window.__FSL_ACCEPTANCE__.clipboard?.includes('fixture/cover'));
   assert.equal(await prompt.count(),0);
   assert.deepEqual(await prefs(),before);
   await p.screenshot({path:output+'/235-handoff.png'});
   await nav(p,'打开设置');await nav(p,'外观与关于');
   assert.ok(await p.getByRole('checkbox',{name:'自动检查新版'}).isChecked());
   await p.getByText('新版本 2.2.1',{exact:true}).waitFor();
   assert.equal(await button(p,'跳过此版本').isEnabled(),true);
   assert.equal(await button(p,'稍后提醒').isEnabled(),true);
   assert.deepEqual(await opened(p),[]);
 },{...options,viewport:{width:720,height:560}});
 await run('207-migrate-disabled',async p=>{
   await nav(p,'打开设置');await nav(p,'外观与关于');await button(p,'检查新版').waitFor();
   assert.equal(await checks(p),0);await p.evaluate(()=>window.__FSL_ACCEPTANCE__.empty=true);
   await nav(p,'检查新版');await p.getByText('近期发布中未找到本机可用的安装包，可点「查看全部发布」查看。',{exact:true}).waitFor();
   assert.equal(await checks(p),1);assert.equal(await button(p,'前往下载').count(),0);
   await p.evaluate(()=>window.__FSL_ACCEPTANCE__.unsupported=true);
   await nav(p,'检查新版');await settle(p);
   const panel=p.getByRole('region',{name:'应用更新'});
   const message=await panel.getByRole('status').innerText();
   await p.screenshot({path:output+'/207-unsupported.png'});
   assert.match(message,/本机|这台电脑/);assert.match(message,/不支持/);
   assert.doesNotMatch(message,/未配置|已是最新/);
   assert.ok(await button(panel,'查看全部发布').isEnabled());
   assert.equal(await button(panel,'前往下载').count(),0);assert.equal(await checks(p),1);
 },options);
}
