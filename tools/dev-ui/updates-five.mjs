import assert from 'node:assert/strict';
import {join} from 'node:path';
import {button,settle} from './flow-helpers.mjs';

function prepare(name) {
  const api=window.__TAURI_INTERNALS__, raw=api.invoke, host=window.__FSL_ACCEPTANCE__;
  const meta={sourceKey:'github-releases-v1',currentVersion:'2.2.2',architecture:'aarch64'};
  const key='fsl.trial-notice.auto.v1:["github-releases-v1","aarch64"]';
  const auto=name.startsWith('408');
  localStorage.setItem(key,auto?'on':'off');
  const signal=(checkId,fields)=>host.emit('trial-notice-progress',{checkId,...fields});
  const log=window.rounds={calls:[],installs:0,signal,patch(checkId,version='2.3.0'){
    signal(checkId,{update:{...meta,checkId,status:'available',release:{
      version,tag:'v'+version,date:'2026-12-25',summary:'适配当前平台的补丁。'
    }}});
  }};
  api.invoke=async (cmd,args)=>{
    if(cmd.startsWith('plugin:updater')||cmd.startsWith('plugin:process'))log.installs++;
    if(cmd!=='macos_update_notice')return raw(cmd,args);
    if(args.mode==='config')return {...meta,status:'configured'};
    if(Object.keys(args).join()!=='mode'||args.mode!=='check')throw Error('unexpected payload');
    const checkId=71+log.calls.length;
    log.calls.push(checkId);
    signal(checkId,{started:true});
    if(auto)return {...meta,checkId,partial:true,status:'current'};
    const reply=await new Promise(resolve=>log.done=resolve);
    if(reply==='offline')throw '暂时无法检查更新';
    return {...meta,checkId,...reply};
  }
}
const status=p=>p.getByRole('region',{name:'应用更新'}).getByRole('status');
const complete=(p,answer)=>p.evaluate(r=>window.rounds.done(r),answer);
const partial={status:'current',partial:true};
const partialText='本机为 v2.2.2，暂未发现适配本机的更高版本。部分发布信息暂时无法确认，可点「查看全部发布」核对。';
const checked=async(p,nav,n=1)=>{
  await nav(p,'检查新版');
  await p.waitForFunction(n=>window.rounds.calls.length===n,n);
  await p.getByText('正在检查适合这台电脑的版本…',{exact:true}).waitFor();
};
export async function updatesFive({run,nav,output}) {
  const journey=(name,test,expected)=>run(name,async p=>{
    if(!name.startsWith('408')){
      await nav(p,'打开设置');await nav(p,'外观与关于');
      await checked(p,nav)
    }
    await test(p);
    const seen=await p.evaluate(()=>[window.rounds.calls,window.rounds.installs]);
    assert.deepEqual(seen,[expected,0]);
    await status(p).scrollIntoViewIfNeeded();
    await p.screenshot({path:join(output,name+'.png')});
    return seen;
  },{prepare});
  await journey('406-update-followup',async p=>{
    await p.evaluate(()=>window.rounds.signal(70,{fallbackActive:true}));await settle(p);
    assert.equal(await status(p).innerText(),'正在检查适合这台电脑的版本…');
    await p.evaluate(()=>window.rounds.signal(71,{fallbackActive:true}));
    await p.getByText('正在尝试备用来源…',{exact:true}).waitFor();
    await status(p).scrollIntoViewIfNeeded();
    await p.screenshot({path:join(output,'406-fallback.png')});
    await nav(p,'GitHub 账号与同步');await nav(p,'外观与关于');
    await complete(p,partial);await p.getByText(partialText,{exact:true}).waitFor();
    assert.ok(await button(p,'检查新版').isEnabled());
    await status(p).scrollIntoViewIfNeeded();
    await p.screenshot({path:join(output,'406-partial.png')});
    await p.evaluate(()=>window.rounds.patch(71));
    await p.getByText('新版本 2.3.0',{exact:true}).waitFor();
    await p.evaluate(()=>window.rounds.patch(71,'2.4.0'));await settle(p);
    assert.equal(await p.getByText('新版本 2.4.0').count(),0)
  },[71]);
  await journey('407-update-stale',async p=>{
    await complete(p,partial);await p.getByText(partialText,{exact:true}).waitFor();
    await checked(p,nav,2);await p.evaluate(()=>window.rounds.patch(71));
    await complete(p,{status:'current'});
    await p.getByText('当前为 v2.2.2，暂未发现适配本机的更高版本。',{exact:true}).waitFor();
    await p.evaluate(()=>window.rounds.patch(71));await settle(p);
    assert.equal(await p.getByText('新版本 2.3.0').count(),0);
    assert.equal(await button(p,'前往下载').count(),0);
  },[71,72]);
  await journey('408-update-once',async p=>{
    await p.waitForFunction(()=>window.rounds.calls.length===1);
    await settle(p);await p.evaluate(()=>window.rounds.patch(71));
    await nav(p,'关闭本次提示');
    await p.evaluate(()=>{window.rounds.patch(71);window.dispatchEvent(new Event('focus'))});
    await settle(p);assert.equal(await button(p,'关闭本次提示').count(),0);
    await nav(p,'打开设置');await nav(p,'外观与关于');
    await p.getByText('新版本 2.3.0',{exact:true}).waitFor();
  },[71]);
  await journey('409-update-reconnect',async p=>{
    await complete(p,'offline');await p.getByText(/这次未能连上 GitHub 更新来源/).waitFor();
    await checked(p,nav,2);
    await complete(p,{status:'missing'});
    await p.getByText(/近期发布中未找到本机可用的安装包/).waitFor();
    await checked(p,nav,3);
    await p.evaluate(()=>{window.rounds.patch(73);window.rounds.done({status:'current',partial:true})});
    await p.getByText('新版本 2.3.0',{exact:true}).waitFor()
  },[71,72,73]);
}
