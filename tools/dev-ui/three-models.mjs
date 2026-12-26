import assert from 'node:assert/strict';
import { join } from 'node:path';
import { button, settle } from './flow-helpers.mjs';

function prepare() {
  const api=window.__TAURI_INTERNALS__, raw=api.invoke;
  window.sent=[];
  let hasKeyAt='https://api.deepseek.com/v1';
  api.invoke=async(cmd,args={})=>{
    if(cmd==='get_app_settings') {
      const existing=await raw(cmd,args);
      const stored=sessionStorage.getItem('modelSettings');
      return stored ? JSON.parse(stored) : {...existing,ai:{provider:'openai-compatible',baseUrl:hasKeyAt,providerPreset:'deepseek',model:'legacy-id'}};
    }
    if(cmd==='save_app_settings') {
      if(args.settings.ai.apiKey) throw Error('设置中不应有密钥');
      sessionStorage.setItem('modelSettings',JSON.stringify(args.settings));
      return;
    }
    if(cmd==='has_ai_api_key') return JSON.parse(args.provider).baseUrl===hasKeyAt;
    if(cmd==='save_ai_api_key') {
      hasKeyAt=JSON.parse(args.provider).baseUrl;
      window.sent.push(['key',hasKeyAt]);
      return;
    }
    if(['test_ai_connection','clear_ai_api_key','list_ai_models'].includes(cmd)) {
      const target=args.request?.aiConfig?.baseUrl;
      window.sent.push([cmd,target,args.request?.aiConfig?.apiKey]);
      if(cmd==='list_ai_models'&& target===hasKeyAt){
        if(window.delayList) await new Promise(resolve=>window.releaseList=resolve);
        return [{id:'models/one'}, {id:'one'}, {id:'models/two'}];
      }
      throw Error('意外外发');
    }
    return raw(cmd,args);
  };
}

const google='https://generativelanguage.googleapis.com/v1beta/openai';
const more=p=>p.getByText('更多服务商',{exact:true});
const key=p=>p.getByPlaceholder('密钥',{exact:true});
const model=p=>p.getByPlaceholder('填写 Gemini 的模型名',{exact:true});
const list=p=>button(p,'获取模型');
const tab=p=>button(p.getByRole('navigation',{name:'设置分类',exact:true}),'AI 接口与模型');

async function open(p) {
  await button(p,'打开设置').click();
  await tab(p).click();
  await more(p).waitFor();
}
export async function runModelsThree({run,output},layoutOnly=false) {
  if(!layoutOnly) await run('346-models-auth-and-slow-list',async p=>{
    await open(p);
    assert.ok(await button(p,'测试连接').isEnabled());
    await more(p).click();
    await button(p,'Google Gemini').click();
    await model(p).fill('private-model-id');
    assert.ok(await list(p).isDisabled() && await button(p,'测试连接').isDisabled());
    await button(p,'DeepSeek').click();
    await button(p,'deepseek-flash').click();
    await p.waitForFunction(()=>document.querySelector('input[type=password]')?.placeholder==='密钥');
    await list(p).click();
    await p.getByText('已获取 3 个可用模型。',{exact:true}).waitFor();
    await button(p,'Google Gemini').click();
    await key(p).fill('fixture');
    await list(p).click();
    await p.getByText('已获取 2 个可用模型。',{exact:true}).waitFor();
    await p.evaluate(()=>window.delayList=true);
    await list(p).click();
    await p.waitForFunction(()=>!!window.releaseList);
    await p.getByText('高级（请求地址和诊断信息）',{exact:true}).click();
    await p.locator('input[type=url]').fill('https://example.invalid/other');
    await p.evaluate(()=>window.releaseList());
    await settle(p);
    assert.equal(await key(p).inputValue(),'');
    assert.ok(await list(p).isDisabled());
    assert.equal(await p.getByText('已获取 2 个可用模型。',{exact:true}).count(),0);
    await button(p,'Ollama').click();
    await button(p,'qwen3').click();
    assert.ok(await button(p,'测试连接').isEnabled());
    const sent=await p.evaluate(()=>window.sent);
    assert.deepEqual(sent.filter(x=>x[0]!=='key'),['https://api.deepseek.com/v1',google,google].map(url=>['list_ai_models',url,'']));
    assert.ok(sent.filter(x=>x[0]==='key').every(row=>row[1]===google));
    return sent;
  },{prepare});
  let id=347;
  for(const [w,h] of [[720,560],[1280,820]]) for(const scale of [1,1.25,1.5]){
    const viewport={width:Math.round(w/scale),height:Math.round(h/scale)};
    const name=(id++)+'-provider-'+w+'-'+scale*100;
    await run(name,async p=>{
      await open(p);
      assert.equal(await button(p,'Google Gemini').count(),0);
      for(const title of ['OpenAI','Anthropic','DeepSeek','阿里通义 Qwen','Ollama','自定义服务']) await button(p,title).waitFor();
      await more(p).click();
      const provider=button(p,'Google Gemini');
      await provider.click();
      await model(p).fill('kept-model');
      await p.waitForFunction(()=>JSON.parse(sessionStorage.modelSettings).ai.model==='kept-model');
      assert.deepEqual(await p.evaluate(()=>window.sent),[]);
      await p.reload();
      await button(p,'打开设置').waitFor();
      await open(p);
      await provider.waitFor();
      assert.equal(await provider.getAttribute('aria-pressed'),'true');
      assert.equal(await model(p).inputValue(),'kept-model');
      assert.ok(await button(p,'测试连接').isDisabled() && await list(p).isDisabled());
      assert.deepEqual(await p.evaluate(()=>window.sent),[]);
      await provider.scrollIntoViewIfNeeded();
      assert.ok(await provider.evaluate(el=>el.getBoundingClientRect().right<=innerWidth && el.scrollWidth<=el.clientWidth+1));
      await p.screenshot({path:join(output,name+'.png')});
    },{prepare,desktopPlatform:'windows',viewport,deviceScaleFactor:scale});
  }
}
