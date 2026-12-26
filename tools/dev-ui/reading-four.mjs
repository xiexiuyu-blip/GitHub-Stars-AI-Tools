import assert from 'node:assert/strict';
import {join} from 'node:path';
import {readFileSync} from 'node:fs';
import {button,settle} from './flow-helpers.mjs';
import {startBackend} from './local-rework.mjs';
import {readingEntry} from './reading-entry.mjs';
import {verifyReading} from './reading-proof.mjs';
import {readingFixture} from './reading-fixture.mjs';

const dir=new URL('../../apps/desktop/src/test/reading/',import.meta.url);
const samples=JSON.parse(readFileSync(new URL('b4_devil_markdown_manifest.json',dir))).fixtures.map(f=>readFileSync(new URL(f.file,dir),'utf8'));
const dialog=p=>p.getByRole('dialog',{name:'站内项目说明'});
const info=p=>p.evaluate(()=>window.reader);
const article=p=>dialog(p).locator('.reader-text');
async function open(p){
  await p.locator('main [data-reading]:visible').first().click();
  await article(p).or(p.locator('details').filter({hasText:'看报错细节'})).first().waitFor();
  if(!await article(p).isVisible())throw new Error((await p.locator('details').first().textContent()).slice(0,800));
}
async function checkCopy(p,language,expected){
  const code=dialog(p).locator('.reader-code').filter({has:p.locator('.language-'+language)}).last();
  assert.equal(await code.locator('code').textContent(),expected);
  await button(code,'复制代码').click();
  await button(code,'已复制').waitFor();
  assert.equal(await p.evaluate(()=>navigator.clipboard.readText()),expected);
}
const zh=p=>button(dialog(p),'中文阅读').click();
const start=p=>button(dialog(p),'开始分段翻译').click();
const back=p=>button(dialog(p),'返回列表').click();
const paid=p=>dialog(p).getByText(/^全文已译/).first().waitFor();
async function first(p){
 await zh(p);await start(p);await article(p).getByText(/公开说明/).first().waitFor();
}
export async function runReadingFour({run,nav,find,output,entryOnly=false},proofOnly=false){
 const {backend,close}=startBackend();
 const journey=async(name,test,prepareData={})=>{
   await backend('start',{guest:!!prepareData.guest});await backend('reader_seed',{origin:prepareData.mode==='origin'});
   await run(name,async p=>{
     const outside=[];
     p.on('request',req=>{if(/^https:/.test(req.url()))outside.push(req.url())});
     if(prepareData.guest)await nav(p,'先去收集');
     try{await test(p)}catch(e){
       console.log(name,e.message.slice(0,180),e.stack.split('reading-four.mjs:')[1]?.slice(0,8));
       throw e;
     }
     assert.deepEqual(outside,[],'禁止绕开后端加载资源');
     await p.screenshot({path:join(output,name+'.png')});
     return info(p)
   },{backend,permissions:['clipboard-read','clipboard-write'],prepare:readingFixture,prepareData,welcome:!!prepareData.guest});
 };
 try{
   if(proofOnly)return await verifyReading({journey,open,dialog,article,back,zh,start,paid,info,output});
   await readingEntry({journey,open,dialog,back,info,nav,output});
   if(entryOnly)return;
   for(const [i,page] of ['今日','资料库','找方案','收集','发现'].entries()){
     await journey((353+i)+'-read-tail-'+i,async p=>{
       if(i===2)await find(p);
       else if(i)await nav(p,page);
       await open(p);
       const r=await info(p);assert.equal(r.n,samples[4].length);
       await checkCopy(p,'bash','npx fox-verify-tail --marker FSL_READ01_TAIL_MARKER_SEG_FINAL --strict\n');
       assert.ok((await article(p).textContent()).includes('FSL_READ01_TAIL_MARKER_SEG_FINAL'));
       await zh(p);assert.ok((await dialog(p).innerText()).includes('按阅读进度分段发送'));
       await button(dialog(p),'只读原文').click();
       assert.equal((await info(p)).sends,0);
       const scroll=()=>dialog(p).locator('.reader-content').evaluate(el=>el.scrollTop);
       const before=await scroll();assert.ok(before>0,'末段未滚入视口');
       await back(p);await open(p);
       assert.ok(await scroll()>0,'重开位置丢失');assert.equal((await info(p)).sends,0);
     })
   }
   await journey('358-read-alerts-code',async p=>{
     await open(p);await first(p);await paid(p);
     assert.deepEqual(await article(p).locator('blockquote').evaluateAll(nodes=>nodes.map(n=>n.dataset.alert)),['NOTE','TIP','IMPORTANT','WARNING','CAUTION']);
     const text=await article(p).textContent();
     assert.ok(text.includes('~/.config/foxflow/settings.toml')&&text.includes('~/.agents/skills/foxflow'));
     const block=(lang,quote='')=>samples[0].split('\x60\x60\x60'+lang+'\n')[1].split(quote+'\x60\x60\x60')[0].split('\n').map(line=>line.slice(quote.length)).join('\n');
     await checkCopy(p,'bash',block('bash','> '));await checkCopy(p,'mermaid',block('mermaid'));
   },{fixture:0});
   await journey('359-read-anchors',async p=>{
     await open(p);
     for(const pass of [0,1,2]){
       if(pass===1){await first(p);await paid(p)}
       if(pass===2)await button(dialog(p),'原文').click();
       for(const slug of ['installation','installation-1','configuration','configuration-1','configuration-2','api_v2_options']){
         assert.equal(await article(p).locator('#'+slug).count(),1,slug);
       }
       for(const slug of ['installation-1','user-content-faq-legacy']){
         await article(p).locator('a[href="#'+slug+'"]').click();
         await p.waitForFunction(slug=>{
           const el=document.querySelector('.reader-text [id$="'+slug+'"]');
           const root=document.querySelector('.reader-content').getBoundingClientRect();
           return el&&el.getBoundingClientRect().top>=root.top&&el.getBoundingClientRect().top<=root.bottom;
         },slug).catch(async e=>{throw Error(slug+' '+await article(p).locator('[id]').evaluateAll(ns=>JSON.stringify(ns.map(n=>[n.id,n.getBoundingClientRect().top]))))});
       }
     }
     assert.equal((await info(p)).sends,1);
   },{fixture:1});
   await journey('360-read-images',async p=>{
     await open(p);
     await p.waitForFunction(()=>document.querySelector('.reader-aside [style*="blob:"]')&&document.querySelector('.reader-aside img')?.naturalWidth>0);
     for(const image of await article(p).locator('.reader-image').all())await image.scrollIntoViewIfNeeded();
     await settle(p);
     const r=await info(p);
     assert.ok(r.images.includes('/fixture/cover/trunk/docs/assets/demo(1).png'),JSON.stringify(r.images));
     assert.ok(r.images.includes('/fixture/cover/trunk/images/arch%20diagram%20(dark).webp'),JSON.stringify(r.images));
     assert.ok(r.images.some(v=>v.includes('hero-light')));
     assert.ok(r.images.every(v=>!v.includes('should_not')&&!v.includes('inline_html')));
     assert.equal(await dialog(p).locator('img:not([src^="blob:"]),[srcset]').count(),0);
     const before=r.images.length;await zh(p);await button(dialog(p),'原文').click();await settle(p);
     assert.equal((await info(p)).images.length,before);
   },{fixture:2});
   await journey('361-read-fake-markers',async p=>{
     await open(p);await p.evaluate(()=>window.reader.broken=true);
     await zh(p);await start(p);await button(dialog(p),'重试本段').waitFor();
     assert.equal(await article(p).locator('script').count(),0);
     assert.equal(await article(p).locator('a[href*="evil"]').count(),0);
     await p.evaluate(()=>window.reader.broken=false);
     await button(dialog(p),'重试本段').click();await paid(p);
     const text=await article(p).textContent();
     for(const literal of ['⟦INL_9999⟧','K','İ','ẞ','👩🏽‍💻','unclosed-fence-test'])assert.ok(text.includes(literal),literal);
     assert.ok(await article(p).locator('table').evaluate(el=>el.querySelector('td').getBoundingClientRect().width>65));
     assert.equal((await info(p)).sends,2)
   },{fixture:3});
   await journey('362-read-until-tail',async p=>{
     await open(p);await first(p);await settle(p);
     const r=await info(p);assert.ok(r.sends>=1&&r.sends<=2);
     for(let i=0;i<r.total;i++){
       const progress=dialog(p).locator('.reader-progress');
       await progress.filter({hasText:/继续翻译下文|全文已译/}).waitFor();
       const done=await progress.getByText(/^全文已译/).count()>0||(await progress.innerText()).startsWith('全文已译');
       if(done)break;
       const prev=(await info(p)).requests.length;
       await progress.getByRole('button',{name:/继续翻译下文/}).click();
       await p.waitForFunction(n=>window.reader.requests.length>n,prev);
       await settle(p);
     }
     await paid(p);assert.ok((await info(p)).sends<=r.total);
     await checkCopy(p,'bash','npx fox-verify-tail --marker FSL_READ01_TAIL_MARKER_SEG_FINAL --strict\n');
     const sent=(await info(p)).sends;
     await button(dialog(p),'重新翻译').click();await button(dialog(p),'取消').click();
     await back(p);await p.evaluate(()=>window.reader.offline=true);await open(p);await paid(p);
     assert.match(await dialog(p).innerText(),/当前处于离线状态/);
     assert.equal((await info(p)).sends,sent);
   });
   for(const [i,mode] of ['direct','pending','reject'].entries()){
     await journey((363+i)+'-read-star-'+mode,async p=>{
       await nav(p,'发现');await open(p);await first(p);
       const root=dialog(p).locator('.reader-content');
       await root.evaluate(el=>el.scrollTop=1750);
       const b=await info(p);
       await button(dialog(p),'在 GitHub 收藏').click();await button(dialog(p),'取消').click();
       assert.equal((await info(p)).puts,0);
       await button(dialog(p),'在 GitHub 收藏').click();await button(dialog(p),'确认收藏').click();
       if(mode==='reject'){
         await dialog(p).getByText('收藏未完成，请重试。').waitFor();assert.equal(await dialog(p).getByText('我的状态').count(),0);return;
       }
       if(mode==='pending'){
         await dialog(p).getByText('GitHub 已收藏，本机还没同步完成。').waitFor();
         assert.equal(await dialog(p).getByText('我的试用记录').count(),0);
         await button(dialog(p),'补本机同步').click();
       }
       await dialog(p).getByText('已加入资料库').waitFor();
       const trial=dialog(p).getByRole('region',{name:'我的试用记录'});
       await trial.waitFor();
       assert.ok(await root.evaluate(el=>el.scrollTop>1400));
       await button(dialog(p),'在用').click();
       await button(trial,'记试用结论 / 加标签').click();
       await trial.getByLabel('我的试用结论').fill('本机验收试用记录');
       await button(trial,'保存').click();await trial.getByText('本机验收试用记录').waitFor();
       await back(p);await open(p);await trial.getByText('本机验收试用记录').waitFor();
       assert.equal(await button(dialog(p),'在用').getAttribute('aria-pressed'),'true');
       const r=await info(p);
       assert.deepEqual([r.puts,r.repairs,r.sends],[1,i,b.sends]);
     },{mode})
   }
   await journey('366-read-guest',async p=>{
     await nav(p,'发现');await open(p);
     assert.equal(await button(dialog(p),'在 GitHub 收藏').count(),0);
     await button(dialog(p),'先放进收集箱').click();await button(dialog(p),'已放进收集箱').waitFor();
     await first(p);await paid(p);
   },{fixture:1,guest:true});
   await journey('367-read-budget',async p=>{
     await open(p);await zh(p);await button(dialog(p),'去开启按需额度').waitFor();
     assert.equal(await button(dialog(p),'开始分段翻译').count(),0);
     await button(dialog(p),'去开启按需额度').click();
     await p.getByText('按需 AI 额度（按滚动 24 小时计）',{exact:true}).waitFor();
     assert.equal((await info(p)).sends,0);
   },{limit:0});
   await journey('368-read-visible',async p=>{
     await nav(p,'发现');await button(p,'中文阅读').click();
     await button(p,'翻译当前可见简介').waitFor();await p.waitForTimeout(370);
     assert.equal((await info(p)).sends,0);
     await button(p,'翻译当前可见简介').click();await button(p,'原文').click();
     await p.waitForTimeout(350);assert.equal((await info(p)).sends,0);
     await button(p,'中文阅读').click();await button(p,'翻译当前可见简介').click();
     await p.getByText('中文译文',{exact:true}).first().waitFor();
     await p.getByText('正在翻译可见简介…',{exact:true}).waitFor({state:'hidden'});
     const r=await info(p);assert.ok(r.requests.every(n=>n<=8)&&r.sends>0);
     await nav(p,'今日');await nav(p,'发现');assert.equal((await info(p)).sends,r.sends)
   },{mode:'list'});
   await journey('369-read-clear',async p=>{
     await open(p);await first(p);await paid(p);await back(p);
     await nav(p,'设置');await button(p,'外观与关于').click();
     await button(p,'清空阅读译文缓存').click();await button(p,'确认清空译文缓存').click();
     await p.getByText('已清空阅读译文缓存').first().waitFor();
     await nav(p,'今日');await open(p);await button(dialog(p),'开始分段翻译').waitFor();
     assert.equal((await info(p)).sends,1)
   },{fixture:1});
   await journey('370-read-late',async p=>{
     await open(p);await zh(p);await p.evaluate(()=>window.reader.hold=true);
     await start(p);await p.waitForFunction(()=>window.releaseReading!==undefined);
     await button(dialog(p),'原文').click();await back(p);
     await p.evaluate(()=>window.releaseReading());await nav(p,'资料库');
     assert.equal(await dialog(p).count(),0);assert.equal((await info(p)).sends,1)
   },{fixture:0});
 }finally{await close()}
}
