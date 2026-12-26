/** 试用前收集箱回归。所有写入使用现有合成宿主。 */
import assert from 'node:assert/strict';
import * as cap from './inbox-star-fixture.mjs';
import { isolated, painted } from './macos-notice-host.mjs';

const button = (scope, name) => scope.getByRole('button', { name, exact: true });
const prompt = p => p.getByRole('complementary', { name: '新版提醒' });
const feedback = p => p.getByRole('status').filter({ hasText: /已收藏并加入资料库|已在 GitHub 收藏，本机还没同步|收藏结果待核对/ });
const rect = locator => locator.evaluate(el => {
  const { x,y,bottom,width,height } = el.getBoundingClientRect();
  return { x,y,bottom,width,height, inView:y<innerHeight&&bottom>0,
    clickable:el.contains(document.elementFromPoint(x+width/2,y+height/2)) };
});
const block = () => {
  let release;
  const wait = new Promise(resolve => { release = resolve; });
  return { wait, release };
};
function sampleRows() {
  return Array.from({ length:24 }, (_, i) => i===17 ? cap.repo() : cap.repo({
    id:'trial-'+(i+1), title:'trial/sample-'+(i+1), originalUrl:'https://github.com/trial/sample-'+(i+1),
    normalizedUrl:'https://github.com/trial/sample-'+(i+1), sources:[],
  }));
}

