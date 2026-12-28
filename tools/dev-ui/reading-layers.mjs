import assert from 'node:assert/strict';
import {join} from 'node:path';
import {button,settle} from './flow-helpers.mjs';
import {startBackend} from './local-rework.mjs';
import {readingFixture} from './reading-fixture.mjs';

const reader=p=>p.getByRole('dialog',{name:'站内项目说明'});
const origin=p=>p.getByRole('dialog',{name:'本机收集记录'});
const trial=root=>root.getByRole('region',{name:'我的试用记录',exact:true});
const note=root=>trial(root).getByLabel('我的试用结论',{exact:true});
const tag=root=>trial(root).getByLabel('添加个人标签',{exact:true});
const focused=root=>root.evaluate(el=>el.contains(document.activeElement));
const hit=node=>node.evaluate(el=>{
  const r=el.getBoundingClientRect();
  return el.contains(document.elementFromPoint(r.x+r.width/2,r.y+r.height/2));
});

// 被遮挡或被设为 inert 的提示仍可能有尺寸。检查所有挂载点和鼠标实际命中的元素。
async function notice(p,root,text,tone){
  const selector='[role="status"][data-tone]';
  const row=p.locator(selector).filter({hasText:text});
  await row.waitFor();
  assert.equal(await row.count(),1);
  assert.equal(await root.locator(selector).filter({hasText:text}).count(),1,'提示落在了当前弹窗外');
  assert.equal(await row.getAttribute('data-tone'),tone);
  assert.ok(await hit(button(row,'关闭提示')),'提示被遮挡');
  return row;
}

