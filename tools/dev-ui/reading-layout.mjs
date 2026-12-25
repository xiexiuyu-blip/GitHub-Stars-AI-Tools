import assert from 'node:assert/strict';
import {join} from 'node:path';
import {readingFixture} from './reading-fixture.mjs';

export async function readingLayout({run,output}){
 let id=371;
 const cases=[[759,560],[760,560],[761,560],[899,620],[900,620],[901,620],[768,560],[853,547]];
 for(const [w,h] of [[720,560],[1280,820]])for(const scale of [1,1.25,1.5])cases.push([Math.round(w/scale),Math.round(h/scale),scale]);
 for(const [width,height,deviceScaleFactor=1] of cases){
  const name=id++ +'-read-layout-'+width+'-'+deviceScaleFactor*100;
  await run(name,async p=>{
   await p.evaluate(()=>document.fonts.ready);
   const bar=p.locator('.app-topbar');
   const check=async()=>{
     const sizes=await bar.evaluate(el=>{
       const boxes=['.app-search','.reading-language','.app-sync-button','.app-icon-button','.app-avatar'].map(sel=>el.querySelector(sel).getBoundingClientRect());
       return {client:el.clientWidth,scroll:el.scrollWidth,search:el.querySelector('.app-search-label').getBoundingClientRect().width,
       boxes:boxes.map(b=>[b.x,b.width,b.height,b.right]),inside:boxes.every((b,i)=>b.right<=innerWidth&&b.height>=24&&b.width>=24&&(!i||b.x>=boxes[i-1].right-0.5))};
     });
     assert.ok(sizes.inside&&sizes.search>=42&&sizes.scroll<=sizes.client+1,JSON.stringify(sizes));return sizes
   };
   const normal=await check();
   const search=bar.locator('.app-search');
   assert.equal(await search.getAttribute('aria-keyshortcuts'),'Control+K');
   assert.equal(await search.locator('kbd').isVisible(),width>760);
   for(const sel of ['.app-icon-button','.app-search','.app-sync-button'])await bar.locator(sel).first().click({trial:true});
   await p.keyboard.press('Control+k');await p.getByRole('combobox').waitFor();await p.keyboard.press('Escape');
   const trigger=bar.locator('.reading-trigger');
   assert.equal(await trigger.isVisible(),width<900);
   if(width<900){
     await trigger.focus();await p.keyboard.press('Enter');await p.keyboard.press('Escape');
     assert.ok(await trigger.evaluate(e=>document.activeElement===e));
     await trigger.click();
   }
   await bar.getByRole('button',{name:'中文阅读',exact:true}).click();
   if(width<900)await trigger.click();
   await bar.getByRole('button',{name:'暂停翻译',exact:true}).click();
   await bar.getByText(width<900?'译 · 暂停':'译文已暂停',{exact:true}).waitFor();
   const paused=await check();
   await bar.locator('.app-sync-button').click();
   await bar.getByRole('button',{name:'同步中',exact:true}).waitFor();
   const syncing=await check();
   assert.equal(await p.evaluate(()=>window.reader.sends),0);
   await p.screenshot({path:join(output,name+'.png')});
   return {normal,paused,syncing};
  },{prepare:readingFixture,prepareData:{mode:'layout'},desktopPlatform:'windows',deviceScaleFactor,viewport:{width,height}});
 }
}
