import assert from 'node:assert/strict';
import {button,clipboard} from './flow-helpers.mjs';
import {join} from 'node:path';

function prepare() {
  const api=window.__TAURI_INTERNALS__, base=api.invoke;
  const state=window.service={enabled:false,ready:false,operations:[],error:'bind'};
  api.invoke=async (cmd,args)=>{
    if(cmd==='mcp_setup_status')return {node:'/fixture/node',script:'/fixture/bridge.mjs',hasSearchToken:state.ready};
    if(cmd==='get_local_api_status')return {enabled:state.enabled,listening:state.enabled};
    if(cmd==='set_local_api_enabled'){
      state.operations.push('set');
      if(state.error)throw new Error(state.error==='bind'?'本机服务未能启动，请检查端口后重试。':'设置未保存，仍使用之前的配置。');
      state.enabled=args.enabled;
      return {enabled:state.enabled,listening:state.enabled}
    }
    if(cmd==='check_local_search'){
      if(Object.keys(args||{}).length)throw Error('unexpected input');
      state.operations.push('check');
      if(!state.enabled)throw '本机服务未启动，请先开启本地接口。';
      if(!state.ready)throw '只读检索口令缺失或已失效，请重新复制口令，并更新助手配置。';
      return null
    }
    if(cmd.includes('local_api')||cmd.includes('capture_token')||cmd.includes('ai_job'))state.operations.push(cmd);
    return base(cmd,args)
  }
}
export async function serviceFive({run,nav,output}){
  const test=(name,fn)=>run(name,async p=>{
    await nav(p,'打开设置');await nav(p,'MCP 与外部助手');
    await p.getByText('请先开启上方的本地接口。').waitFor();
    await fn(p);await p.screenshot({path:join(output,name+'.png')});
  },{prepare});
  await test('404-local-port',async p=>{
    await nav(p,'开启');await p.getByText('本机服务未能启动，请检查端口后重试。').first().waitFor();
    await p.getByText(/现在：已关闭/).waitFor();
    await p.evaluate(()=>window.service.error='');
    await nav(p,'开启');await p.getByText(/现在：已开启/).waitFor();
    await p.evaluate(()=>window.service.error='write');
    await button(p,'关闭').first().click();await p.getByText('设置未保存，仍使用之前的配置。').first().waitFor();
    await p.getByText(/现在：已开启/).waitFor();
    assert.deepEqual(await p.evaluate(()=>window.service.operations),['set','set','set'])
  });
  await test('405-local-readonly',async p=>{
    await nav(p,'只读自检');await p.getByText('本机服务未启动，请先开启本地接口。').waitFor();
    await p.evaluate(()=>window.service.error='');
    await nav(p,'开启');await p.getByText(/现在：已开启/).waitFor();
    await nav(p,'只读自检');await p.getByText(/只读检索口令缺失或已失效/).waitFor();
    assert.ok(await button(p,'复制只读配置').isDisabled());
    await p.evaluate(()=>window.service.ready=true);
    await nav(p,'只读自检');await p.getByText(/本机只读检索正常/).waitFor();
    await nav(p,'复制只读配置');
    assert.equal(JSON.parse(await clipboard(p)).mcpServers.stars.env.FSL_MCP_READ_TOKEN,'');
    assert.deepEqual(await p.evaluate(()=>window.service.operations),['check','set','check','check'])
  })
}
