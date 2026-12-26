import {join} from 'node:path';
import assert from 'node:assert/strict';
import {button,settle} from './flow-helpers.mjs';

// 比对真实 Rust 回包与清洗后挂接的每个可见文字节点。只出现进度文案不算成功。
async function compare(p,article,skip=0){
 const data=await article(p).evaluate(root=>{
   const {doc,patches}=window.readingProof;
   return doc.segments.map(s=>{
     const words=Array.from(root.querySelectorAll('[data-reading-segment="'+s.id+'"]'));
     const visible=words.filter(el=>el.getClientRects().length&&getComputedStyle(el).visibility==='visible');
     return {expected:s.slots.map(slot=>patches[s.id]?.[slot.id]),actual:visible.map(el=>el.innerText)};
   });
 });
 assert.ok(data.length>skip);
 for(const [i,row] of data.entries()){
   if(i<skip){assert.deepEqual(row.actual,[]);continue}
   assert.ok(row.expected.length&&row.expected.every(x=>typeof x==='string'&&x.includes('公开说明')));
   assert.deepEqual(row.actual,row.expected,'第 '+(i+1)+' 段的实际译文与后端不符');
 }
 const count=data.reduce((n,row)=>n+row.actual.length,0);
 await p.evaluate(n=>window.reader.mounted=n,count);
 return count;
}

