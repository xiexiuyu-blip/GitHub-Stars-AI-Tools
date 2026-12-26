import {startBackend} from './local-rework.mjs';
import {button,settle} from './flow-helpers.mjs';
import {join} from 'node:path';
import assert from 'node:assert/strict';

function prepare(){
 const api=window.__TAURI_INTERNALS__,raw=api.invoke;
 const audit=window.channels={search:0,ai:0,offline:false,ops:[]};
 api.invoke=async(cmd,args)=>{
   if(cmd==='open_reading'&&args.sourceRef.fullName==='example/media-7'&&!args.sourceRef.activeOnly){
     return window.captureIPC(cmd,{...args,private:true});
   }
   if(cmd==='discovery_channels'){
     const op=args.request.op;
     audit.ops.push(op);
     if(op==='refresh'||op==='preview')audit.search++;
     if(op==='draft')audit.ai++;
     return window.captureIPC(cmd,{...args,offline:audit.offline});
   }
   if(cmd==='list_discovery_marks')return window.captureIPC(cmd,args);
   return raw(cmd,args)
 }
}
const counts=p=>p.evaluate(()=>window.channels);
const rows=p=>p.locator('article[data-repo^="example/"]');
const form=p=>p.getByRole('dialog',{name:'发现频道表单'});
async function create(p,nav){
 await nav(p,'+ 新建频道');await form(p).getByLabel('频道名称').fill('媒体频道');
 await form(p).getByLabel('核心关键词').fill('media editor');
 await form(p).getByLabel('排除词').fill('paper');
 await nav(p,'预览结果');await form(p).getByText(/预览找到 20 个项目/).waitFor();
 await nav(p,'保存频道');await rows(p).first().waitFor();
 assert.equal(await rows(p).count(),12)
}
export async function channelsFive({run,nav,output},layoutOnly=false){
 const {backend,close}=startBackend();
 const journey=async(name,test,viewport)=>{
  await backend('start',{guest:false});
  await run(name,async p=>{
    await nav(p,'发现');await button(p,'+ 新建频道').waitFor();
    await test(p);
    await p.screenshot({path:join(output,name+'.png')});return counts(p)
  },{backend,prepare,...(viewport?{viewport,desktopPlatform:'windows'}:{})})
 };
 try{
 if(!layoutOnly){
  await journey('397-channel-manual',async p=>{
    await create(p,nav);
    await nav(p,'换一批');assert.equal(await rows(p).count(),8);
    await nav(p,'换一批');await nav(p,'从头再看');await nav(p,'管理频道');await nav(p,'编辑频道');
    await form(p).getByLabel('频道名称').fill('新名称');await nav(p,'保存频道');await button(p,'新名称').waitFor();
    assert.equal(await rows(p).count(),12);assert.equal((await counts(p)).search,1);
    await nav(p,'清空频道缓存');await p.getByText(/这个频道暂无项目/).waitFor();
    await nav(p,'刷新当前频道');await rows(p).first().waitFor();assert.equal((await counts(p)).ai,0);
    await nav(p,'删除频道');await nav(p,'取消');await nav(p,'删除频道');await nav(p,'确认删除');
    await button(p,'新名称').waitFor({state:'hidden'});await p.getByText('已删除频道「新名称」').first().waitFor();
  });
  await journey('398-channel-offline',async p=>{
    await create(p,nav);
    await p.reload();await p.getByRole('heading',{name:/验收数据/}).waitFor();
    await p.evaluate(()=>window.channels.offline=true);
    await nav(p,'发现');await nav(p,'媒体频道');await rows(p).first().waitFor();
    assert.equal((await counts(p)).search,0);
    await nav(p,'刷新当前频道');await p.getByText(/已保留上次快照/).waitFor();assert.equal(await rows(p).count(),12);
    await nav(p,'换一批');assert.equal(await rows(p).count(),8);
    assert.equal((await counts(p)).search,1);assert.equal((await counts(p)).ai,0);
    await nav(p,'换一批');await nav(p,'从头再看');
    const seventh=p.locator('article[data-repo="example/media-7"]');
    await seventh.locator('[data-reading]').first().click();
    await p.getByText(/项目公开身份已失效/).first().waitFor();await nav(p,'返回列表');
    await seventh.waitFor({state:'detached'});
    const names=()=>rows(p).evaluateAll(nodes=>nodes.map(n=>n.dataset.repo));
    const first=await names();
    await nav(p,'换一批');
    assert.deepEqual(first.concat(await names()),Array.from({length:20},(_,i)=>'example/media-'+(i+1)).filter(n=>n!=='example/media-7'));
    assert.equal((await counts(p)).search,1);assert.equal((await counts(p)).ai,0);
    await nav(p,'换一批');await nav(p,'从头再看');
  });
  await journey('399-channel-owner',async p=>{
    await create(p,nav);
    await p.getByLabel('频道归属').selectOption('local');
    await button(p,'媒体频道').waitFor({state:'hidden'});
    await nav(p,'+ 新建频道');await nav(p,'保存频道');await form(p).getByText('请填写频道名称').waitFor();
    await form(p).getByLabel('频道名称').fill('本机频道');await nav(p,'保存频道');await form(p).getByText('请至少填写一个关键词或筛选条件').waitFor();
    await form(p).getByLabel('核心关键词').fill('media');await nav(p,'保存频道');await button(p,'本机频道').waitFor();
    await p.getByLabel('频道归属').selectOption('account');await button(p,'媒体频道').waitFor();assert.equal(await button(p,'本机频道').count(),0);
  });
  await journey('400-channel-draft',async p=>{
    await nav(p,'+ 新建频道');await form(p).locator('summary').click();
    await form(p).getByLabel('频道主题').fill('帮我找媒体工具，准确率最高');
    await nav(p,'起草筛选条件（使用按需额度）');await form(p).getByText(/无法写成固定筛选规则/).waitFor();
    assert.equal(await form(p).getByLabel('核心关键词').inputValue(),'media audio');
    await form(p).getByLabel('排除词').fill('paper tutorial');await nav(p,'保存频道');await button(p,'本地音频').waitFor();
    await nav(p,'刷新当前频道');await rows(p).first().waitFor();await nav(p,'换一批');
    const c=await counts(p);assert.equal(c.ai,1);assert.equal(c.search,1);
  });
 }
 for(const [i,[width,height]]of [[480,373],[720,560]].entries()){
   for(const edit of [false,true]){
     const name=(435+2*i+Number(edit))+'-channel-wheel-'+(edit?'edit-':'new-')+width;
     await journey(name,async p=>{
       if(edit){
         await create(p,nav);await nav(p,'管理频道');await nav(p,'编辑频道');
       }else await nav(p,'+ 新建频道');
       const modal=form(p);
       await modal.locator('summary').click();
       await modal.getByLabel('频道主题').waitFor();
       const input=modal.getByLabel('排除词');
       const measure=()=>input.evaluate(el=>{
         const field=el.closest('fieldset'),body=field.parentElement.matches('dialog')?field:field.parentElement;
         const box=body.getBoundingClientRect(),rect=el.getBoundingClientRect();
         const footer=el.closest('dialog').querySelector('footer'),bar=footer.getBoundingClientRect();
         const x=rect.left+rect.width/2,y=rect.top+rect.height/2;
         return {scroll:body.scrollTop,top:box.top,base:box.bottom,footer:bar.top,
           footerSolid:getComputedStyle(footer).backgroundColor!=='rgba(0, 0, 0, 0)',
           covered:document.elementsFromPoint(x,bar.top+6).some(n=>field.contains(n)),
           start:rect.top,end:rect.bottom,x,y,hit:document.elementFromPoint(x,y)===el};
       });
       const before=await measure();
       await p.mouse.move(before.x,before.top+32);
       await p.mouse.wheel(0,1000);
       await p.waitForFunction(()=>{
         const field=document.querySelector('.discovery-modal[open] fieldset');
         return field?.parentElement.scrollTop>0;
       });
       await settle(p);
       const after=await measure();
       const proof={before,after};
       assert.ok(before.end>before.footer&&after.scroll>before.scroll,JSON.stringify(proof));
       assert.ok(after.hit&&after.start>=after.top&&after.end<=after.footer&&after.base<=after.footer+1,JSON.stringify(proof));
       assert.ok(before.footer===after.footer&&after.footerSolid&&!before.covered&&!after.covered,JSON.stringify(proof));
       await p.mouse.click(after.x,after.y);
       assert.equal(await input.evaluate(el=>el===document.activeElement),true);
       await p.keyboard.type('extra');
       assert.ok((await input.inputValue()).includes('extra'));
       await p.evaluate(v=>window.channels.wheel=v,proof);
       assert.equal((await counts(p)).ai,0);
     },{width,height});
   }
 }
 for(const [i,[width,height]]of [[720,560],[480,373],[853,547]].entries()){
   await journey((401+i)+'-channel-layout-'+width,async p=>{
    await nav(p,'+ 新建频道');await settle(p);
    for(const title of ['取消','预览结果','保存频道'])await button(form(p),title).click({trial:true});
    assert.ok(await form(p).evaluate(el=>el.scrollWidth<=el.clientWidth+1&&el.getBoundingClientRect().bottom<=innerHeight));
    await form(p).getByLabel('排除词').fill('test');await p.keyboard.press('Escape');
    await form(p).waitFor({state:'hidden'});await nav(p,'+ 新建频道')
   },{width,height});
 }
 }finally{await close()}
}
