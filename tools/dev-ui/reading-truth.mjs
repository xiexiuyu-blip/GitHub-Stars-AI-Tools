import assert from 'node:assert/strict';
import {join} from 'node:path';
import {button,settle} from './flow-helpers.mjs';
import {startBackend} from './local-rework.mjs';
import {readingFixture} from './reading-fixture.mjs';

const dialog=p=>p.getByRole('dialog',{name:'站内项目说明'});
const open=async p=>{
  await p.locator('main [data-reading]:visible').first().click();
  await dialog(p).locator('.reader-text').waitFor();
};
const click=(p,label)=>button(dialog(p),label).click();
const collect=p=>click(p,'先放进收集箱');
const fresh=async p=>{await collect(p);await button(dialog(p),'已放进收集箱').waitFor()};
const back=p=>click(p,'返回列表');
const row=async p=>p.evaluate(()=>window.reader.receipts.at(-1));

function trace(){
 const r=window.reader,api=window.__TAURI_INTERNALS__,invoke=api.invoke;
 Object.assign(r,{receipts:[],restores:[],reads:[],snapshots:[],stars:0});
 api.invoke=async(cmd,args={})=>{
   if(cmd==='star_local_repository')r.stars++;
   if(cmd==='save_local_capture'&&r.rejectSave)throw '本机收集保存失败';
   if(cmd==='archive_local_capture'){
     r.restores.push([args.id,args.archived]);
     if(r.rejectRestore)throw '本机收集恢复失败';
   }
   if(cmd==='get_local_capture_record'){
     // 与原生命令的字符串入参一致。测试宿主直接读 JSON，须先拒绝传错的 DOM 事件。
     if(typeof args.id!=='string'||!args.id)throw Error('无效的本机收集记录编号');
     r.reads.push(args.id);
   }
   if(cmd==='get_ai_spend_snapshot'&&r.rejectBalance)throw '余额读取失败';
   const value=await invoke(cmd,args);
   if(cmd==='save_local_capture')r.receipts.push(value);
   if(cmd==='open_reading')value.estimate.availableTokens=20000;
   if(cmd==='read_segments')window.__FSL_ACCEPTANCE__.spend.seed({onDemandUsed:3000});
   if(cmd==='get_ai_spend_snapshot')r.snapshots.push([value.onDemandLimit,value.onDemandUsed]);
   return value;
 };
}

