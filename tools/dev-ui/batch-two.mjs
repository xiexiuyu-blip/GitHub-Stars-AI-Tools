import assert from 'node:assert/strict';
import { join } from 'node:path';
import { startBackend } from './local-rework.mjs';
import { button, configure, question, submit, settle } from './flow-helpers.mjs';

// IPC 指向一次性迁移库。AI、GitHub 和系统操作仍由隔离宿主处理。
export function prepare() {
  const api=window.__TAURI_INTERNALS__, raw=api.invoke;
  const real=new Set(['get_library_detail','list_library_view','solve_v2','get_solve_feedback','search_command_palette',
    'get_local_capture_record','star_local_repository','preview_capture','get_capture_source','save_local_capture','list_inbox',
    'preview_local_capture','list_local_captures','save_capture_source','commit_capture_batch','save_trial_record']);
  window.b2=[];
  api.invoke=async (cmd,args={})=>{
    window.b2.push({cmd,args});
    if(!real.has(cmd)) return raw(cmd,args);
    const data=await window.captureIPC(cmd,args);
    if(cmd==='save_trial_record' && window.holdTrial) await new Promise(r=>window.releaseTrial=r);
    return data;
  };
}

const local=p=>p.getByLabel('本机候选',{exact:true});
const account=p=>p.getByLabel('内容预览',{exact:true});
const field=(p,name)=>p.getByRole('textbox',{name,exact:true});
const paste=p=>field(p,'粘贴内容');
const row=(p,n)=>p.locator(`[data-repo-id="1:${n}"]`);
const trial=p=>p.getByRole('region',{name:'我的试用记录'});
const note=p=>field(p,'我的试用结论');
const tag=p=>field(p,'添加个人标签');
const edit=p=>button(trial(p),'记试用结论 / 加标签').click();
const check=(scope,text)=>scope.getByRole('checkbox',{name:new RegExp(text)});
const quick=p=>p.getByRole('combobox',{name:'搜索工具或输入快捷操作'});
const libraryQuery=p=>p.getByLabel('搜索资料库',{exact:true});
const body='图片处理分享，保留整段正文。\nhttps://github.com/demo/paint\nhttps://github.com/demo/fresh';
const calls=(p,name)=>p.evaluate(n=>window.b2.filter(r=>r.cmd===n).map(r=>r.args),name);
const noWrite=async p=>assert.deepEqual(await p.evaluate(()=>window.b2.map(c=>c.cmd).filter(c=>
  /^(save_trial_record|save_local_capture|save_capture_source|commit_capture_batch|fetch_inbox_pending|star_|sync_github|open_external_url|solve_rerank_v2)/.test(c))),[]);

async function picture(page,target,output,name) {
  await target.scrollIntoViewIfNeeded();
  await settle(page);
  const bounds=await target.evaluate(el=>{
    const r=el.getBoundingClientRect();
    return [r.left>=-1,r.right<=innerWidth+1,el.scrollWidth<=el.clientWidth+1,
      document.documentElement.scrollWidth<=innerWidth, r.bottom>0 && r.top<innerHeight];
  });
  assert.deepEqual(bounds,[true,true,true,true,true],name+' 需完整容纳且可滚动到达');
  await page.screenshot({path:join(output,name+'.png')});
}

async function openTrial(p,nav,n=1) {
  await nav(p,'资料库');
  await row(p,n).click();
  await trial(p).waitFor();
  await p.getByText(n===1?'MIT':'许可未识别',{exact:true}).first().waitFor();
}

async function identify(p,nav) {
  await nav(p,'收集');
  await paste(p).fill(body);
  for(const list of [local(p),account(p)]) {
    await list.getByText('已在库中 · 可补新出处',{exact:true}).waitFor();
    assert.equal(await check(list,'paint').isChecked(),false);
    assert.equal(await check(list,'fresh').isChecked(),true);
    await button(list,'全选可存项（2）').click();
    await list.getByText('将追加本次推荐出处').waitFor();
    await button(list,'只选新项目（1）').click();
    assert.equal(await check(list,'paint').isChecked(),false);
    await check(list,'paint').check();
  }
}

