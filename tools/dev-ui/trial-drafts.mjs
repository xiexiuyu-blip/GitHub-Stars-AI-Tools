import assert from 'node:assert/strict';
import {join} from 'node:path';
import {button,configure,question,submit,settle} from './flow-helpers.mjs';
import {connect,disconnect} from './flow-session.mjs';
import {startBackend} from './local-rework.mjs';
import {readingFixture} from './reading-fixture.mjs';

// 在今日、资料库和找方案中给同一项目附上相同的持久记录，追踪所有调用参数。
function trialFixture() {
  const api=window.__TAURI_INTERNALS__,raw=api.invoke;
  api.invoke=async (cmd,args={})=>{
    const data=await raw(cmd,args);
    if(cmd==='get_library_detail') {
      const auth=await raw('get_github_auth_state');
      data.trial={accountId:String(auth.user?.id??1),connected:auth.hasToken,repoId:data.id,note:'',tags:[]};
    }
    return data;
  };
}
const section=p=>p.getByRole('region',{name:'我的试用记录',exact:true});
const note=p=>section(p).getByLabel('我的试用结论',{exact:true});
const tag=p=>section(p).getByLabel('添加个人标签',{exact:true});
const edit=p=>button(section(p),'记试用结论 / 加标签').click();
const value='试用草稿不出本机\n未提交的第二行';
const type=async p=>{
  await edit(p);
  await note(p).fill(value);
  await tag(p).fill('本机标签');await tag(p).press('Enter');
  await tag(p).fill('尚未添加');
};
const retained=async p=>{
  await note(p).waitFor();
  assert.equal(await note(p).inputValue(),value);
  assert.equal(await tag(p).inputValue(),'尚未添加');
  await button(section(p),'移除标签 本机标签').waitFor();
  assert.ok(await button(section(p),'保存').isDisabled());
  await section(p).getByText(/先添加.*清空/).waitFor();
};
const privateOnly=p=>p.evaluate(()=>{
  const fields=['试用草稿不出本机','本机标签','尚未添加'];
  const data=JSON.stringify([localStorage,sessionStorage,window.__FSL_ACCEPTANCE__.calls]);
  return fields.every(field=>!data.includes(field));
});
export async function trialJourneys({run,nav,output}) {
  await run('457-trial-entrances',async p=>{
    await p.locator('[data-repo-id="fixture:1"]').first().click();
    await type(p);
    await nav(p,'资料库');await retained(p);
    await p.locator('[data-repo-id="fixture:2"]').click();
    await button(section(p),'记试用结论 / 加标签').waitFor();
    await p.locator('[data-repo-id="fixture:1"]').click();await retained(p);
    await nav(p,'找方案');await question(p).fill('制作封面');await submit(p);
    const link=p.getByRole('main').getByText('fixture/cover',{exact:true}).first();
    await link.click();
    const drawer=p.getByRole('dialog',{name:'fixture/cover 的详情'});
    await retained(drawer);
    await button(p,'关闭详情').click();
    await link.click();await retained(drawer);
    await note(drawer).press('Escape');
    await button(drawer,'继续编辑').click();await retained(drawer);
    await button(p,'关闭详情').click();
    await nav(p,'今日');await retained(p);
    assert.ok(await privateOnly(p));
    return {writes:0};
  },{prepare:trialFixture});

  const {backend,close}=startBackend();
  try {
    await backend('start',{guest:false});
    await backend('reader_seed',{origin:true});
    await run('458-trial-reading-settings',async p=>{
      const dialog=p.getByRole('dialog',{name:'站内项目说明'});
      const inspect=async()=>{
        await nav(p,'发现');
        await p.locator('main [data-reading="fox/canonical"]:visible').first().click();
        await dialog.locator('.reader-text').waitFor();
      };
      await inspect();
      await button(dialog,'在 GitHub 收藏').click();
      await button(dialog,'确认收藏').click();
      await type(dialog);
      await button(dialog,'中文阅读').click();await button(dialog,'去开启按需额度').click();
      await button(p,'额度与自动整理').waitFor();
      await dialog.waitFor({state:'detached'});
      await inspect();await retained(dialog);
      await p.screenshot({path:join(output,'458-trial-retained.png')});
      await note(dialog).press('Escape');
      await button(section(dialog),'继续编辑').click();await retained(dialog);
      await button(dialog,'返回列表').click();
      await nav(p,'资料库');
      await p.locator('[data-repo-id="1:42"]').click();
      await retained(p);
      await button(p,'查看原帖').first().click();
      const origin=p.getByRole('dialog',{name:'本机收集记录'});
      await origin.getByText('本机对账origin',{exact:true}).first().waitFor();
      await button(origin,'返回收集箱').click();
      await p.getByRole('heading',{name:'收集',exact:true}).first().waitFor();
      await nav(p,'资料库');await p.locator('[data-repo-id="1:42"]').click();
      await retained(p);
      assert.ok(await privateOnly(p));
      const saved=(await backend('get_library_detail',{id:'1:42'})).trial;
      assert.deepEqual([saved.note,saved.tags],['',[]]);
      const {sends,puts}=await p.evaluate(()=>window.reader);
      assert.deepEqual([sends,puts],[0,1]);
      return {sends,puts};
    },{backend,prepare:readingFixture,prepareData:{mode:'origin',fixture:5,limit:0}});
  } finally {await close();}

  await run('459-trial-clear-and-accounts',async p=>{
    await nav(p,'资料库');await type(p);
    await configure(p,{clearRefusal:'资料库有待核对用量，不能清空。'});
    await nav(p,'打开设置');await nav(p,'外观与关于');
    await button(p,'清空本机数据').click();await button(p,'确认清空').click();
    await button(p,'查看额度与自动整理').click();
    await nav(p,'资料库');await retained(p);
    for(const same of [true,false]){
      await disconnect(p);
      await nav(p,'资料库');await button(section(p),'记试用结论 / 加标签').waitFor();
      await type(p);
      await nav(p,'打开设置');await connect(p,same);
      await nav(p,'资料库');await button(section(p),'记试用结论 / 加标签').waitFor();
      await type(p);
    }
    assert.ok(await privateOnly(p));
    await configure(p,{clearRefusal:null});
    await nav(p,'打开设置');await nav(p,'外观与关于');
    await button(p,'清空本机数据').click();await button(p,'确认清空').click();
    await p.getByRole('heading',{name:'本机数据已清空'}).waitFor();
    await settle(p);
    assert.equal(await note(p).count(),0);
    assert.ok(await privateOnly(p));
    return {writes:0};
  },{prepare:trialFixture,desktopPlatform:'windows'});
}
