import assert from 'node:assert/strict';
import {join} from 'node:path';
import {button,settle} from './flow-helpers.mjs';
function prepare(name,{mode=''}={}){
 const api=window.__TAURI_INTERNALS__,invoke=api.invoke;
 const log=window.discover={counts:[0,0,0,0],reads:0,local:[],searchTerms:[],models:[],opens:0};
 const project=(i,which='A')=>({repoId:String(i+1),fullName:'public/'+which+'-tool-'+i,htmlUrl:'https://github.com/public/'+which+'-tool-'+i,starsCount:i+1,language:'Rust',topics:['desktop'],description:'Graphical user interface for editing media',fetchedAt:Math.floor(Date.now()/1000),pushedAt:'2026-12-01T00:00:00Z',checks:[]});
 const result=(which,auto=false)=>({items:Array.from({length:18},(_,i)=>({...project(i,which),checks:[
    {key:'target_os:windows',state:'satisfied',line:'Windows x64',checkedAt:1780000000,href:'https://github.com/public/tool'},
    {key:'require_offline',state:i%2?'satisfied':'unverified',line:'项目说明未明确说明是否支持完全离线运行',checkedAt:1780000000,href:'https://github.com/public/tool'},
    {key:'exclude:api-only',state:'satisfied',line:'Graphical user interface for editing media',checkedAt:1780000000,href:'https://github.com/public/tool'},
    ...(which==='B'?[{key:'require_installer',state:'unverified',checkedAt:1780000000,href:'https://github.com/public/tool',line:'为节省 GitHub 接口配额未自动批量查附件'}]:[])
 ]})),ticket:which,automatic:auto});
 api.invoke=async(cmd,args={})=>{
  if(cmd==='list_discover_feed'){
    const data=await invoke(cmd,args);
    return {...data,items:Array.from({length:16},(_,i)=>({...data.items[0],...project(i,'Feed')}))}
  }
  if(cmd==='open_reading'){
    if(args.sourceRef.activeOnly){log.reads++;throw Error('未曾打开')}
    log.opens++;return {...args.sourceRef,images:[],originalMarkdown:'Public test',revision:'revision',headings:[],segments:[],estimate:{},documentId:'view',ref:'stable',sourcePath:'README.md'};
  }
  if(cmd==='list_discovery_marks')return args.items.map((r,i)=>({library:log.star===r.repoId?'1:'+r.repoId:null,local:log.local.includes(r.repoId),inbox:mode==='owned'&&i===0}));
  if(cmd==='discover_intent'){
    if(mode==='off')throw Error('本次没有调用 AI（还未配置 AI 服务）。请确认要公开搜索的关键词。');
    log.counts[0]++;log.counts[3]++;log.models.push(args);
    if(mode==='broken')throw Error('invalid model reply');
    return {hard_constraints:{target_os:['windows'],target_arch:[],require_offline:true,require_gui:false,require_installer:!!args.previous,license_allow:[]},preferences:['近期维护'],exclude_terms:['api-only'],pushed_after:null,github_queries:['offline editor'],unsupported_notes:['识别率第一']};
  }
  if(cmd==='search_public_projects'){
    log.counts[1]++;log.searchTerms.push(args);
    if(mode==='retry'&&log.counts[1]===1)throw Error('搜索条件已保留，暂时没能从 GitHub 取回结果。');
    const append=args.conditions.hard_constraints.require_installer;
    return result(append?'B':'A',append||mode==='sort');
  }
  if(cmd==='verify_public_projects'){
    log.counts[2]++;const res=result(args.request.ticket);
    if(mode==='sort')res.items.forEach((r,i)=>{r.checks[1].state=i%2?'unverified':'satisfied'});
    await new Promise(resolve=>window.lateProof=resolve);
    log.finished=true;
    return res
  }
  if(cmd==='search_discover_github')log.searchTerms.push(args.query);
  return invoke(cmd,args);
 }
}
const field=p=>p.getByLabel('用中文找工具',{exact:true});
const box=p=>p.locator('[data-public-search]');
const stats=p=>p.evaluate(()=>window.discover);
const order=p=>p.locator('article[data-repo]:visible').evaluateAll(a=>a.map(v=>v.dataset.repo));
const input=async p=>{await field(p).fill('找 Windows 离线剪辑工具 私人原句');await button(p,'按条件找工具').click()};
const start=async(p,nav)=>{await nav(p,'中文找工具');await input(p);await box(p).locator('article').first().waitFor()};
export async function discoveryFive({run,nav,output},layouts=false){
 const journey=(name,fn,mode='',viewport)=>run(name,async p=>{
  const out=[];p.on('request',r=>{if(/^https?:/.test(r.url())&&new URL(r.url()).hostname!=='127.0.0.1')out.push(r.url())});
  await nav(p,'发现');await p.locator('article[data-repo]').first().waitFor();
  await fn(p);
  assert.deepEqual(out,[]);
  await p.screenshot({path:join(output,name+'.png')});
  return stats(p);
 },{prepare,prepareData:{mode},...(viewport?{desktopPlatform:'windows',viewport}:{})});
 if(!layouts){
  await journey('385-discover-browse',async p=>{
    const orig=await order(p);assert.equal(orig.length,12);
    await nav(p,'图文卡片');await settle(p);assert.deepEqual(await order(p),orig);
    assert.ok((await stats(p)).reads>0);assert.equal((await stats(p)).opens,0);
    await nav(p,'换一批');assert.equal((await order(p)).length,4);await nav(p,'换一批');
    await p.getByText('当前缓存的 16 个项目已逛完一轮').first().waitFor();
    await nav(p,'从头再看');await nav(p,'紧凑列表');assert.deepEqual(await order(p),orig);
    assert.deepEqual((await stats(p)).counts,[0,0,0,0])
  });
  for(const [i,mode] of ['normal','offline'].entries()){
   await journey((386+i)+'-discover-undo-'+mode,async p=>{
    await start(p,nav);await nav(p,'图文卡片');await settle(p);
    const root=box(p);const list=await order(p);
    await root.evaluate(el=>el.scrollTop=735);await settle(p);
    const follow=p.getByLabel('补充要求',{exact:true});await follow.fill('只留有现成安装包的');
    await root.evaluate(el=>el.scrollTop=735);
    await root.getByRole('button',{name:'追加条件'}).evaluate(el=>el.click());
    await button(p,'撤销上一步条件').waitFor();await p.waitForFunction(()=>!!window.lateProof);
    await button(p,'移除条件 有现成安装包').waitFor();
    assert.equal((await order(p))[0].includes('B-tool'),true);
    await nav(p,'紧凑列表');
    const base=await stats(p);
    assert.deepEqual(base.counts,[2,2,1,2]);assert.equal(base.models[1].text,'只留有现成安装包的');
    assert.ok(!JSON.stringify(base.models[1].previous).includes('私人原句'));
    assert.ok(!JSON.stringify(base.searchTerms).includes('私人原句'));
    await p.evaluate(()=>{window.discover.star='2';window.discover.local.push('4')});
    if(mode==='offline')await p.context().setOffline(true);
    await p.clock.install();await nav(p,'撤销上一步条件');
    await p.evaluate(()=>window.lateProof());await p.clock.fastForward(3605000);
    await p.waitForFunction(()=>window.discover.finished);await settle(p);
    assert.deepEqual((await stats(p)).counts,base.counts);
    assert.deepEqual(await order(p),list);assert.equal(await button(p,'图文卡片').getAttribute('aria-pressed'),'true');
    assert.ok(await root.evaluate(el=>Math.abs(el.scrollTop-735)<25));
    assert.equal(await button(p,'撤销上一步条件').count(),0);
    await root.getByText('已在资料库',{exact:false}).first().waitFor();await root.getByText('已在本机收集',{exact:false}).first().waitFor();
    await nav(p,'收集');await nav(p,'发现');assert.deepEqual(await order(p),list);assert.deepEqual((await stats(p)).counts,base.counts);
   },mode);
  }
  for(const [i,mode] of ['off','broken'].entries()){
   await journey((388+i)+'-discover-'+mode,async p=>{
    await nav(p,'中文找工具');await input(p);
    await p.getByText(i?/AI 请求已发出/:/本次没有调用 AI/).first().waitFor();
    await nav(p,'确认关键词并搜 GitHub');
    const text=p.getByPlaceholder(/搜开源项目或关键词/);assert.equal(await text.inputValue(),'');
    await text.fill('public editor');await nav(p,'搜索');
    assert.deepEqual((await stats(p)).searchTerms,['public editor']);
    assert.deepEqual((await stats(p)).counts,[i,0,0,i]);
   },mode)
  }
  await journey('390-discover-retry',async p=>{
   await nav(p,'中文找工具');await input(p);await nav(p,'按当前条件重新搜索');await box(p).locator('article').first().waitFor();
   assert.deepEqual((await stats(p)).counts,[1,2,0,1]);
   await nav(p,'移除条件 离线可用');assert.equal(await button(p,'移除条件 离线可用').count(),0);
   assert.deepEqual((await stats(p)).counts,[1,2,0,1]);
  },'retry');
  await journey('391-discover-sort',async p=>{
    await start(p,nav);await p.waitForFunction(()=>!!window.lateProof);
    const before=await order(p);
    await box(p).evaluate(el=>el.scrollTop=880);await p.evaluate(()=>window.lateProof());
    await button(p,'应用新排序').waitFor();assert.deepEqual(await order(p),before);
    await nav(p,'应用新排序');assert.notDeepEqual(await order(p),before);
    assert.equal(await box(p).evaluate(el=>el.scrollTop),0);
  },'sort');
  await journey('392-discover-detail',async p=>{
    await start(p,nav);await nav(p,'图文卡片');await p.locator('[data-public-search] [data-reading]').first().click();
    await p.getByText('Public test',{exact:true}).waitFor();await nav(p,'返回列表');
    assert.deepEqual((await stats(p)).counts,[1,1,0,1]);assert.equal((await stats(p)).opens,1);
    await box(p).getByText('已在账号收集箱',{exact:true}).first().waitFor()
  },'owned')
 }
 for(const [i,[width,height]] of [[720,560],[480,373],[853,547],[1280,820]].entries()){
  await journey((393+i)+'-discover-layout-'+width,async p=>{
    await start(p,nav);await nav(p,'图文卡片');await settle(p);
    const inside=await box(p).evaluate(el=>el.scrollWidth<=el.clientWidth+1&&[...el.querySelectorAll('article')].every(a=>a.scrollWidth<=a.clientWidth+1));
    assert.ok(inside);assert.equal(await p.locator('.discovery-cover').first().evaluate(el=>el.offsetHeight),148);
    await p.locator('.discovery-cover').first().scrollIntoViewIfNeeded();
  },'',{width,height})
 }
}
