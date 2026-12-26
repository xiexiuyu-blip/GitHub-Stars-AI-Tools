/** CAP-01.5：入口、补同步、详情往返与非仓库负对照。按日常编号顺序注册。 */
import assert from 'node:assert/strict';
import { button } from './flow-helpers.mjs';
import {
  A, ITEM, RID, NAME, NOTE, STAR, CHECK, starLabel, checkLabel, sources,
  repo, imported, partial, controls, host, result, writes, req, clean, calls,
  row, view, entry, exact, countTab, busyOrAbsent, barrier, point, photo,
  bind, priorWindow, tabTo, key, registration, wide, narrow, opts,
} from './inbox-star-fixture.mjs';
import { runInboxRecheck } from './inbox-recheck.mjs';
import { runInboxStarRecovery } from './inbox-star-recovery.mjs';

async function restored(p,id=ITEM) {
  const target=view(p,id);
  await target.waitFor();
  await p.waitForFunction(id=>document.activeElement?.dataset.inboxDetailId===id,id);
  const pointAfter=await point(p);
  assert.equal(pointAfter.detail,id);
  assert.ok(await target.evaluate(e=>{
    const b=e.getBoundingClientRect();return e.contains(document.elementFromPoint(b.x+b.width/2,b.y+b.height/2));
  }),'返回焦点被遮挡');
  return pointAfter;
}
async function detail(p,h,open,failOnce=false) {
  const mark=h.ipc.length;
  h.failDetail=failOnce;
  await open();
  if (failOnce) {
    await exact(p,'模拟详情读取失败').first().waitFor();
    await button(p,'返回收集箱').waitFor();
    await photo(p,'detail-read-error');
    await key(p,button(p,'重试'),'Enter');
  }
  const panel=p.getByRole('tabpanel');
  await exact(panel,NOTE).waitFor();
  // SectionTitle 的图标是 aria-hidden 的连字文本；按可访问名称查标题，不按 textContent 查。
  const heading = name => panel.getByRole('heading',{level:3,name,exact:true});
  await heading('收集备注').waitFor();
  await heading('推荐出处').waitFor();
  const recommendations = panel.getByRole('list').filter({
    has:p.getByRole('link',{name:sources[0].title,exact:true}),
  });
  assert.equal(await recommendations.getByRole('link').count(),sources.length,'推荐出处应恰好两条');
  for (const s of sources) {
    const link=recommendations.getByRole('link',{name:s.title,exact:true});
    assert.equal(await link.getAttribute('href'),s.originalUrl);
  }
  assert.equal(await p.getByRole('link',{name:'打开 GitHub',exact:true}).getAttribute('href'),'https://github.com/'+NAME);
  assert.ok(!calls(h,'list_library_view',mark).some(e=>e.args.filters?.keyword),'单仓详情不能借原搜索或按名称查首行');
  const reads=calls(h,'get_library_detail',mark);
  assert.deepEqual(reads.map(e=>e.args),Array.from({length:failOnce?2:1},()=>({id:RID})),'始终按本机 ID 读详情，不选同名首行');
  await photo(p,'detail-sources');
  await key(p,button(p,'返回收集箱'),'Enter');
}