async function roundTrip(p,scope) {
  await check(scope,'fresh').uncheck();
  await button(scope,'查看已有记录').click();
  await trial(p).waitFor();
  await p.getByText('MIT',{exact:true}).first().waitFor();
  await button(p,'返回收集预览').click();
  await check(scope,'paint').waitFor();
  assert.equal(await paste(p).inputValue(),body);
  assert.equal(await check(scope,'paint').isChecked(),true);
  assert.equal(await check(scope,'fresh').isChecked(),false);
  await noWrite(p);
}

async function search(p,nav) {
  await nav(p,'资料库');
  await libraryQuery(p).fill('抠图');
  await row(p,1).getByText(/匹配英文：remove background/i).waitFor();
  const rows=await p.locator('[data-repo-id]').evaluateAll(els=>els.map(e=>e.dataset.repoId));
  assert.equal(rows[0],'1:4');
  assert.deepEqual(rows.sort(),['1:1','1:2','1:3','1:4']);
}
async function palette(p,platform) {
  await p.keyboard.press(platform==='windows'?'Control+k':'Meta+k');
  await quick(p).fill('抠图');
  const dialog=p.getByRole('dialog',{name:'搜索与快捷操作',exact:true});
  const results=dialog.getByRole('listbox',{name:'工具搜索结果',exact:true});
  const options=results.getByRole('option');
  await results.getByRole('option',{name:/demo\/new\b/}).waitFor();
  const texts=await options.allInnerTexts();
  assert.equal(texts.length,4);
  assert.ok(texts.some(text=>/匹配英文：remove background/i.test(text)));
  assert.match(texts[0],/demo\/new/);
}
async function solve(p,nav) {
  await nav(p,'找方案');
  await question(p).fill('抠图');
  await submit(p);
  await button(p,'加入交接单 demo/crop').waitFor();
  await button(p,'加入交接单 demo/old').waitFor();
}
const chosen=p=>p.getByRole('button',{name:/^从交接单移除 demo\//});

export async function runBatchTwo({run,nav,output},layout=false) {
  const {backend,close}=startBackend();
  const journey=async(name,test,options={})=>{
    await backend('start',{guest:false});
    await backend('seed_b2');
    await run(name,test,{backend,prepare,...options});
  };
  try {
    if(layout) {
      for(const [width,height] of [[1280,820],[720,560]]) for(const scale of [1,1.25,1.5]){
        const name=`win-b2-${width}x${height}-${scale*100}`;
        await journey(name,async p=>{
          const shot=(target,part)=>picture(p,target,output,name+'-'+part);
          assert.deepEqual(await p.evaluate(()=>[navigator.platform,devicePixelRatio]),['Win32',scale]);
          const notice=button(p,'关闭本次提示');
          if(await notice.isVisible()) await notice.click();
          await search(p,nav);
          await shot(row(p,1),'library');
          await row(p,1).click();
          await edit(p);
          await note(p).fill('导出透明图片正常，中文文件名可用。');
          await tag(p).fill('去背景');
          await tag(p).press('Enter');
          await shot(trial(p),'trial');
          await button(trial(p),'取消').click();
          await palette(p,'windows');
          await shot(p.getByRole('dialog',{name:'搜索与快捷操作'}),'palette');
          await p.keyboard.press('Escape');
          await identify(p,nav);
          for(const [scope,key] of [[local(p),'local'],[account(p),'account']]){
            await shot(scope,key);
            await roundTrip(p,scope);
          }
          await solve(p,nav);
          await shot(p.getByText(/试用哨兵/).first(),'solve');
          return {width,height,scale,areas:['trial','local','account','library','palette','solve']};
        },{desktopPlatform:'windows',viewport:{width,height},deviceScaleFactor:scale,colorScheme:scale===1.25?'dark':'light'});
      }
      return;
    }
    await journey('288-trial-empty-cancel-ime',async p=>{
      await openTrial(p,nav);
      await edit(p);
      await note(p).fill('组字未结束');
      await note(p).dispatchEvent('keydown',{key:'Escape',isComposing:true,bubbles:true});
      assert.equal(await note(p).inputValue(),'组字未结束');
      assert.equal(await button(trial(p),'放弃修改').count(),0);
      await note(p).press('Escape');
      await button(trial(p),'继续编辑').click();
      assert.equal(await note(p).inputValue(),'组字未结束');
      await noWrite(p);
      await note(p).press('Escape');
      await button(trial(p),'放弃修改').click();
      await note(p).waitFor({state:'hidden'});
      await edit(p);
      assert.equal(await note(p).inputValue(),'');
      await button(trial(p),'取消').click();
      await noWrite(p);
    });
    await journey('289-trial-write-reopen-empty',async p=>{
      await openTrial(p,nav);
      await edit(p);
      await note(p).fill('测试换行\n试用结论，中文正常');
      await tag(p).fill('常用工具');
      await tag(p).press('Enter');
      await picture(p,trial(p),output,'289-edit');
      await button(trial(p),'保存').click();
      await trial(p).getByText('常用工具').waitFor();
      await nav(p,'收集');
      await openTrial(p,nav);
      await button(trial(p),'编辑').click();
      assert.equal(await note(p).inputValue(),'测试换行\n试用结论，中文正常');
      await button(trial(p),'移除标签 常用工具').click();
      await button(trial(p),'清空结论').click();
      await button(trial(p),'保存').click();
      await button(trial(p),'记试用结论 / 加标签').waitFor();
      assert.equal((await calls(p,'save_trial_record')).length,2);
    });
    await journey('290-trial-validation-and-conflict',async p=>{
      await openTrial(p,nav);
      await edit(p);
      await note(p).fill('🙂'.repeat(2001));
      await button(trial(p),'保存').click();
      await trial(p).getByText(/最多 2000/).waitFor();
      await tag(p).fill('字'.repeat(25));
      await tag(p).press('Enter');
      await trial(p).getByText(/最多 24/).waitFor();
      await tag(p).fill('OCR');
      await tag(p).press('Enter');
      await tag(p).fill('ocr');
      await tag(p).press('Enter');
      await trial(p).getByText(/已经加上/).waitFor();
      await tag(p).fill('');
      await noWrite(p);
      await note(p).fill('自己的编辑');
      const original=(await backend('get_library_detail',{id:'1:1'})).trial;
      await backend('save_trial_record',{request:{original,note:'并发结论'}});
      await button(trial(p),'保存').click();
      await trial(p).getByText(/已经更新/).waitFor();
      assert.equal(await note(p).inputValue(),'自己的编辑');
      assert.equal((await backend('get_library_detail',{id:'1:1'})).trial.note,'并发结论');
    });
    await journey('291-trial-slow-return-and-switch',async p=>{
      await openTrial(p,nav);
      await edit(p);
      await note(p).fill('慢回执仅属于 paint');
      await p.evaluate(()=>window.holdTrial=true);
      await button(trial(p),'保存').click();
      await p.waitForFunction(()=>!!window.releaseTrial);
      await row(p,2).click();
      await trial(p).getByText(/试用哨兵/).waitFor();
      await button(trial(p),'编辑').click();
      await note(p).fill('第二个项目草稿');
      await p.evaluate(()=>window.releaseTrial());
      await settle(p);
      assert.equal(await note(p).inputValue(),'第二个项目草稿');
      await row(p,1).click();
      await trial(p).getByText('慢回执仅属于 paint').waitFor();
      assert.equal((await calls(p,'save_trial_record')).length,1);
    });
    for(const [index,scope] of [local,account].entries()){
      await journey((292+index)+'-capture-library-return',async p=>{
        await identify(p,nav);
        await picture(p,scope(p),output,(292+index)+'-capture');
        await roundTrip(p,scope(p));
        assert.deepEqual(await backend('counts'),[0,0,0,0]);
      },{viewport:{width:720,height:560}});
    }
    await journey('294-local-repeat-read-and-append',async p=>{
      await nav(p,'收集');
      const first='新项目推荐 https://github.com/demo/fresh';
      await paste(p).fill(first);
      await button(p,'保存到本机（已选 1 项）').click();
      await p.waitForFunction(()=>document.querySelector('textarea[aria-label="粘贴内容"]').value==='');
      await paste(p).fill(first);
      await local(p).getByText('已收同出处',{exact:true}).waitFor();
      assert(await check(local(p),'fresh').isDisabled());
      assert(await button(p,'保存到本机（已选 0 项）').isDisabled());
      const second='又有推荐 https://github.com/demo/fresh';
      await paste(p).fill(second);
      await local(p).getByText('已收集 · 可补新出处').waitFor();
      await check(local(p),'fresh').check();
      await button(local(p),'查看已有记录').click();
      const dialog=p.getByRole('dialog',{name:'本机收集记录'});
      await dialog.getByText(first).first().waitFor();
      await button(dialog,'返回收集预览').click();
      assert.equal(await paste(p).inputValue(),second);
      assert(await check(local(p),'fresh').isChecked());
      await button(p,'保存到本机（已选 1 项）').click();
      await button(p,'保存到本机（已选 1 项）').waitFor({state:'hidden'});
      assert.deepEqual(await backend('counts'),[2,0,0,2]);
    });
    await journey('295-account-repeat-read-and-append',async p=>{
      await nav(p,'收集');
      const url='https://github.com/demo/fresh';
      await paste(p).fill(url);
      await button(account(p),'加入收集箱（1）').click();
      await account(p).waitFor({state:'hidden'});
      await paste(p).fill('另一条推荐\n'+url);
      await account(p).getByText('已收集 · 可补新出处').waitFor();
      await check(account(p),'fresh').check();
      await button(account(p),'查看已有记录').click();
      const dialog=p.getByRole('dialog',{name:'账号收集记录'});
      await dialog.getByText(/demo\/fresh/).first().waitFor();
      await button(dialog,'返回收集预览').click();
      assert.equal(await paste(p).inputValue(),'另一条推荐\n'+url);
      assert(await check(account(p),'fresh').isChecked());
      await button(account(p),'保存正文').click();
      await account(p).waitFor({state:'hidden'});
      assert.equal((await calls(p,'save_capture_source')).length,2);
      assert.equal(await backend('inbox_count'),2);
    });
    for(const [index,platform] of ['macos','windows'].entries()){
      await journey((296+index)+'-quick-paste-'+platform,async p=>{
        const shortcut=index?'Control+k':'Meta+k';
        await p.keyboard.press(shortcut);
        await quick(p).evaluate((el,str)=>{
          const clipboardData=new DataTransfer();
          clipboardData.setData('text/plain',str);
          el.dispatchEvent(new ClipboardEvent('paste',{clipboardData,bubbles:true,cancelable:true}));
        },body);
        await p.getByRole('option',{name:/预览并挑选/}).waitFor();
        await p.keyboard.press('Enter');
        await check(local(p),'fresh').waitFor();
        assert.equal(await paste(p).inputValue(),body);
        await nav(p,'资料库');
        await p.keyboard.press(shortcut);
        await quick(p).fill('>收集');
        await p.keyboard.press('Enter');
        await check(account(p),'fresh').waitFor();
        assert.equal(await paste(p).inputValue(),body);
        await noWrite(p);
      },{desktopPlatform:platform});
    }
    await journey('298-library-lexicon-and-license',async p=>{
      await search(p,nav);
      await picture(p,row(p,1),output,'298-library');
      await row(p,2).click();
      await p.getByText('许可未识别',{exact:true}).first().waitFor();
      await trial(p).getByText(/试用哨兵/).waitFor();
      await noWrite(p);
    });
    await journey('299-palette-lexicon-and-enter',async p=>{
      await palette(p,'macos');
      await picture(p,p.getByRole('dialog',{name:'搜索与快捷操作'}),output,'299-palette');
      await p.keyboard.press('ArrowDown');
      await p.keyboard.press('Enter');
      await row(p,4).waitFor();
      await trial(p).waitFor();
      await noWrite(p);
    });
    await journey('300-solve-feedback-manual-and-privacy',async p=>{
      await solve(p,nav);
      for(const text of ['在用','试过','不要了','已归档'])await p.getByText(text,{exact:true}).first().waitFor();
      await picture(p,p.getByText(/试用哨兵/).first(),output,'300-solve');
      assert((await chosen(p).count())>0);
      await button(p,'加入交接单 demo/crop').click();
      await button(p,'从交接单移除 demo/crop').waitFor();
      await nav(p,'收集');
      await nav(p,'找方案');
      await button(p,'从交接单移除 demo/crop').waitFor();
      await p.waitForFunction(()=>window.b2.some(c=>c.cmd==='get_solve_feedback'));
      await p.waitForFunction(()=>window.b2.some(c=>c.cmd==='build_reference_pack_v2' && c.args.request.items.some(item=>item.repoId==='1:2')));
      const packs=await calls(p,'build_reference_pack_v2');
      assert.ok(packs.length);
      assert.doesNotMatch(JSON.stringify(packs),/试用哨兵|trialNote|noteMd/);
    });
    await journey('301-solve-all-dropped',async p=>{
      await backend('drop_all');
      await solve(p,nav);
      assert.equal(await chosen(p).count(),0);
      await button(p,'加入交接单 demo/paint').click();
      assert.equal(await chosen(p).count(),1);
    });
    await journey('302-clear-refusal-keeps-preview-and-search',async p=>{
      await search(p,nav);
      await identify(p,nav);
      await field(p,'备注').fill('保留推荐备注');
      await configure(p,{clearRefusal:'资料库有待核对用量，不能清空。可继续查看费用或备份现有资料。'});
      await nav(p,'打开设置');
      await button(p,'外观与关于').click();
      await button(p,'清空本机数据').click();
      await button(p,'确认清空').click();
      await p.getByRole('dialog',{name:'确认清空本机数据'}).getByText(/待核对用量/).waitFor();
      await button(p,'查看额度与自动整理').click();
      await nav(p,'收集');
      assert.equal(await paste(p).inputValue(),body);
      assert.equal(await field(p,'备注').inputValue(),'保留推荐备注');
      for(const list of [local(p),account(p)]) assert(await check(list,'paint').isChecked());
      await nav(p,'资料库');
      assert.equal(await libraryQuery(p).inputValue(),'抠图');
      assert.equal(await p.evaluate(async()=> (await window.__TAURI_INTERNALS__.invoke('get_github_auth_state')).hasToken),true);
      assert.deepEqual(await p.evaluate(()=>window.__FSL_ACCEPTANCE__.clear.effects),[]);
      await noWrite(p);
    });
    await journey('303-quick-github-and-skill',async p=>{
      await p.keyboard.press('Control+k');
      const url='https://github.com/demo/tool/tree/main/skills/ocr';
      await quick(p).fill(url);
      await p.keyboard.press('Enter');
      await check(local(p),'ocr').waitFor();
      assert.equal(await paste(p).inputValue(),url);
      assert(await check(local(p),'ocr').isChecked());
      await noWrite(p);
    },{desktopPlatform:'windows',viewport:{width:720,height:560}});
    await backend('start',{guest:true});
    await backend('guest_pair');
    await run('304-two-guest-posts-after-star',async p=>{
      await nav(p,'收集');
      const open=p.getByRole('button',{name:'查看资料库详情',exact:true});
      await button(p,'在 GitHub 收藏').first().waitFor();
      assert.equal(await open.count(),0);
      await noWrite(p);
      await button(p,'在 GitHub 收藏').first().click();
      await open.first().waitFor();
      assert.equal(await open.count(),2);
      for(const n of [2,1]){
        await open.first().click();
        await trial(p).waitFor();
        await p.getByText('本机收集记录',{exact:true}).waitFor();
        const record=p.getByText('本机收集记录',{exact:true}).locator('..').getByText('第'+n+'条本机备注',{exact:true}).locator('..');
        await record.getByText('https://example.org/recommend/'+n,{exact:true}).waitFor();
        assert.equal(await p.getByRole('button',{name:'查看原帖',exact:true}).count(),2);
        if(n===2) await picture(p,record,output,'304-origins');
        await button(record,'查看原帖').click();
        const dialog=p.getByRole('dialog',{name:'本机收集记录'});
        await dialog.getByText('分享第'+n+'篇正文',{exact:false}).waitFor();
        await dialog.getByText('第'+n+'条本机备注',{exact:true}).waitFor();
        if(n===1) await picture(p,dialog,output,'304-original');
        await button(dialog,'返回收集箱').click();
      }
      assert.equal((await calls(p,'star_local_repository')).length,1);
      assert.equal((await calls(p,'get_local_capture_record')).length,2);
      assert.deepEqual(await backend('counts'),[2,0,0,2]);
    },{backend,prepare,viewport:{width:720,height:560}});
  } finally {
    await close();
  }
}
