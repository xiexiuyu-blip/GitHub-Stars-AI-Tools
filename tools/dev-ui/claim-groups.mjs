import {join} from 'node:path';
import assert from 'node:assert/strict';
import {button} from './flow-helpers.mjs';
import {startBackend} from './local-rework.mjs';

function prepare(name,{items,plan}){
  const api=window.__TAURI_INTERNALS__,raw=api.invoke;
  const stats=window.proofCounts={intent:0,search:0,verify:0};
  api.invoke=async(cmd,args={})=>{
    if(cmd==='discover_intent'){stats.intent++;return plan}
    if(cmd==='list_discovery_marks'&&window.allInLibrary)return args.items.map(({repoId})=>({library:'fixture:'+repoId,local:false,inbox:false}));
    if(cmd==='search_public_projects'){stats.search++;return {items,ticket:name,automatic:false}}
    if(cmd==='verify_public_projects'){stats.verify++;throw Error('不应触发补查')}
    return raw(cmd,args);
  };
}
export async function claimGroups({run,nav,output}){
 const {backend,close}=startBackend();
 try{
  await backend('start',{guest:false});
  const samples=await backend('claim_groups');
  for(const [i,label] of ['图形界面','离线可用','系统：Windows'].entries()){
    const name=(426+i)+'-claim-'+i;
    await run(name,async p=>{
      await nav(p,'发现');await nav(p,'中文找工具');
      await p.getByLabel('用中文找工具',{exact:true}).fill('寻找媒体编辑工具，要求'+label);
      await button(p,'按条件找工具').click();
      const root=p.locator('[data-public-search]');
      await root.getByText('公开 GitHub · 满足 1 · 待确认 1 · 冲突 1').waitFor();
      const records=[];
      for(const [idx,title] of ['满足当前条件','待确认的项目','与条件冲突的项目'].entries()){
        const group=root.locator('section').filter({has:p.getByRole('heading',{name:title,exact:true})});
        const card=group.locator('article[data-repo]');
        assert.equal(await card.count(),1);
        const slug='example/proof-'+(idx+1);
        assert.equal(await card.getAttribute('data-repo'),slug);
        const detail=card.locator('.discovery-evidence details');
        await detail.locator('summary').click();
        const expected=['满足','待确认','冲突'][idx];
        assert.equal((await detail.locator('b').innerText()).trim(),label+' · '+expected);
        const href=await detail.locator('a').getAttribute('href');
        const quote=await detail.locator('a').innerText();
        const visible=await card.locator('.discovery-evidence').innerText();
        assert.equal(visible.split(quote).length-1,1,'展开后同一条证据只能显示一次');
        assert.equal(href,'https://github.com/'+slug+(idx===0?'':'#readme'));
        if(idx!==1||i>0)assert.match(quote,idx===0?/项目简介/:/项目说明/);
        records.push({slug,expected,quote,href});
      }
      const counts=await p.evaluate(()=>window.proofCounts);
      assert.deepEqual(counts,{intent:1,search:1,verify:0});
      await root.evaluate(el=>el.scrollTop=0);
      await p.screenshot({path:join(output,name+'.png')});
      await root.locator('article').last().scrollIntoViewIfNeeded();
      await p.screenshot({path:join(output,name+'-detail.png')});
      await p.evaluate(()=>{window.allInLibrary=true;window.dispatchEvent(new Event('discovery-marks'))});
      const hide=button(root,'只看未收藏');
      if(await hide.getAttribute('aria-pressed')!=='true')await hide.click();
      await root.getByText('这组项目都已收藏，关闭「只看未收藏」即可查看。',{exact:true}).nth(2).waitFor();
      assert.equal(await root.locator('article[data-repo]').count(),0);
      await hide.click();
      await root.locator('article[data-repo]').nth(2).waitFor();
      return {counts,records};
    },{prepare,prepareData:samples[i]});
  }
    const {plan,result}=await backend('exclusion_check');
    assert.equal(result.automatic,false);
    const name='434-explicit-conflict-proof';
    await run(name,async p=>{
      await nav(p,'发现');await nav(p,'中文找工具');
      await p.getByLabel('用中文找工具',{exact:true}).fill('编辑器，排除 Electron');
      await button(p,'按条件找工具').click();
      const card=p.locator('article[data-repo="public/tool-1"]');
      await card.getByText('条件冲突 · 1 项').waitFor();
      const inspect=button(card,'核验此项目说明');
      assert.equal(await inspect.count(),1);
      assert.deepEqual(await p.evaluate(()=>window.manualProof),[]);
      await inspect.click();
      await p.waitForFunction(()=>window.manualProof.length>0);
      const calls=await p.evaluate(()=>window.manualProof);
      assert.deepEqual(calls,[{repoId:'1',confirmed:true,older:false,requests:['/repositories/1/readme']}]);
      await card.getByText('条件冲突 · 1 项').click();
      await card.getByText(/This editor requires Electron/).last().waitFor();
      await p.screenshot({path:join(output,name+'.png')});
      return {calls};
    },{backend,prepare:prepareExclusion,prepareData:{plan,result}});
 }finally{await close()}
}

