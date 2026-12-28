import assert from 'node:assert/strict';
import {join} from 'node:path';
import {button,settle} from './flow-helpers.mjs';

export async function readingEntry({journey,open,dialog,back,info,nav,output}){
 const trial=p=>dialog(p).getByRole('region',{name:'我的试用记录'});
 const inspect=async(p,name)=>{
   await p.locator('main [data-reading="'+name+'"]:visible').first().click();
   await dialog(p).locator('.reader-text').waitFor();
 };
 const star=async p=>{
   await button(dialog(p),'在 GitHub 收藏').click();
   await button(dialog(p),'确认收藏').click();
 };
 const add=async(p,name)=>{
   await inspect(p,name);await star(p);await trial(p).waitFor();
 };
 const fixture={fixture:5,mode:'origin'};
 await journey('439-reading-matched-sources',async p=>{
   await nav(p,'发现');await add(p,'fox/canonical');
   const root=dialog(p);
   await root.getByText('已加入资料库').waitFor();
   await root.getByText('本机收集记录').waitFor();
   for(const text of ['本机对账origin','https://example.org/posts/origin','https://github.com/fox/canonical']){
     await root.getByText(text,{exact:true}).first().waitFor();
   }
   assert.equal(await button(root.getByText('本机对账origin',{exact:true}).locator('..'),'查看原帖').count(),1);
   await p.evaluate(text=>window.reader.origins=text,await root.locator('.reader-aside').innerText());
   assert.equal((await info(p)).puts,1);
 },fixture);
 await journey('440-reading-tags-refresh',async p=>{
   await nav(p,'发现');await add(p,'fox/canonical');await back(p);
   await nav(p,'资料库');
   await p.locator('[data-repo-id="1:42"]').click();
   await inspect(p,'fox/canonical');await trial(p).waitFor();
   const label='从阅读页标记';
   const detail=p.locator('main').getByRole('region',{name:'我的试用记录',exact:true});
   // 真实 SQLite 成功后扣住回执，强制先关阅读窗。编辑态本身已有标签文字。
   const hold=()=>p.evaluate(()=>{window.reader.delayTrial=true});
   const release=async()=>{
     await dialog(p).waitFor({state:'detached'});
     await p.waitForFunction(()=>!!window.releaseTrial);
     await p.evaluate(()=>window.releaseTrial());
   };
   await hold();
   await button(trial(p),'记试用结论 / 加标签').click();
   const entry=trial(p).getByLabel('添加个人标签',{exact:true});
   await entry.fill(label);await entry.press('Enter');await button(trial(p),'保存').click();
   await trial(p).getByText(label,{exact:true}).waitFor();await back(p);
   await release();
   const tag=p.getByRole('region',{name:'个人标签',exact:true}).getByTitle(label,{exact:true});
   await tag.waitFor();
   await detail.getByText(label,{exact:true}).waitFor();
   assert.match(await tag.innerText(),/1/);
   await tag.click();await p.waitForFunction(()=>window.reader.libraryReads.at(-1)?.tag);
   assert.deepEqual((await info(p)).libraryReads.at(-1).ids,['1:42']);
   await inspect(p,'fox/canonical');await button(trial(p),'编辑').click();
   await button(trial(p),'移除标签 '+label).click();await button(trial(p),'保存').click();
   await button(trial(p),'记试用结论 / 加标签').waitFor();await back(p);
   await tag.waitFor({state:'detached'});
   await p.waitForFunction(()=>!window.reader.libraryReads.at(-1)?.tag);
   await button(detail,'记试用结论 / 加标签').waitFor();

   // 只改结论也要同步。返回后新开的草稿不能被迟到回执替换。
   const note='阅读窗口只改了结论',draft='刚在资料库新写的草稿';
   await inspect(p,'fox/canonical');await button(trial(p),'记试用结论 / 加标签').click();
   await trial(p).getByLabel('我的试用结论').fill(note);await hold();
   await button(trial(p),'保存').click();await back(p);
   await button(detail,'记试用结论 / 加标签').click();
   const box=detail.getByLabel('我的试用结论');
   await box.fill(draft);await release();
   await p.waitForFunction(()=>window.reader.trialRefreshed);
   assert.equal(await box.inputValue(),draft);
   await button(detail,'取消').click();
   await detail.getByText(note,{exact:true}).waitFor();
   await tag.waitFor({state:'detached'});
 },fixture);
 for(const [i,mode] of ['timeout','repeat'].entries()){
   const name=(441+i)+'-reading-repair-'+mode;
   await journey(name,async p=>{
     await nav(p,'发现');await open(p);await star(p);
     const root=dialog(p),repair=button(root,'补本机同步');
     const first=mode==='timeout'?'收藏结果未确认，请补本机同步核对。':'首次同步失败，请稍后重试。';
     await root.getByText(first,{exact:true}).waitFor();
     assert.equal(await button(root,'在 GitHub 收藏').count(),0);
     if(mode==='timeout')assert.equal(await root.getByText(/GitHub 已收藏/).count(),0);
     await p.screenshot({path:join(output,name+'-first.png')});
     if(mode==='repeat'){
       await repair.click();await root.getByText('再次同步失败，请稍后重试。',{exact:true}).waitFor();
       assert.equal(await root.getByText(first,{exact:true}).count(),0);
     }
     assert.equal(await trial(p).count(),0);
     await repair.waitFor();assert.ok(await repair.isEnabled());
     await p.screenshot({path:join(output,name+'-retry.png')});
     await repair.click();await trial(p).waitFor();
     await root.getByText('已加入资料库').waitFor();
     assert.equal(await repair.count(),0);
     const r=await info(p);
     assert.deepEqual([r.puts,r.repairs,r.sends],[1,i+1,0]);
   },{mode,fixture:5});
 }
 await journey('443-reading-switch-records',async p=>{
   await nav(p,'发现');await add(p,'fox/canonical');
   await button(trial(p),'记试用结论 / 加标签').click();
   await trial(p).getByLabel('我的试用结论').fill('只属于第一项');await button(trial(p),'保存').click();
   await trial(p).getByText('只属于第一项').waitFor();await back(p);
   await add(p,'fixture/cover');
   assert.doesNotMatch(await dialog(p).innerText(),/只属于第一项|本机对账origin/);
   await button(trial(p),'记试用结论 / 加标签').click();
   await trial(p).getByLabel('我的试用结论').fill('只属于第二项');await button(trial(p),'保存').click();
   await trial(p).getByText('只属于第二项').waitFor();await back(p);
   await inspect(p,'fox/canonical');await trial(p).getByText('只属于第一项').waitFor();await settle(p);
   assert.doesNotMatch(await dialog(p).innerText(),/只属于第二项/);
   assert.equal((await info(p)).puts,2);
 },fixture);
}