export async function readingLayers({run,nav,find,output}){
  const {backend,close}=startBackend();
  const shot=(p,name)=>p.screenshot({path:join(output,name+'.png')});
  const open=async p=>{
    await p.locator('main [data-reading="fox/canonical"]:visible').first().click();
    await reader(p).locator('.reader-text').waitFor();
  };
  const saved=()=>backend('get_library_detail',{id:'1:42'});
  async function matched(name,exercise){
    await backend('start',{guest:false});
    await backend('reader_seed',{origin:true});
    await run(name,async p=>{
      await nav(p,'发现');await open(p);
      await button(reader(p),'在 GitHub 收藏').click();
      await button(reader(p),'确认收藏').click();
      await trial(reader(p)).waitFor();
      const evidence=await exercise(p,reader(p));
      const {sends,puts}=await p.evaluate(()=>window.reader);
      assert.deepEqual([sends,puts],[0,1]);
      return {...evidence,sends,puts};
    },{backend,prepare:readingFixture,prepareData:{fixture:5,mode:'origin'},viewport:{width:1060,height:720}});
  }
  try{
    await matched('474-reader-save-failure-clear',async(p,r)=>{
      await button(trial(r),'记试用结论 / 加标签').click();
      const message='在阅读窗保存和清空';
      await note(r).fill(message);
      await p.evaluate(()=>{
        const api=window.__TAURI_INTERNALS__,raw=api.invoke;
        api.invoke=(cmd,args)=>{
          if(cmd!=='save_trial_record')return raw(cmd,args);
          api.invoke=raw;
          return Promise.reject('模拟写入失败');
        };
      });
      const save=()=>button(trial(r),'保存').click();
      await save();
      const failure=trial(r).getByRole('alert').filter({hasText:/没能保存.*模拟写入失败/});
      await failure.waitFor();
      assert.ok(await hit(failure));
      assert.equal(await note(r).inputValue(),message);
      assert.equal((await saved()).trial.note,'');
      await shot(p,'474-write-error');
      await save();
      const ok=await notice(p,r,'已保存试用记录','success');
      assert.equal((await saved()).trial.note,message);
      await shot(p,'474-saved');
      await button(ok,'关闭提示').click();
      await button(trial(r),'编辑').click();
      await button(trial(r),'清空结论').click();
      await save();
      await notice(p,r,'已清空试用结论','success');
      assert.equal((await saved()).trial.note,'');
      await shot(p,'474-cleared');
      return {failedWriteRetained:true,saved:true,cleared:true};
    });

    await matched('475-reader-matched-origin-and-draft',async(p,r)=>{
      const matches=(await saved()).localCaptureSources;
      assert.ok(new Set(matches.map(s=>s.captureId)).size>=2);
      const source=matches.find(s=>s.sourceUrl==='https://example.org/posts/origin');
      assert.equal(source.matchBasis,'github_id');
      assert.ok(source.captureId);
      await button(trial(r),'记试用结论 / 加标签').click();
      await tag(r).scrollIntoViewIfNeeded();
      const width=await tag(r).evaluate(async el=>{
        await document.fonts.ready;
        const style=getComputedStyle(el),ctx=document.createElement('canvas').getContext('2d');
        ctx.font=style.fontSize+' '+style.fontFamily;
        return {available:el.clientWidth-parseFloat(style.paddingLeft)-parseFloat(style.paddingRight),
          text:ctx.measureText(el.placeholder).width,placeholder:el.placeholder};
      });
      assert.match(width.placeholder,/标签.*回车/);
      await shot(p,'475-tag');
      assert.ok(width.available>=width.text,JSON.stringify(width));
      await note(r).fill('保留未保存原稿');await tag(r).fill('还没加的标签');
      await p.evaluate(()=>{
        const api=window.__TAURI_INTERNALS__,raw=api.invoke;
        window.readIds=[];
        api.invoke=(cmd,args)=>{
          if(cmd==='get_local_capture_record')window.readIds.push(args.id);
          return raw(cmd,args);
        };
      });
      assert.equal(await button(r,'查看原帖').count(),matches.filter(s=>s.matchBasis==='github_id').length);
      const jump=button(r.getByText(source.note,{exact:true}).locator('..'),'查看原帖');
      assert.equal(await jump.count(),1);
      await jump.click();
      await button(origin(p),'复制链接').waitFor();
      await settle(p);
      assert.equal(await p.locator('dialog[open],[role="dialog"]').count(),1);
      assert.ok(await focused(origin(p)));
      assert.deepEqual(await p.evaluate(()=>window.readIds),[source.captureId]);
      assert.ok((await origin(p).innerText()).includes(source.sourceUrl));
      await shot(p,'475-original');
      await button(origin(p),'返回收集箱').click();
      await origin(p).waitFor({state:'detached'});
      await nav(p,'发现');await open(p);
      await note(r).waitFor();
      assert.equal(await note(r).inputValue(),'保留未保存原稿');
      assert.equal(await tag(r).inputValue(),'还没加的标签');
      assert.equal((await saved()).trial.note,'');
      await shot(p,'475-reopened');
      return {width,correctId:true,draftRetained:true};
    });

    await matched('476-original-copy-feedback',async(p,r)=>{
      await button(r,'返回列表').click();
      await nav(p,'资料库');await p.locator('[data-repo-id="1:42"]').click();
      await button(p.locator('main').getByText('本机对账origin',{exact:true}).locator('..'),'查看原帖').click();
      const box=origin(p);
      for(const mode of ['ok','reject','absent']){
        await p.evaluate(mode=>{
          if(mode==='reject')navigator.clipboard.writeText=async()=>{throw Error('禁止复制')};
          if(mode==='absent')Object.defineProperty(navigator,'clipboard',{value:undefined});
        },mode);
        await button(box,'复制链接').click();
        const row=mode==='ok'?await notice(p,box,'已复制链接','success'):await notice(p,box,'复制失败','error');
        assert.deepEqual(await p.evaluate(()=>window.__FSL_ACCEPTANCE__.clipboardWrites),['https://example.org/posts/origin']);
        assert.ok(await focused(box));
        await shot(p,'476-'+mode);
        await button(row,'关闭提示').click();
        await row.waitFor({state:'detached'});
      }
      await p.keyboard.press('Escape');await box.waitFor({state:'detached'});
      await nav(p,'资料库');
      return {writes:1,errors:2};
    });

    await backend('start',{guest:false});await backend('reader_seed',{origin:false});
    await run('477-drawer-reader-return-and-undo',async p=>{
      await find(p);
      await p.getByRole('main').getByText('fixture/cover',{exact:true}).first().click();
      const drawer=p.getByRole('dialog',{name:'fixture/cover 的详情'});
      await button(drawer,'想试').click();
      const undo=root=>button(root,'撤销');
      await undo(drawer).waitFor();
      const trigger=button(drawer,'看项目说明');
      await trigger.click();
      const r=reader(p);
      await r.locator('.reader-text').waitFor();
      assert.ok(await focused(r));
      assert.equal(await p.locator('[role="status"][data-tone]').filter({hasText:'撤销'}).count(),1,'撤销提示应保留一份');
      assert.equal(await undo(r).count(),1,'撤销提示应在最上层');
      assert.ok(await hit(undo(r)));
      await shot(p,'477-nested');
      // 从浮层内的操作按钮按 Esc，底下抽屉不能同时响应。
      await undo(r).focus();
      assert.ok(await focused(r));
      await p.keyboard.press('Escape');await r.waitFor({state:'detached'});
      assert.ok(await trigger.evaluate(el=>el===document.activeElement));
      assert.equal(await undo(drawer).count(),1);
      assert.ok(await hit(undo(drawer)));
      await shot(p,'477-return');
      await undo(drawer).click();
      await drawer.getByRole('button',{name:'没看',exact:true,pressed:true}).waitFor();
      await button(drawer,'关闭详情').click();
      await drawer.waitFor({state:'detached'});
      const writes=await p.evaluate(()=>window.__FSL_ACCEPTANCE__.calls.filter(c=>c.command==='set_library_reading').map(c=>c.args.group));
      assert.deepEqual(writes,['want','unseen']);
      return {writes,restoredFocus:true};
    },{backend,prepare:()=>{
      const api=window.__TAURI_INTERNALS__,raw=api.invoke;
      api.invoke=(cmd,args)=>cmd==='open_reading'?window.captureIPC(cmd,{...args,fixture:4}):raw(cmd,args);
    }});
    for(const [id,width,height] of [[479,1280,820],[480,720,560]]){
      await backend('start',{guest:false});await backend('reader_seed',{origin:false});
      await run(id+'-reader-keyboard-'+width,async p=>{
        await find(p);
        const opener=p.getByRole('main').getByText('fixture/cover',{exact:true}).first();
        await opener.click();
        const drawer=p.getByRole('dialog',{name:'fixture/cover 的详情'});
        const trigger=button(drawer,'看项目说明');
        const r=reader(p);
        await button(drawer,'想试').click();
        await button(drawer,'撤销').waitFor();
        const states=[];
        for(const action of ['dismiss','article','cancel','save','tab']){
          await trigger.click();
          await r.locator('.reader-text').waitFor();
          if(action==='dismiss'){
            await button(r,'关闭提示').click();
            await button(r,'关闭提示').waitFor({state:'detached'});
          }else if(action==='article'){
            await r.locator('.reader-text').click();
          }else if(action==='save'||action==='cancel'){
            await button(trial(r),'记试用结论 / 加标签').click();
            if(action==='save')await note(r).fill('本机验证');
            await button(trial(r),action==='save'?'保存':'取消').click();
            await note(r).waitFor({state:'detached'});
            if(action==='save')await trial(r).getByText('本机验证',{exact:true}).waitFor();
          }else{
            await p.evaluate(()=>document.activeElement.dispatchEvent(new KeyboardEvent('keydown',{key:'Escape',isComposing:true,bubbles:true,cancelable:true})));
            for(const key of ['Shift+Tab','Tab','Tab','Shift+Tab']){
              await p.keyboard.press(key);
              assert.ok(await focused(r),key);
            }
          }
          await shot(p,id+'-'+action);
          await p.keyboard.press('Escape');
          await settle(p);
          const state={action,reader:await r.count(),drawer:await drawer.count()};
          assert.deepEqual(state,{action,reader:0,drawer:1});
          assert.ok(await trigger.evaluate(el=>el===document.activeElement),action);
          states.push(state);
        }
        await trigger.click();
        await r.locator('.reader-text').waitFor();
        await p.evaluate(()=>{
          window.heldEscape=[];
          window.addEventListener('keydown',e=>{
            if(e.key==='Escape')window.heldEscape.push([e.isTrusted,e.repeat]);
          },true);
        });
        try{
          for(const repeat of [false,true]){
            await p.keyboard.down('Escape');
            await settle(p);
            assert.equal(await r.count(),0);
            assert.equal(await drawer.count(),1,'按住 Escape 只能关闭阅读窗');
            assert.ok(await trigger.evaluate(el=>el===document.activeElement));
            assert.deepEqual(await p.evaluate(()=>window.heldEscape.at(-1)),[true,repeat]);
          }
        }finally{await p.keyboard.up('Escape')}
        const heldEscape=await p.evaluate(()=>window.heldEscape);
        assert.deepEqual(heldEscape,[[true,false],[true,true]]);
        await p.keyboard.press('Escape');
        await drawer.waitFor({state:'detached'});
        assert.ok(await opener.evaluate(el=>el===document.activeElement&&el.isConnected));
        return {width,height,states,heldEscape};
      },{backend,viewport:{width,height},prepare:()=>{
        const api=window.__TAURI_INTERNALS__,raw=api.invoke;
        let saved;
        api.invoke=async(cmd,args)=>{
          if(cmd==='open_reading')return {...await window.captureIPC(cmd,{...args,fixture:4}),libraryId:'fixture:1'};
          if(cmd==='save_trial_record')return saved={...args.request.original,note:args.request.note};
          const data=await raw(cmd,args);
          if(cmd==='get_library_detail'){
            const auth=await raw('get_github_auth_state');
            data.trial=saved??{accountId:String(auth.user?.id??1),connected:true,repoId:data.id,note:'',tags:[]};
          }
          return data;
        };
      }});
    }
  }finally{await close()}
}