export async function runTrialInbox({ run, nav, output }) {
  const test = cap.registration(run,output);
  await test('188-inbox-visible-receipt', async p => {
    const h=cap.host(sampleRows());
    h.action=(cmd,r)=>{
      assert.equal(cmd,cap.STAR);
      Object.assign(r,cap.imported,{repositoryId:r.id===cap.ITEM?cap.RID:'15001:'+r.id.split('-')[1]});
      return cap.result(r,'imported');
    };
    await cap.bind(p,h); await nav(p,'收集');
    const row=cap.row(p);
    await button(row,cap.starLabel).click();
    await row.waitFor({state:'detached'});
    const receipt=p.locator('[data-inbox-receipt-id="'+cap.ITEM+'"]');
    await receipt.waitFor();
    await painted(p);
    assert.equal((await rect(receipt)).inView,false,'原来的回执确实在视口外');
    const toast=feedback(p);
    await toast.waitFor();
    assert.equal(await toast.count(),1);
    assert.match(await toast.innerText(), new RegExp(cap.NAME));
    assert.equal(await p.getByRole('heading',{name:'收集',exact:true}).count(),1,'成功不应自动跳页');
    await cap.photo(p,'visible-receipt');
    await button(toast,'查看资料库').click();
    await p.getByRole('tabpanel').getByText(cap.NOTE,{exact:true}).waitFor();
    assert.ok(cap.calls(h,'get_library_detail').some(e=>e.args.id===cap.RID));
    await nav(p,'收集');
    for (let i=1;i<=3;i++) {
      const row=cap.row(p,'trial-'+i);
      await button(row,cap.starLabel).click();
      await row.waitFor({state:'detached'});
    }
    const collapse=button(p,'收起回执');
    await collapse.click();
    assert.equal(await p.locator('[data-inbox-receipt-id]').count(),0);
    await button(p,'展开回执（4）').click();
    assert.equal(await p.locator('[data-inbox-receipt-id]').count(),4);
    assert.deepEqual(cap.calls(h,cap.STAR).map(e=>e.args.request.itemId),[cap.ITEM,'trial-1','trial-2','trial-3']);
    return cap.clean(h);
  },cap.opts(cap.wide,'light'));

  await test('189-inbox-visible-recovery-result',async p=>{
    const h=cap.host(sampleRows());
    let mode='partial', gate=block();
    h.action=async (cmd,r)=>{
      assert.equal(cmd,cap.STAR);
      await gate.wait;
      if(mode==='unknown') throw Error('模拟连接中断');
      Object.assign(r,cap.partial);
      return cap.result(r,'starred_pending_sync','模拟本机写入中断');
    };
    await cap.bind(p,h); await nav(p,'收集');
    const input=p.getByRole('textbox',{name:'粘贴内容'});
    for (const [id, message] of [[cap.ITEM,'已在 GitHub 收藏，本机还没同步'],['trial-20','收藏结果待核对']]) {
      const row=cap.row(p,id);
      await button(row,cap.starLabel).click();
      await button(row,cap.starLabel).filter({hasText:'收藏中…'}).waitFor();
      await input.click();
      // 瘦身后首行在宽屏仍可能可见；确保输入框聚焦即可，不强要求首行被挤出视口。
      assert.equal((await rect(input)).inView,true);
      gate.release();
      const status=feedback(p).filter({hasText:message});
      await status.waitFor();
      assert.equal(await button(status,'查看资料库').count(),0);
      assert.equal(await input.evaluate(el=>document.activeElement===el),true,'回执不能抢焦点');
      assert.equal(await button(status,cap.starLabel).count(),0);
      mode='unknown';
      gate=block();
    }
    assert.equal(cap.calls(h,cap.STAR).length,2);
    return cap.clean(h);
  },cap.opts(cap.wide,'light'));

  for (const [id, viewport, theme] of [[190,cap.narrow,'dark'],[191,cap.wide,'light']]) {
    const capture=cap.opts(viewport,theme);
    const notice=isolated((_n,_t,opts)=>opts,output,'unused',theme,viewport,()=>{}).prepare;
    const prepare=Function('name','('+capture.prepare+')(name);('+notice+')(name);');
    await test(id+'-inbox-toast-priority',async p=>{
      const h=cap.host(sampleRows());
      h.action=(cmd,r)=>{
        assert.equal(cmd,cap.STAR);
        Object.assign(r,cap.imported);
        return cap.result(r,'imported');
      };
      await cap.bind(p,h); await nav(p,'收集');
      await button(cap.row(p),cap.starLabel).click();
      await cap.row(p).waitFor({state:'detached'});
      await button(cap.row(p,'trial-17'),'归档').click();
      const undo=button(p,'撤销');
      await undo.waitFor();
      await p.waitForFunction(()=>window.__REL02_HOST__.pending.length===1);
      await p.evaluate(()=>window.__REL02_HOST__.pending.shift()());
      await p.waitForFunction(()=>window.__REL02_HOST__.calls.some(x=>x.outcome==='available'));
      await painted(p);
      for(const name of ['找方案','收集']) assert((await rect(button(p,name))).clickable,name+' 必须可点');
      assert.equal(await prompt(p).isVisible(),false);
      assert.equal(await p.evaluate(()=>Object.values(localStorage).includes('seen')),false,'延后展示不能写成已提示');
      const toast=feedback(p);
      assert.equal(await toast.count(),1);
      await cap.photo(p,'messages');
      for (const message of [toast, p.getByRole('status').filter({has:undo})]) {
        const overlap = await message.evaluate(el => {
          const {x,y,width,height} = el.getBoundingClientRect();
          return document.elementsFromPoint(x+width/2,y+height/2)
            .some(node => node.closest('[data-inbox-item-id], nav[aria-label="主导航"]'));
        });
        assert.equal(overlap, false, '提示条不能盖住收集列表或主导航');
      }
      await cap.key(p,undo,'Enter');
      await cap.row(p,'trial-17').waitFor();
      assert.deepEqual(cap.calls(h,'set_inbox_status').map(e=>e.args.status),['archived','pending']);
      // 点击导航离开收集页，卸载结果提示。暂避的更新提醒应自动归位。
      await button(p,'找方案').click();
      await p.getByRole('textbox',{name:'你想解决什么'}).waitFor();
      await prompt(p).waitFor();
      await button(prompt(p),'查看更新').click();
      await p.getByRole('region',{name:'应用更新'}).waitFor();
      assert.equal(cap.calls(h,cap.STAR).length,1);
      return cap.clean(h,['set_inbox_status']);
    },{...capture,prepare});
  }

  await test('192-inbox-compact-and-conflict',async p=>{
    const h=cap.host([cap.repo({identityConflict:true})]);
    await cap.bind(p,h); await nav(p,'收集');
    const row=cap.row(p);
    await row.waitFor();
    const target=row.getByText('当前 GitHub 账号 @cap015-reader · '+cap.NAME,{exact:true});
    const warning=row.getByRole('note').filter({hasText:/请先核对/});
    assert((await rect(target)).inView,'窄窗首屏能看到第一条的账号和仓库');
    assert((await rect(target)).clickable,'第一条账号和项目不能被底部导航遮挡');
    await warning.waitFor();
    assert.equal(await button(row,cap.starLabel).count(),0);
    assert.equal(await button(row,cap.checkLabel).count(),0);
    await cap.photo(p,'compact');
    const input=p.getByRole('textbox',{name:'粘贴内容'});
    await input.fill('https://x.com/fixture/status/42');
    await p.getByRole('button',{name:/加入收集箱|只放链接/}).first().waitFor();
    assert.equal(cap.calls(h,cap.STAR).length,0);
    return cap.clean(h);
  },cap.opts(cap.narrow,'dark'));

  await test('194-inbox-receipt-filter-switch', async p => {
    const h=cap.host(sampleRows());
    h.action=(cmd,r)=>{
      assert.equal(cmd,cap.STAR);
      Object.assign(r,cap.imported);
      return cap.result(r,'imported');
    };
    await cap.bind(p,h); await nav(p,'收集');
    await button(cap.row(p),cap.starLabel).click();
    await cap.row(p).waitFor({state:'detached'});
    const stale=button(feedback(p),'查看资料库');
    await stale.waitFor();
    await button(cap.row(p,'trial-15'),'归档').click();
    const undo=button(p,'撤销');
    await undo.waitFor();
    assert(await stale.isVisible());
    await cap.countTab(p,'已入库 1').click();
    await cap.row(p).waitFor();
    assert.equal(await stale.count(),0,'切换筛选后不能保留原页签失效的资料库入口');
    assert(await undo.isVisible(),'切换筛选只清理收藏提示，保留归档撤销');
    await undo.click();
    await cap.view(p).click();
    await p.getByRole('tabpanel').getByText(cap.NOTE,{exact:true}).waitFor();
    assert.ok(cap.calls(h,'get_library_detail').some(e=>e.args.id===cap.RID));
    assert.deepEqual(cap.calls(h,'set_inbox_status').map(e=>e.args.status),['archived','pending']);
    assert.equal(cap.calls(h,cap.STAR).length,1);
    return cap.clean(h,['set_inbox_status']);
  },cap.opts(cap.wide,'light'));
}