export async function verifyReading({journey,open,dialog,article,back,zh,start,paid,info,output}){
 async function finish(p){
   const progress=dialog(p).locator('.reader-progress');
   for(let i=0;i<=(await info(p)).total;i++){
     await progress.filter({hasText:/继续翻译下文|全文已译|本段暂显示原文|段保留原文/,hasNotText:'正在翻译第'}).waitFor();
     const next=progress.getByRole('button',{name:/继续翻译下文/});
     if(!await next.count())break;
     const count=(await info(p)).requests.length;
     await next.click();
     await p.waitForFunction(n=>window.reader.requests.length>n,count);await settle(p);
   }
 }
 for(let i=0;i<14;i++){
   const fixture=i<9?i+5:i-9;
   await journey((410+i)+'-visible-translation-'+i,async p=>{
     await open(p);
     const structure=()=>article(p).evaluate(el=>Array.from(el.querySelectorAll('a,h1,h2,h3,pre,del,input')).map(x=>[x.tagName,x.id,x.getAttribute('href'),x.tagName==='PRE'?x.textContent:'',x.checked]));
     const original=await structure();
     await zh(p);await start(p);await finish(p);await paid(p);
     const n=await compare(p,article);
     assert.deepEqual(await structure(),original);
     if(i===2){
       assert.equal(await article(p).locator('h1#guide').innerText(),'公开说明0');
       assert.equal(await article(p).locator('del').innerText(),'公开说明1');
       assert.equal(await article(p).locator('p').innerText(),'公开说明1公开说明2');
       assert.equal(n,3);
       await p.screenshot({path:join(output,'412-first-translation.png')});
     }
     if(i===11)assert.equal(n,14,'图片说明和含空格的路径不得计入正文');
     const sends=(await info(p)).sends;
     assert.equal(sends,(await info(p)).total);
     await back(p);await p.evaluate(()=>window.reader.offline=true);
     await open(p);await paid(p);
     assert.equal(await compare(p,article),n);
     assert.deepEqual(await structure(),original);
     assert.equal((await info(p)).sends,sends);
   },{fixture,mode:'proof'});
 }
 for(const [i,name] of ['432-bare-links','433-early-footnote','444-link-across-events','445-link-query-email'].entries()){
   await journey(name,async p=>{
     await open(p);
     const root=article(p);
     const structure=()=>root.evaluate(el=>Array.from(el.querySelectorAll('a,pre,code,h1,sup,li[id]'),e=>
        [e.tagName,e.id,e.getAttribute('href'),e.matches('a,code,pre')?e.textContent:'']));
     const original=await structure();
     const check=async()=>{
       assert.deepEqual(await structure(),original);
       const visible=await root.evaluate(el=>Array.from(el.querySelectorAll('[data-reading-slot]'),e=>[e.dataset.readingSlot,e.innerText,!!e.getClientRects().length]));
       const expected=await p.evaluate(()=>Object.entries(window.readingProof.patches.seg_0001));
       assert.ok(expected.length>=4);
       assert.deepEqual(visible.map(([id,text])=>[id,text]).sort(),expected.sort());
       assert.ok(visible.every(([,text,shown])=>shown&&text.includes('公开说明')));
       assert.match(await root.locator('h1').first().innerText(),/公开说明/);
       if(i===3){
         const links=original.filter(x=>x[0]==='A').map(x=>x.slice(2));
         const query='https://example.org/data_file?use_proxy=yes&mode=safe_test';
         assert.deepEqual(links,[['https://example.net/foo_bar','https://example.net/foo_bar'],[query,query],['http://www.example.org/docs_for_users','www.example.org/docs_for_users'],['mailto:first_last+team@example.org','first_last+team@example.org']]);
         assert.equal(visible.length,7);
         assert.match(await root.locator('p').last().innerText(),/公开说明\d+ https:\S+, 公开说明\d+ www\.\S+ 公开说明\d+ first_last\+team@example\.org 公开说明/);
       }else if(i){
         if(i===2){
           assert.equal(visible.length,7);
           const address='https://example.net/wiki/Guide_(intro)';
           assert.ok(original.some(([tag,,href,text])=>tag==='A'&&text===address&&href===address));
           assert.match(await root.locator('p').first().innerText(),/公开说明\d+ https:\S+_\(intro\), 公开说明/);
           assert.equal(await root.locator('code').innerText(),'echo done');
           assert.match(await root.locator('h2').first().innerText(),/公开说明/);
         }
         assert.match(await root.locator('li[id]').innerText(),/公开说明/);
         assert.match(await root.locator('p').filter({has:p.locator('sup')}).innerText(),/公开说明/);
       }else{
         const links=original.filter(x=>x[0]==='A').map(x=>x.slice(2));
         assert.deepEqual(links,[['https://example.com/docs','https://example.com/docs'],['http://example.org/a(b)','http://example.org/a(b)'],['http://www.example.net/help','www.example.net/help'],['mailto:dev+read@example.org','dev+read@example.org']]);
         assert.equal(await root.locator('pre').innerText(),'curl https://example.org/demo\n');
         assert.equal(await root.locator('code').first().innerText(),'run --help');
         assert.match(await root.locator('p').first().innerText(),/公开说明\d+ https:\/\/example.com\/docs 公开说明/);
         assert.match(await root.locator('p').nth(1).innerText(),/\(http:\/\/example.org\/a\(b\)\), .*www\.example\.net\/help! .*dev\+read@example\.org\./);
       }
       await p.evaluate(data=>Object.assign(window.reader,data),{original,visible});
     };
     await zh(p);
     assert.equal(await dialog(p).getByText(/段保留原文/).count(),0,await dialog(p).locator('.reader-progress').innerText());
     await start(p);await paid(p);await check();
     await p.screenshot({path:join(output,name+'-translated.png')});
     await back(p);await p.evaluate(()=>window.reader.offline=true);await open(p);await paid(p);await check();
     assert.equal((await info(p)).sends,1);
   },{fixture:14+i,mode:'proof'});
 }
 await journey('424-unmapped-keeps-original' ,async p=>{
   await open(p);await zh(p);
   await dialog(p).getByText(/段保留原文/).first().waitFor();
   assert.equal(await button(dialog(p),'开始分段翻译').count(),0);
   assert.equal(await dialog(p).getByText(/^全文已译/).count(),0);
   assert.equal(await article(p).locator('del').innerText(),'Do not use the old method');
   assert.equal((await info(p)).sends,0);
 },{fixture:7,mode:'proof-gap'});
 await journey('425-partial-continues',async p=>{
   await open(p);await zh(p);
   await p.evaluate(()=>window.reader.broken=true);await start(p);
   await button(dialog(p),'重试本段').waitFor();
   await p.evaluate(()=>window.reader.broken=false);
   await finish(p);
   const r=await info(p);
   assert.equal(r.sends,r.total);
   assert.equal(await dialog(p).getByText(/^全文已译/).count(),0);
   await compareOriginalFirst(p);
   await p.screenshot({path:join(output,'425-first-failed.png')});
   await button(dialog(p),'重试本段').click();await paid(p);
   await compare(p,article);
   assert.equal((await info(p)).sends,r.total+1);
 },{fixture:4,mode:'proof'});
 async function compareOriginalFirst(p){
   const first=article(p).locator('[data-reading-segment="seg_0001"]');
   assert.ok(await first.count());
   assert.ok(!(await first.first().innerText()).includes('公开说明'));
   assert.equal(await article(p).locator('[data-reading-segment="seg_0002"]').first().innerText().then(t=>t.includes('公开说明')),true);
   await button(dialog(p),'重试本段').waitFor();
 }
}
