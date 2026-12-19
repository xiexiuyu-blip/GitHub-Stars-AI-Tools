// 同一构建的独立冷页面与热操作。只向本机构建提供合成数据。
import path from 'node:path';
import { createRequire } from 'node:module';
import { writeFile } from 'node:fs/promises';
import assert from 'node:assert/strict';
const { chromium } = createRequire(import.meta.url)(process.env.FSL_PLAYWRIGHT_PATH || 'playwright');
const { installFixture } = await import(path.resolve('tools/dev-ui/acceptance-fixture.js'));
const browser = await chromium.launch({ channel: process.env.FSL_BROWSER_CHANNEL, args: ['--enable-precise-memory-info'] });
const dist = path.resolve('apps/desktop/dist');
const output = process.argv[2];
const results = { browser: browser.version(), seed: 17, samples: [] };
function prepare(n) {
  const f=window.__FSL_ACCEPTANCE__, host=window.__TAURI_INTERNALS__, orig=host.invoke;
  const base=f.items[0];
  f.items.splice(0,f.items.length,...Array.from({length:n},(_,i)=>({...base,
    id:'perf:'+i, accountId:'1',fullName:'org'+(i%17)+'/tool-'+(i===4?3:i),htmlUrl:'https://example.invalid/'+i,
    hasCard:i%4!==0,oneLiner:i%4===0?'':'中文工具 '+(i%3)+' English',title:'工具 '+i%17,
    readmeExcerpt:i%25===0?'测试说明 README '.repeat(250):null})));

  const p=window.probe={ calls:[], commits:0, sync:0, today:false, query:null };
  host.invoke=async(command,args)=>{
    const log={command};
    if(!command.startsWith('plugin:'))p.calls.push(log);
    const out=await orig(command,args);
    if(command==='list_repositories') {
      const {offset,limit}=args.request;
      const items=f.items.slice(offset,offset+limit);
      log.rows=items.length;
      return {items,offset,limit,totalCount:f.items.length};
    }
    if(command==='list_library_view') {
      log.rows=out.items.length;
      p.query=args.filters.keyword||'';
      p.offset=args.filters.offset||0;
      p.total=out.totalCount;
      p.first=out.items[0]?.fullName;
      p.commits++;
    }
    if(command==='get_repository_annotation')return {noteMarkdown:'',readingStatus:'unread'};
    if(command==='get_today_view'){out.weekNew=out.weekNew.slice(0,60);p.today=true;}
    return out;
  };
  const delegate=host.invoke;
  host.invoke=async(command,args)=>{
    if(command==='sync_github_stars'){
      const item={...base,accountId:'1',id:'fixture:sync', fullName:'org/new-'+p.sync++};
      if(f.items.length) f.items[0]=item; else f.items.push(item);
      p.start=performance.now();
    }
    return delegate(command,args);
  };
}
const fnButton=(page,name)=>page.getByRole('button',{name,exact:true}).first();
async function measure(page,kind,round,check,param,start=0) {
  await page.waitForFunction(check,param,{timeout:10000});
  return await page.evaluate(async ({kind,round,start})=>{
    await new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve)));
    const p=window.probe;
    const ms=performance.now()-(kind==='sync'?p.start:start);
    const calls=p.calls.splice(0);
    const reads=c=>calls.filter(r=>r.command===c);
    const sum=c=>reads(c).reduce((n,v)=>n+(v.rows||0),0);
    return {kind,round,ms,heap:performance.memory.usedJSHeapSize,ipc:calls.length,
      legacyCalls:reads('list_repositories').length,legacyRows:sum('list_repositories'),
      pageCalls:reads('list_library_view').length,pageRows:sum('list_library_view')};
  },{kind,round,start});
}
async function start(page) {
  return await page.evaluate(()=>{window.probe.calls=[];return performance.now()});
}
try{
 for (const size of [0,100,1000,10000]){
  const group={size,cold:[],hot:[]};
  results.samples.push(group);
  for(let i=0;i<5;i++){
    const context=await browser.newContext({viewport:{width:1400,height:900}});
    await context.route('**/*',async route=>{
      const url=new URL(route.request().url());
      const file=path.resolve(dist,'.'+(url.pathname==='/'?'/index.html':url.pathname));
      if(url.origin!=='http://127.0.0.1'||!file.startsWith(dist+path.sep))return route.abort();
      await route.fulfill({path:file});
    });
    await context.addInitScript({content:'('+installFixture+')("perf-sync-sample");('+prepare+')('+size+');'});
    const page=await context.newPage();
    page.on('pageerror',e=>{throw e});
    try {
    page.setDefaultTimeout(10000);
    await page.goto('http://127.0.0.1/');
    group.cold.push(await measure(page,'cold',i,n=>{
      const el=n?document.querySelector('[data-repo-id="perf:0"]'):[...document.querySelectorAll('button')].find(b=>b.textContent.trim().endsWith('资料库'));
      if(!el||!window.probe.today)return false;
      const b=el.getBoundingClientRect();return !!b.width && el.contains(document.elementFromPoint(b.left+b.width/2,b.top+b.height/2));
    },size));
    if(i===4){
      await page.getByRole('button',{name:/资料库$/}).first().click();
      const input=page.getByRole('textbox',{name:'搜索资料库'});
      await input.waitFor();
      await page.waitForFunction(()=>window.probe.query==='');
      for(let round=-1;round<30;round++){
        const target='tool-'+(size?size-1:0);
        let t=await start(page);
        await input.fill(target);
        const search=await measure(page,'search',round,({target,size})=>{
          const p=window.probe;
          return p.query===target && (size ? p.total===1 && document.querySelector('b[title$="/'+target+'"]') : p.total===0);
        },{target,size},t);
        await input.fill('');
        await page.waitForFunction(()=>window.probe.query==='');
        const measurements=[search];
        if(size>80){
          const btn=fnButton(page,'加载更多');
          await btn.scrollIntoViewIfNeeded();
          t=await start(page); await btn.click();
          const next=await measure(page,'next',round,()=>window.probe.offset===80&&document.querySelector('b[title$="/tool-80"]'),null,t);
          assert.equal(next.pageRows,Math.min(size-80,80));
          measurements.push(next);
        }
        await start(page);
        await fnButton(page,'同步').click();
        const sync=await measure(page,'sync',round,index=>document.querySelector('b[title="org/new-'+index+'"]'),round+1);
        assert(sync.pageCalls>0);
        measurements.push(sync);
        if(!size)await page.evaluate(()=>{window.__FSL_ACCEPTANCE__.items.splice(0)});
        if(round>=0)group.hot.push(...measurements);
      }
    }
    }catch(e){console.log(await page.evaluate(()=>[document.body.innerText.slice(0,600),window.probe?.query,window.probe?.offset,window.probe?.total,window.probe?.first,window.probe?.calls.slice(-6)]));throw e;}
    await context.close();
  }
  await writeFile(output,JSON.stringify(results,null,2));
  console.log('browser',size,group.cold.length,group.hot.length);
 }
}finally{await browser.close()}
