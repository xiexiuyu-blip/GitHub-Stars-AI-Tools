import assert from 'node:assert/strict';
import {button} from './flow-helpers.mjs';

function prepare(name) {
  const host=window.__TAURI_INTERNALS__, base=host.invoke;
  const state=window.__FSL_ACCEPTANCE__;
  const tag='v2.2.1';
  if (name.startsWith('207')) localStorage.setItem('fsl.trial-notice.auto.v1:["friends-macos-v1:old","aarch64"]','off');
  host.invoke=async (key,args)=>{
    const result=await base(key,args);
    if(key==='mcp_setup_status')return {node:'/fixture/node',script:'/fixture/App.app/Contents/Resources/fox-stars-lab-mcp-server.mjs',hasSearchToken:!!state.ready};
    if(key==='get_local_api_status')return {enabled:true,listening:true};
    if(key==='open_external_url' && state.failBrowser)throw Error('离线');
    if(key==='macos_update_notice'){
      const config={status:'configured',currentVersion:'2.2.0-fox.1',architecture:'aarch64',sourceKey:'github-releases-v1'};
      if(args.mode==='config')return config;
      return state.empty ? {...config,status:'missing'}:{...config,status:'available',release:{tag,version:'2.2.1',date:'2026-12-10',summary:'安装包已就绪'}};
    }
    return result;
  };
}
export async function runMacTrial({run,nav}){
 const options={prepare};
 const release='https://github.com/xiexiuyu-blip/GitHub-Stars-AI-Tools/releases/tag/v2.2.1';
 const checks=p=>p.evaluate(()=>window.__FSL_ACCEPTANCE__.calls.filter(c=>c.command==='macos_update_notice'&&c.args.mode==='check').length);
 const opened=p=>p.evaluate(()=>window.__FSL_ACCEPTANCE__.calls.filter(c=>c.command==='open_external_url').map(c=>c.args.url));
 await run('203-mcp-setup',async p=>{
   await nav(p,'打开设置');await nav(p,'外部连接');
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
 },options);
 await run('207-migrate-disabled',async p=>{
   await nav(p,'打开设置');await nav(p,'外观与关于');await button(p,'检查新版').waitFor();
   assert.equal(await checks(p),0);await p.evaluate(()=>window.__FSL_ACCEPTANCE__.empty=true);
   await nav(p,'检查新版');await p.getByText(/近期未找到本机可用的安装包/).waitFor();
   assert.equal(await checks(p),1);assert.equal(await button(p,'前往下载').count(),0);
 },options);
}
