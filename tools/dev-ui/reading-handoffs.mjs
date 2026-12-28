import assert from 'node:assert/strict';
import {join} from 'node:path';
import {button,settle} from './flow-helpers.mjs';
import {startBackend} from './local-rework.mjs';
import {readingFixture} from './reading-fixture.mjs';

const dialog=p=>p.getByRole('dialog',{name:'站内项目说明'});
const trial=root=>root.getByRole('region',{name:'我的试用记录',exact:true});
const edit=root=>button(trial(root),'记试用结论 / 加标签').click();
const note=root=>trial(root).getByLabel('我的试用结论',{exact:true});
const open=async(p,project)=>{
  await p.locator('main [data-reading="'+project+'"]:visible').first().click();
  await dialog(p).locator('.reader-text').waitFor();
};
const back=async p=>{
  await button(dialog(p),'返回列表').click();
  await dialog(p).waitFor({state:'detached'});
};
const project='fixture/daily-star';
const source={title:project,body:'https://github.com/'+project,channel:'发现'};
const click=(p,label)=>button(dialog(p),label).click();

export async function runHandoffs({run,nav,output}){
  const {backend,close}=startBackend();
  async function journey(name,guest,exercise){
    await backend('start',{guest});
    await backend('reader_seed',{origin:!guest});
    await run(name,async p=>{
      if(guest)await nav(p,'先去收集');
      await nav(p,'发现');
      const evidence=await exercise(p);
      const {sends,puts}=await p.evaluate(()=>window.reader);
      assert.deepEqual([sends,puts],[0,guest?0:1]);
      await p.screenshot({path:join(output,name+'.png')});
      return {...evidence,sends,puts};
    },{backend,prepare:readingFixture,prepareData:guest?{guest,mode:'truth',fixture:1}:{mode:'origin',fixture:5},welcome:guest});
  }
  try{
    for(const [name,keep] of [['470-trial-cancel-before-rejection',false],['471-trial-rejection-before-cancel',true]]){
      await journey(name,false,async p=>{
        const first='阅读窗里写的试用记录',second='详情里刚写的另一份',reader=dialog(p),detail=p.locator('main');
        const readTrial=async()=>{await open(p,'fox/canonical');await trial(reader).waitFor()};
        const persisted=async()=>{const {note,tags}=(await backend('get_library_detail',{id:'1:42'})).trial;return [note,tags]};
        await open(p,'fox/canonical');
        await click(p,'在 GitHub 收藏');await click(p,'确认收藏');await trial(reader).waitFor();await back(p);
        await nav(p,'资料库');await p.locator('[data-repo-id="1:42"]').click();
        await readTrial();await edit(reader);await note(reader).fill(first);
        const tag=trial(reader).getByLabel('添加个人标签');
        await tag.fill('未提交');await tag.press('Enter');
        // 440 已覆盖写入成功后延迟回执。这里精确卡在进入 SQLite 之前，第二次保存走真实命令。
        await p.evaluate(()=>{
          const api=window.__TAURI_INTERNALS__,invoke=api.invoke;
          api.invoke=(cmd,args)=>{
            if(cmd!=='save_trial_record')return invoke(cmd,args);
            api.invoke=invoke;
            return new Promise((_,reject)=>{window.rejectTrial=()=>reject('模拟写入失败')});
          };
        });
        await button(trial(reader),'保存').click();await p.waitForFunction(()=>!!window.rejectTrial);
        await back(p);await edit(detail);
        if(keep)await note(detail).fill(second);
        else await button(trial(detail),'取消').click();
        await p.evaluate(()=>window.rejectTrial());
        if(keep){
          await trial(detail).getByRole('alert').filter({hasText:/没能保存/}).waitFor();
          assert.equal(await note(detail).inputValue(),second);
          await p.screenshot({path:join(output,name+'-newer.png')});
          await button(trial(detail),'取消').click();
        }
        await trial(detail).getByRole('alert').filter({hasText:/没能保存.*模拟写入失败/}).waitFor();
        assert.equal(await note(detail).inputValue(),first);
        assert.deepEqual(await persisted(),['',[]]);
        await nav(p,'发现');await readTrial();
        assert.equal(await note(reader).inputValue(),first);
        await button(trial(reader),'移除标签 未提交').waitFor();
        await p.screenshot({path:join(output,name+'-reopened.png')});
        await button(trial(reader),'保存').click();
        await trial(reader).getByText(first,{exact:true}).waitFor();
        assert.deepEqual(await persisted(),[first,['未提交']]);
        return {keep,emptyBeforeRetry:true,recovered:true};
      });
    }
    await journey('472-reading-handoff-inside-capture',true,async p=>{
      await p.evaluate(()=>{
        const api=window.__TAURI_INTERNALS__,invoke=api.invoke;
        window.readIds=[];window.savedIds=[];
        api.invoke=async(cmd,args)=>{
          const value=await invoke(cmd,args);
          if(cmd==='get_local_capture_record')window.readIds.push(args.id);
          if(cmd==='save_local_capture')window.savedIds.push(value.id);
          return value;
        };
      });
      await open(p,project);await click(p,'先放进收集箱');await button(dialog(p),'已放进收集箱').waitFor();await back(p);
      await nav(p,'收集');await open(p,project);
      await click(p,'先放进收集箱');await button(dialog(p),'已在本机收集箱').waitFor();await click(p,'去看看');
      const origin=p.getByRole('dialog',{name:'本机收集记录'});
      await origin.getByText(project,{exact:true}).first().waitFor();
      await settle(p);
      // 模态框被 aria-hidden 隐藏后仍可占据顶层，必须同时检查真实 DOM、焦点与鼠标命中。
      const state=await origin.evaluate(el=>{
        const active=document.activeElement,rect=active.getBoundingClientRect();
        return {dialogs:document.querySelectorAll('dialog[open],[role="dialog"]').length,
          reader:!!document.querySelector('dialog.reader-dialog'),focused:el.contains(active),
          hit:el.contains(document.elementFromPoint(rect.x+rect.width/2,rect.y+rect.height/2)),
          reads:window.readIds,saves:window.savedIds};
      });
      const [id]=state.saves;
      assert.ok(id);
      assert.deepEqual(state,{dialogs:1,reader:false,focused:true,hit:true,reads:[id],saves:[id,id]});
      await p.screenshot({path:join(output,'472-record-focus.png')});
      await p.keyboard.press('Escape');await origin.waitFor({state:'detached'});
      assert.equal(await p.getByRole('button',{name:/本机暂存/}).getAttribute('aria-pressed'),'true');
      return state;
    });
    await journey('473-unverified-legacy-discovery',true,async p=>{
      const [target]=await backend('preview_local_capture',{request:source});
      const request={...source,requestId:'discover-'+target.id,selected:[target.id]};
      const {id}=await backend('save_local_capture',{request});
      const original=()=>backend('get_local_capture_record',{id});
      const before=await original();
      await open(p,project);await click(p,'先放进收集箱');
      const alert=dialog(p).getByRole('alert');await alert.waitFor();
      const guidance=await alert.innerText();
      assert.match(guidance,/身份.*收集.*核对/);
      assert.doesNotMatch(guidance,/重试|重新保存/);
      assert.equal(await button(dialog(p),'去看看').count(),0);
      await p.screenshot({path:join(output,'473-reader-guidance.png')});
      await back(p);
      const card=p.locator('article[data-repo="'+project+'"]');
      await card.getByRole('button',{name:/先放进收集箱/}).click();
      await p.locator('[data-tone="error"]').filter({hasText:/身份.*收集.*核对/}).waitFor();
      assert.deepEqual(await original(),before);
      const rows=await backend('list_local_captures',{archived:false,keyword:project,offset:0});
      assert.deepEqual(rows.map(x=>x.id),[id]);
      return {guidance,unmodified:true};
    });
  }finally{await close()}
}