export async function runReadingTruth({run,nav,output}){
 const {backend,close}=startBackend();
 const shot=(p,name)=>p.screenshot({path:join(output,name+'.png')});
 const journey=async(name,fn,options={})=>{
  await backend('start',{guest:!!options.guest});
  await backend('reader_seed',{origin:false});
  await run(name,async p=>{
    const outside=[];
    p.on('request',request=>{if(request.url().startsWith('https:'))outside.push(request.url())});
    await p.evaluate(trace);
    if(options.guest)await nav(p,'先去收集');
    await nav(p,options.page??'发现');
    await fn(p);
    await shot(p,name);
    const stats=await p.evaluate(()=>window.reader);
    assert.deepEqual([outside,stats.puts,stats.repairs,stats.stars],[[],0,0,0]);
    return stats;
  },{backend,prepare:readingFixture,prepareData:{fixture:1,limit:20000,mode:'truth',...options},welcome:!!options.guest});
 };
 const list=archived=>backend('list_local_captures',{archived,keyword:'',offset:0});
 const arch=id=>backend('archive_local_capture',{id,archived:true});
 const original=id=>backend('get_local_capture_record',{id});
 try{
   await journey('460-reading-receipts',async p=>{
     await open(p);await fresh(p);
     const {id}=await row(p);
     assert.deepEqual(await row(p),{id,archived:false,duplicate:false});
     const item=await original(id);
     await backend('save_local_capture',{request:{sourceId:id,requestId:'update-capture',revision:item.revision,
       title:item.title,body:item.body,channel:item.channel,note:'保留原始收集备注',selected:[]}});
     const changed=await original(id);
     await back(p);await open(p);await collect(p);
     await p.waitForFunction(()=>window.reader.receipts.length===2);
     assert.deepEqual(await row(p),{id,archived:false,duplicate:true});
     const duplicate=await dialog(p).locator('.reader-meta').innerText();
     await back(p);await arch(id);await open(p);await collect(p);
     await p.waitForFunction(()=>window.reader.receipts.length===3);await settle(p);
     assert.deepEqual(await row(p),{id,archived:true,duplicate:true});
     assert.equal((await list(false)).some(r=>r.id===id),false);
     assert.equal((await list(true)).filter(r=>r.id===id).length,1);
     assert.deepEqual(await p.evaluate(()=>window.reader.restores),[]);
     await shot(p,'460-before-restore');
     assert.match(await dialog(p).locator('.reader-meta').innerText(),/已归档/);
     assert.match(duplicate,/已在本机收集箱/);
     assert.equal(await button(dialog(p),'已放进收集箱').count(),0);
     await click(p,'恢复本机条目');await button(dialog(p),'去看看').waitFor();
     const restored=await original(id);
     assert.deepEqual([restored.id,restored.archived,restored.note,restored.targets,restored.body],
       [id,false,'保留原始收集备注',changed.targets,changed.body]);
     assert.deepEqual(await p.evaluate(()=>window.reader.restores),[[id,false]]);
     await click(p,'去看看');
     await p.getByRole('dialog',{name:'本机收集记录'}).getByText('保留原始收集备注',{exact:false}).waitFor();
     assert.deepEqual(await p.evaluate(()=>window.reader.reads),[id]);
   },{guest:true});
   await journey('461-reading-collect-failures',async p=>{
     await open(p);await p.evaluate(()=>window.reader.rejectSave=true);await collect(p);
     await dialog(p).getByText(/没能放进收集箱/).waitFor();
     assert.equal(await button(dialog(p),'去看看').count(),0);
     assert.equal(await button(dialog(p),'先放进收集箱').isEnabled(),true);
     await p.evaluate(()=>window.reader.rejectSave=false);await fresh(p);
     const {id}=await row(p);await back(p);await arch(id);
     await open(p);await p.evaluate(()=>window.reader.rejectRestore=true);await collect(p);
     await click(p,'恢复本机条目');
     await dialog(p).getByRole('alert').filter({hasText:/恢复失败/}).waitFor();
     assert.equal((await list(true)).filter(r=>r.id===id&&r.archived).length,1);
     assert.equal((await list(false)).filter(r=>r.id===id).length,0);
     assert.equal(await button(dialog(p),'去看看').count(),0);
     await shot(p,'461-restore-failed');
     await p.evaluate(()=>window.reader.rejectRestore=false);await click(p,'恢复本机条目');
     await button(dialog(p),'去看看').waitFor();
     assert.equal((await original(id)).archived,false);
   });
   await journey('462-reading-capture-tab',async p=>{
     const target=p.getByRole('dialog',{name:'本机收集记录'});
     const card=p.locator('article[data-repo="fixture/daily-star"]');
     await card.getByRole('button',{name:/先放进收集箱/}).click();
     const toast=p.locator('[role="status"]').filter({hasText:'已保存到本机收集箱'});
     await button(toast,'去看看').click();
     const {id}=await row(p);
     const check=async n=>{
       await target.getByText('fixture/daily-star',{exact:true}).first().waitFor();
       assert.deepEqual(await p.evaluate(()=>window.reader.reads),Array(n).fill(id));
       await button(target,'返回收集箱').click();
       await p.getByRole('button',{name:/本机暂存/}).waitFor();
       assert.equal(await p.getByRole('button',{name:/本机暂存/}).getAttribute('aria-pressed'),'true');
       await p.locator('article summary').filter({hasText:'fixture/daily-star'}).first().waitFor();
     };
     await check(1);await nav(p,'发现');await button(card,'去看看').click();await check(2);
     await nav(p,'发现');await open(p);await collect(p);await click(p,'去看看');await check(3);
     async function restore(n){
       await arch(id);await nav(p,'发现');
       await card.getByRole('button',{name:/先放进收集箱/}).click();
       const action=p.locator('[role="status"][data-tone="warning"]');
       await button(action,'恢复本机条目').waitFor();
       assert.deepEqual(await row(p),{id,archived:true,duplicate:true});
       assert.deepEqual(await p.evaluate(()=>window.reader.restores),[]);
       await button(action,'恢复本机条目').click();
       await button(p.locator('[role="status"]').filter({hasText:'已恢复到本机收集箱'}),'去看看').click();
       await check(n);
       assert.deepEqual(await p.evaluate(()=>window.reader.restores),[[id,false]]);
     }
     // 归档后再回来，后端的活动状态优先于本页刚保存的回执。
     await restore(4);
     // 重载后没有前端的临时映射。旧卡片也应按真实后端的 localId 打开原来那条记录。
     assert.deepEqual(await p.evaluate(()=>[window.reader.stars,window.reader.puts,window.reader.repairs]),[0,0,0]);
     await p.reload();await p.getByRole('heading',{name:/验收数据/}).waitFor();
     await p.evaluate(trace);await nav(p,'发现');
     await button(card,'去看看').click();await check(1);
     assert.deepEqual(await p.evaluate(()=>window.reader.receipts),[]);
     await restore(2);
   });
   await journey('463-reading-refresh-balance',async p=>{
     await open(p);await click(p,'中文阅读');const cost=dialog(p).locator('.reader-progress');
     await cost.getByText(/按需额度还剩 20000 token/).waitFor();
     await click(p,'开始分段翻译');await click(p,'重新翻译');
     await p.waitForFunction(()=>window.reader.snapshots.some(x=>x[1]===3000));await settle(p);
     assert.match(await cost.innerText(),/按需额度还剩 17000 token/);
     await click(p,'取消');await p.evaluate(()=>window.__FSL_ACCEPTANCE__.spend.seed({onDemandUsed:4600}));
     await click(p,'重新翻译');await cost.getByText(/按需额度还剩 15400 token/).waitFor();
     assert.equal(await p.evaluate(()=>window.reader.sends),1);
   });
   await searchTruth({run,nav,shot});
   await journey('466-library-image-reader',async p=>{
     await p.getByRole('tab',{name:/项目说明/}).click();
     await p.evaluate(()=>{
       const state=window.__FSL_ACCEPTANCE__;
       state.readmeSourcePath='docs/README.md';
       state.readmeMarkdown='# 图文详情\n\n![示例图](assets/preview.png)\n\n[安装说明](./install.md)\n\n[跳到详情](#details)\n\n[异常链接](javascript:alert(1))\n\n## details';
       state.emit('task-progress',{taskId:'fetch-readmes',taskType:'readme',stage:'readme',status:'succeeded',current:1,total:1,message:'完成',createdAt:new Date().toISOString()});
     });
     const link=p.getByRole('link',{name:'安装说明'});await link.waitFor();
     assert.equal(await link.getAttribute('href'),'https://github.com/fixture/cover/blob/HEAD/docs/install.md');
     assert.equal(await p.getByRole('link',{name:'跳到详情'}).getAttribute('href'),'#details');
     assert.equal(await p.getByRole('link',{name:'异常链接'}).count(),0);
     await button(p,'站内阅读图文').click();
     await dialog(p).locator('.reader-text').waitFor();
     await p.waitForFunction(()=>window.reader.images.length>0&&document.querySelector('.reader-aside img')?.naturalWidth>0);
     assert.equal(await dialog(p).locator('img:not([src^="blob:"]),[srcset]').count(),0);
     await back(p);await link.waitFor();
   },{page:'资料库',fixture:2});
   await journey('467-reading-refresh-unavailable',async p=>{
     await open(p);await click(p,'中文阅读');await click(p,'开始分段翻译');
     await button(dialog(p),'重新翻译').waitFor();
     await p.waitForFunction(()=>window.reader.snapshots.some(x=>x[1]===3000));
     await p.evaluate(()=>window.reader.rejectBalance=true);
     await click(p,'重新翻译');
     await dialog(p).getByText(/暂时无法核对按需 AI 额度/).first().waitFor();
     assert.equal(await button(dialog(p),'确认重译').count(),0);
     assert.doesNotMatch(await dialog(p).locator('.reader-progress').innerText(),/还剩 \d+ token/);
     await p.evaluate(()=>{window.reader.rejectBalance=false;window.__FSL_ACCEPTANCE__.spend.seed({onDemandUsed:20000})});
     await back(p);await open(p);
     await dialog(p).getByText(/额度已用完/).first().waitFor();
     assert.equal(await button(dialog(p),'重新翻译').count(),0);
     assert.equal(await p.evaluate(()=>window.reader.sends),1);
   });
 }finally{await close()}
}
function publicFixture(name,{hard}){
 const api=window.__TAURI_INTERNALS__,invoke=api.invoke;
 const calls=window.searchCalls={intent:0,search:0,verify:0};
 const plan={hard_constraints:{target_os:[],target_arch:[],require_offline:hard,require_gui:hard,require_installer:false,license_allow:[]},
   preferences:[],exclude_terms:[],pushed_after:null,github_queries:['remove background'],unsupported_notes:['批量抠图']};
 const check=(key,state='satisfied')=>({key,state,line:key+' '+state,href:'https://github.com/public/tool',checkedAt:Math.floor(Date.now()/1000)});
 const offline=check('require_offline'),gui=check('require_gui');
 const result=complete=>{
   const rows=hard?[[offline,gui],complete?[offline,gui]:[offline],[],[check('require_gui','conflict')]]:[[],[]];
   return {ticket:name,automatic:false,items:rows.map((checks,i)=>({repoId:String(i+1),fullName:'public/A-tool-'+i,
    htmlUrl:'https://github.com/public/A-tool-'+i,description:'Graphical user interface for editing media',
    fetchedAt:Math.floor(Date.now()/1000),language:'Rust',topics:['desktop'],starsCount:i+1,checks}))};
 };
 api.invoke=async(cmd,args)=>{
   if(cmd==='discover_intent'){calls.intent++;return plan}
   if(cmd==='search_public_projects'){calls.search++;return result(false)}
   if(cmd==='verify_public_projects'){calls.verify++;return result(true)}
   return invoke(cmd,args)
 };
}
async function searchTruth({run,nav,shot}){
 for(const [hard,name] of [[false,'464-search-keywords'],[true,'465-search-missing-checks']]){
  await run(name,async p=>{
   await nav(p,'发现');await nav(p,'中文找工具');
   await p.getByLabel('用中文找工具',{exact:true}).fill('批量抠图');
   await button(p,'按条件找工具').click();
   const root=p.locator('[data-public-search]');await root.locator('article').first().waitFor();
   const totals=root.getByText(/^公开 GitHub ·/);
   if(!hard){
    assert.equal(await root.locator('article').count(),2);
    assert.match(await totals.innerText(),/关键词命中 2/);
    assert.doesNotMatch(await root.innerText(),/满足/);
    assert.match(await root.innerText(),/批量抠图/);
   }else{
    assert.match(await totals.innerText(),/满足 1 · 待确认 2 · 冲突 1/);
    const partial=root.locator('article[data-repo="public/A-tool-1"]');
    await partial.locator('.discovery-evidence summary').click();
    assert.match(await partial.innerText(),/图形界面 · 待确认/);
    await button(partial,'核验此项目说明').click();
    await root.getByText(/满足 2 · 待确认 1 · 冲突 1/).waitFor();
    await button(root,'移除条件 离线可用').click();await button(root,'移除条件 图形界面').click();
    await root.getByText(/关键词命中 4/).waitFor();
    await button(root,'撤销上一步条件').click();
    await root.getByText(/满足 2 · 待确认 1 · 冲突 1/).waitFor();
   }
   const counts=await p.evaluate(()=>window.searchCalls);
   assert.deepEqual(counts,{intent:1,search:1,verify:hard?1:0});
   await shot(p,name);
   return {counts,totals:await totals.innerText()};
  },{prepare:publicFixture,prepareData:{hard}});
 }
}