// 在页面逐条读回 Rust 判定。分组、原句和出处均与独立的输入期望比对。
export async function qualifierGroups({run,nav,output}){
  const {backend,close}=startBackend();
  try{
    await backend('start',{guest:false});
    const samples=await backend('claim_qualifiers');
    const groups={
      satisfied:['满足当前条件','已核实依据','满足'],
      unverified:['待确认的项目','待确认','待确认'],
      conflict:['与条件冲突的项目','条件冲突','冲突'],
    };
    for(const [i,label] of ['图形界面','离线可用','系统：Windows'].entries()){
      const name=(429+i)+'-claim-qualifiers-'+i;
      const {plan,items,expected}=samples[i];
      await run(name,async p=>{
        await nav(p,'发现');
        await nav(p,'中文找工具');
        await p.getByLabel('用中文找工具',{exact:true}).fill('寻找媒体编辑工具，要求'+label);
        await button(p,'按条件找工具').click();
        const root=p.locator('[data-public-search]');
        const totals=await root.getByText(/^公开 GitHub · 满足/).innerText();
        const records=[];
        const errors=[];
        assert.equal(expected.length,12);
        assert.equal(await root.locator('article[data-repo]').count(),expected.length);
        for(const [index,{state,text,readme}] of expected.entries()){
          const slug='example/proof-'+(index+1);
          const card=root.locator('article[data-repo="'+slug+'"]');
          const group=await root.locator('section').filter({has:p.locator('article[data-repo="'+slug+'"]')}).getByRole('heading').first().innerText();
          const detail=card.locator('.discovery-evidence details');
          const summary=await detail.locator('summary').innerText();
          await detail.locator('summary').click();
          const badge=(await detail.locator('b').innerText()).trim();
          const href=await detail.locator('a').getAttribute('href');
          const quote=await detail.locator('a').innerText();
          const time=await detail.locator('small').innerText();
          const date=await p.evaluate(at=>new Date(at*1000).toLocaleString(),readme?200:100);
          const [title,heading,verdict]=groups[state];
          const record={slug,state,group,summary,badge,quote,href,time};
          records.push(record);
          if(group!==title||summary!==heading+' · 1 项'||badge!==label+' · '+verdict||
              href!=='https://github.com/'+slug+(readme?'#readme':'')||
              !quote.includes((readme?'项目说明':'项目简介')+'提及：「'+text+'」')||
              !time.includes('核对于 '+date))errors.push(record);
          if(index===0||index===3||index===7){
            await card.evaluate(el=>el.scrollIntoView({block:'center'}));
            await p.screenshot({path:join(output,name+'-'+state+'.png')});
          }
        }
        const counts=await p.evaluate(()=>window.proofCounts);
        assert.deepEqual(counts,{intent:1,search:1,verify:0});
        assert.equal(errors.length,0,JSON.stringify({totals,errors}));
        assert.equal(totals.trim(),'公开 GitHub · 满足 6 · 待确认 4 · 冲突 2');
        return {counts,totals,records};
      },{prepare,prepareData:{plan,items}});
    }
  }finally{await close()}
}

function prepareExclusion(name,{plan,result}){
  const api=window.__TAURI_INTERNALS__,raw=api.invoke;
  window.manualProof=[];
  api.invoke=async(cmd,args={})=>{
    if(cmd==='discover_intent')return plan;
    if(cmd==='search_public_projects')return result;
    if(cmd==='verify_public_projects'){
      const {request}=args;
      const reply=await window.captureIPC('exclusion_check',{request});
      const {repoId,confirmed,older}=request;
      window.manualProof.push({repoId,confirmed,older,requests:reply.requests});
      return reply.result;
    }
    return raw(cmd,args);
  };
}