export async function runInboxStar({run:baseRun,nav,output}) {
  const run=registration(baseRun,output);
  await run('164-inbox-star-fresh-double',async p => {
    const h = host([repo()]); await bind(p,h);
    const gate = barrier('首次 Star 进入替身');
    h.action = async (cmd,r,e) => {
      assert.equal(cmd,STAR); await gate.hold(e); Object.assign(r,imported); return result(r,'imported');
    };
    try {
      await entry(p,nav,p.getByText(NOTE,{exact:true}),starLabel);
      const target = row(p);
      assert.match(await p.locator('body').innerText(),/@cap015-reader/);
      assert.ok((await target.innerText()).includes(NAME));
      assert.deepEqual(writes(h),[]);
      const submit=button(target,starLabel);
      await submit.scrollIntoViewIfNeeded(); await photo(p,'confirm-account');
      await submit.dblclick(); await gate.wait();
      assert.deepEqual(writes(h),[req(STAR)]);
      assert.ok(await busyOrAbsent(submit)); assert.ok(await busyOrAbsent(button(target,'归档')));
      await nav(p,'今日'); await nav(p,'收集');
      gate.release();
      await countTab(p,'已入库 1').waitFor(); await countTab(p,'待处理 0').waitFor();
      assert.equal(await countTab(p,'待处理 0').getAttribute('aria-pressed'),'true');
      // 原行已移出；必须从成功入口直接读到同一资料，不让测试代用户改筛选。
      const show=button(p,'查看资料库');
      await detail(p,h,()=>show.click());
      assert.ok(await view(p).isVisible(),'返回后有按原条目定位的入口');
      await restored(p);
      assert.deepEqual(writes(h),[req(STAR)]);
      return clean(h);
    } finally { gate.release(); }
  },opts(wide,'light'));

  await run('165-inbox-star-reopen-reconcile',async p => {
    const earlier=repo({...partial,id:'cap015-already',title:'cap015-lab/already',userNote:'上次待补记录',
      originalUrl:'https://github.com/cap015-lab/already',normalizedUrl:'https://github.com/cap015-lab/already',
      repositoryId:'15001:65005',retainedLocally:true,sources:[]});
    const h = host([repo(),earlier]); await bind(p,h);
    await entry(p,nav,exact(p,earlier.userNote),checkLabel);
    assert.equal(await view(p,earlier.id).count(),0,'已有本机行不等于后处理完成');
    assert.deepEqual(writes(h),[]);
    let attempt=0;
    h.action = (cmd,r) => {
      assert.equal(r.id,ITEM);
      if (cmd===STAR) { Object.assign(r,partial); return result(r,'starred_pending_sync',r.starImportError); }
      assert.equal(cmd,CHECK);
      if (++attempt===1) {
        r.starImportError='模拟补同步读失败';
        return result(r,'starred_pending_sync',r.starImportError);
      }
      Object.assign(r,imported,{starImportError:''}); return result(r,'imported');
    };
    await priorWindow(p,async old=>{
      await nav(old,'收集'); await key(old,button(row(old),starLabel),'Enter');
      await button(row(old),checkLabel).waitFor(); await photo(old,'partial-before-close');
    });
    // 这次核对的是刚才真实点击并返回部分成功的 ITEM，不是上面的历史对照行。
    await nav(p,'收集'); await button(row(p),checkLabel).waitFor();
    assert.equal(new Set(calls(h,'list_inbox').map(e=>e.page)).size,2);
    assert.equal(await button(row(p),starLabel).count(),0);
    assert.deepEqual(writes(h),[req(STAR)]);
    const action=button(row(p),checkLabel);
    await tabTo(p,action); await photo(p,'reopened-keyboard'); await p.keyboard.press('Space');
    await p.getByText(/模拟补同步读失败/).first().waitFor();
    assert.deepEqual(writes(h),[req(STAR),req(CHECK)]);
    assert.equal(await button(row(p),starLabel).count(),0);
    await key(p,action,'Enter'); await countTab(p,'已入库 1').waitFor();
    assert.deepEqual(writes(h),[req(STAR),req(CHECK),req(CHECK)]);

    const candidate=repo({id:'cap015-name-hint',repositoryId:RID,candidateGithubId:'65001',githubStarred:true});
    h.accounts[A].push(candidate);
    await countTab(p,'已入库 1').click(); await countTab(p,'待处理 2').click();
    const hint=row(p,candidate.id);
    await hint.locator('summary', { hasText: '核对详情' }).click();
    await hint.getByText(/GitHub ID 65001/).waitFor(); assert.equal(await view(p,candidate.id).count(),0);
    await photo(p,'displayed-candidate');
    const before=writes(h).length, reason='没有可唯一核实的本机仓库身份，原有资料未改动。';
    Object.assign(candidate,{repositoryId:A+':65002',candidateGithubId:'65002'});
    h.action=(cmd,r)=>{ assert.equal(cmd,CHECK); assert.equal(r.candidateGithubId,'65002'); throw Error(reason); };
    await hint.getByText(/GitHub ID 65001/).waitFor();
    await button(hint,checkLabel).click();
    await hint.getByRole('alert').filter({hasText:reason}).waitFor();
    await hint.getByText(/GitHub ID 65002/).waitFor();
    assert.deepEqual(writes(h).slice(before),[req(CHECK,candidate.id)]);
    assert.equal(await view(p,candidate.id).count(),0);
    assert.equal(await button(hint,starLabel).count(),0);
    await photo(p,'changed-before-confirm');
    return clean(h);
  },opts(narrow,'dark'));

  await run('166-inbox-star-imported-return',async p => {
    const h = host([repo(imported)]); await bind(p,h);
    await priorWindow(p,async old=>{
      await nav(old,'收集'); await exact(old,'没有待处理的链接。').waitFor();
    });
    await nav(p,'收集'); await exact(p,'没有待处理的链接。').waitFor();
    assert.equal(await countTab(p,'已入库 1').count(),1,'重开后缺少持久筛选：已入库 1');
    assert.equal(new Set(calls(h,'list_inbox').map(e=>e.page)).size,2);
    // 资料库先有自己的查询。详情临时按 ID 定位，退出后不能覆盖原快照。
    const search=p.getByRole('textbox',{name:'搜索资料库'});
    await nav(p,'资料库'); const filler=p.getByTitle('cap015-lab/book-1',{exact:true});
    await filler.waitFor(); await search.fill('库内原搜索'); await filler.waitFor({state:'hidden'});
    assert.equal(calls(h,'list_library_view').at(-1).args.filters.keyword,'库内原搜索');
    await nav(p,'收集'); await key(p,countTab(p,'已入库 1'),'Enter'); await row(p).waitFor();
    const query=calls(h,'list_inbox').at(-1);
    assert.deepEqual(query.args,{status:'imported',limit:100,offset:0});
    assert.deepEqual(query.returned,[ITEM]);
    await exact(row(p),NOTE).waitFor();
    const origins=row(p).locator('summary').filter({hasText:'出处 2 条'});
    await key(p,origins,'Enter');
    for (const s of sources) await button(row(p),s.title).waitFor();
    const first=button(row(p),sources[0].title);
    await key(p,first,'Enter');
    const dialog=p.getByRole('dialog',{name:'原文与候选'});
    await dialog.getByText('合成原文：'+sources[0].title,{exact:true}).waitFor();
    await p.keyboard.press('Escape'); await dialog.waitFor({state:'hidden'});
    await first.and(p.locator(':focus')).waitFor(); // 等待关闭动画和焦点还原，而不是测试动画的帧数
    assert.equal((await view(p).innerText()).trim(),'查看资料库');
    await detail(p,h,()=>key(p,view(p),'Enter'),true);
    assert.equal(await countTab(p,'已入库 1').getAttribute('aria-pressed'),'true');
    await restored(p); await photo(p,'returned-focus');
    await nav(p,'资料库'); await search.waitFor();
    assert.equal(await search.inputValue(),'库内原搜索');
    await p.getByTitle('cap015-neighbour/lantern',{exact:true}).waitFor();
    assert.equal(calls(h,'list_library_view').at(-1).args.filters.keyword,'库内原搜索');
    assert.deepEqual(writes(h),[]);
    return clean(h);
  },opts(narrow,'light'));

  await run('167-inbox-star-nonrepository-control',async p => {
    const h=host(controls()); await bind(p,h); await nav(p,'收集');
    for (const r of h.accounts[A]) await p.getByTitle(r.title,{exact:true}).waitFor();
    const collect=button(p,'把 1 个新的放进收集箱'); await collect.waitFor();
    const open=p.locator('button[aria-expanded]').filter({hasText:/GitHub/});
    await open.click();
    await p.getByRole('link',{name:'cap015-lab/paper',exact:true}).waitFor();
    const noRemote=async()=>{
      for (const role of ['button','link']) assert.equal(await p.getByRole(role,{name:/在 GitHub 收藏|补本机同步/}).count(),0);
      assert.deepEqual(writes(h),[]);
    };
    await noRemote(); await photo(p,'negative-unselected');
    // 这部分同样跑在改前构建，不依赖新增 data-inbox-*。
    await p.getByTitle(sources[0].title,{exact:true}).hover(); await button(p,'编辑备注').first().click();
    const edit=p.getByRole('textbox',{name:'编辑备注'}); await edit.waitFor();
    await p.keyboard.insertText('中文合成备注');
    assert.deepEqual(calls(h,'set_inbox_note'),[],'只有确认才保存备注');
    await p.keyboard.press('Enter'); await exact(p,'中文合成备注').waitFor();
    assert.deepEqual(calls(h,'set_inbox_note').map(e=>e.args),[{id:sources[0].id,note:'中文合成备注'}]);
    await collect.click(); await countTab(p,'待处理 5').waitFor();
    assert.deepEqual(calls(h,'commit_capture_batch').map(e=>e.args),
      [{text:'https://github.com/cap015-lab/paper',sourceContext:'来自文章：'+sources[0].title}]);
    const title=p.getByTitle('cap015-lab/paper',{exact:true});
    const paper=h.accounts[A].find(r=>r.id==='cap015-paper');
    Object.assign(paper,{repositoryId:A+':65003',candidateGithubId:'65003',githubStarred:true});
    await title.hover(); await button(p,'归档').first().click();
    await countTab(p,'已归档 1').click(); await title.waitFor(); await noRemote();
    const archived=row(p,paper.id);
    await archived.locator('summary', { hasText: '核对详情' }).click();
    await archived.getByText(/GitHub ID 65003/).waitFor();
    assert.equal(await view(p,paper.id).count(),0);
    assert.doesNotMatch(await archived.innerText(),/请确认是要关联的项目/);
    await photo(p,'archived-candidate');
    await title.hover(); await button(p,'恢复').click(); await countTab(p,'待处理 5').click(); await title.waitFor();
    assert.deepEqual(calls(h,'set_inbox_status').map(e=>e.args),
      [{id:'cap015-paper',status:'archived'},{id:'cap015-paper',status:'pending'}]);
    assert.deepEqual(writes(h),[]);
    return clean(h,['set_inbox_note','commit_capture_batch','set_inbox_status']);
  },opts(wide,'dark'));

  await runInboxStarRecovery({run,nav});
  await runInboxRecheck({run:baseRun,nav,output});
}
