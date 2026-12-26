/** CAP-01.5：分页读败、连接换代、远端取消与命令拒绝的恢复路径。 */
import assert from 'node:assert/strict';
import { button } from './flow-helpers.mjs';
import {
  A, B, ITEM, RID, NOTE, STAR, CHECK, starLabel, checkLabel, sources,
  repo, imported, partial, host, result, writes, req, clean, calls, localWrites, unsafe,
  row, view, entry, exact, filters, countTab, allIds, busyOrAbsent,
  barrier, delivered, photo, bind, priorWindow, key, wide, narrow, opts,
} from './inbox-star-fixture.mjs';

export async function runInboxStarRecovery({run,nav}) {
  await run('168-inbox-star-paged-read-retry',async p=>{
    const second='cap015-late-page';
    const rows=Array.from({length:215},(_,i)=>repo({id:'paper-'+i,title:'分页文章-'+i,itemType:'webpage',platform:'web',
      originalUrl:'https://pages.invalid/'+i,normalizedUrl:'https://pages.invalid/'+i,sources:[],userNote:''}));
    rows[139]=repo({id:second,title:'cap015-lab/second',originalUrl:'https://github.com/cap015-lab/second',
      normalizedUrl:'https://github.com/cap015-lab/second',userNote:'第二页仓库'});
    rows[205].fetchStatus='pending'; // 只在第三页。把恢复误当新首屏时会真的触发抓取，不能靠全 skipped 假绿。
    rows[208]=repo();
    const original=rows.map(r=>r.id), expected=original.filter(id=>id!==ITEM);
    const h=host(rows); await bind(p,h);
    const obsolete=barrier('旧追加页快照'), receipt=barrier('第二笔已提交回执');
    let readFails=false, armOld=false;
    h.list=async e=>{
      if(readFails && e.args.status==='pending') throw Error('模拟提交后窗口读取失败');
      if(armOld && e.args.offset===200) { armOld=false; await obsolete.hold(e); }
    };
    h.action=async(cmd,r,e)=>{
      assert.equal(cmd,STAR);
      Object.assign(r,imported,{repositoryId:r.id===ITEM ? RID : '15001:65003'});
      if(r.id===ITEM) readFails=true; else await receipt.hold(e);
      return {...result(r,'imported'),githubRepositoryId:r.id===ITEM?'65001':'65003'};
    };
    const more=button(p,'加载更多');
    try {
      await nav(p,'收集'); await row(p,original[99]).waitFor();
      await more.click(); await row(p,original[199]).waitFor();
      await more.click(); await row(p,original[214]).waitFor();
      assert.deepEqual(await allIds(p),original);
      const action=button(row(p),starLabel);
      await action.scrollIntoViewIfNeeded();
      const anchor=row(p,original[207]);
      const before=(await anchor.boundingBox()).y;
      await action.click();
      const retry=button(p,/^重试刷新$/);
      await retry.waitFor();
      assert.ok(calls(h,'list_inbox').some(e=>e.outcome==='reject' && e.error==='模拟提交后窗口读取失败'));
      assert.deepEqual((await allIds(p)).filter(id=>id!==ITEM),expected,'读败不能清空其余 214 行');
      assert.ok(await busyOrAbsent(action),'成功的 Star 不能重发');
      assert.ok(Math.abs((await anchor.boundingBox()).y-before)<120,'读败不能跳回第一页');
      await photo(p,'write-ok-read-failed');
      const mark=h.ipc.length;
      readFails=false;
      await key(p,retry,'Enter');
      await countTab(p,'待处理 214').waitFor(); await row(p,ITEM).waitFor({state:'detached'});
      await retry.waitFor({state:'hidden'});
      assert.deepEqual(await allIds(p),expected);
      const read=calls(h,'list_inbox',mark);
      assert.deepEqual(read.map(e=>[e.args.status,e.args.offset]),[['pending',0],['pending',200]]);
      assert.deepEqual(read.flatMap(e=>e.returned),expected);
      assert.deepEqual(writes(h),[req(STAR)]);
      assert.deepEqual(h.ipc.slice(mark).filter(e=>e.command==='list_inbox' || e.command==='list_library_view' ||
        e.command==='get_library_detail' || localWrites.has(e.command) || unsafe.test(e.command) || [STAR,CHECK].includes(e.command))
        .map(e=>e.command),['list_inbox','list_inbox'],'只重读当前收集箱，不发库内定位、抓取、同步或写入');
      // 另一次翻页：旧第三页已取快照。第二页的项目入库期间用户改选已入库。
      await countTab(p,'已入库 1').click(); await row(p).waitFor();
      await countTab(p,'待处理 214').click(); await row(p,original[99]).waitFor();
      await more.click(); await row(p,second).waitFor();
      armOld=true; await more.click();
      const late=await obsolete.wait();
      await button(row(p,second),starLabel).click(); await receipt.wait();
      const importedFilter=button(filters(p),/^已入库 \d+$/);
      await importedFilter.click(); receipt.release();
      await countTab(p,'已入库 2').waitFor(); await button(row(p,second),'查看资料库').waitFor();
      obsolete.release(); await delivered(p,late);
      assert.equal(await countTab(p,'已入库 2').getAttribute('aria-pressed'),'true');
      assert.deepEqual(await allIds(p),[second,ITEM]);
      assert.deepEqual(writes(h),[req(STAR),req(STAR,second)]);
      return {...clean(h),readWindow:read.map(e=>e.args),beforeAnchor:before};
    } finally { obsolete.release(); receipt.release(); }
  },opts(wide,'dark'));

  await run('169-inbox-star-connection-generation',async p=>{
    const h=host([repo()]);
    const bHistory=Array.from({length:101},(_,i)=>repo({...imported,id:'b-history-'+i,repositoryId:'15002:'+String(66000+i),
      title:'cap015-b/book-'+i,originalUrl:'https://github.com/cap015-b/book-'+i,normalizedUrl:'https://github.com/cap015-b/book-'+i,
      userNote:'乙的历史条目 '+i,sources:[]}));
    h.accounts[B]=[...bHistory,repo({userNote:'乙的桌灯笔记',sources:[]})];
    await bind(p,h);
    const first=barrier('A 旧 Star 已提交'), second=barrier('A 新连接的补同步');
    h.action=async(cmd,r,e)=>{
      if(e.session===1) {
        assert.equal(cmd,STAR); Object.assign(r,partial);
        const reply=result(r,'starred_pending_sync','旧连接甲回执');
        await first.hold(e); return reply;
      }
      if(e.session===2) { assert.equal(cmd,CHECK); await second.hold(e); throw Error('旧连接乙回执'); }
      assert.equal(e.account,B); assert.equal(cmd,STAR); Object.assign(r,imported,{repositoryId:'15002:65001'});
      return result(r,'imported');
    };
    async function reconnect(to) {
      h.nextAccount=to;
      await button(p,'打开设置').click(); await button(p,'断开连接').click();
      const input=p.locator('input[type=password]'); await input.waitFor();
      assert.equal(h.account,null);
      await input.fill('fixture-only'); await button(p,'连接 GitHub').click(); await button(p,'断开连接').waitFor();
      assert.equal(h.account,to);
      await nav(p,'收集'); await row(p).waitFor();
      assert.match(await p.locator('body').innerText(),/@cap015-reader/);
    }
    async function discard(gate,e,text,action) {
      const start=h.ipc.length;
      const newNote=await row(p).innerText();
      gate.release(); await delivered(p,e);
      assert.equal(await row(p).innerText(),newNote);
      assert.ok(!(await p.locator('body').innerText()).includes(text),'迟到回执不得覆盖提示');
      assert.deepEqual(calls(h,'list_inbox',start),[],'旧连接不得重读新窗口');
      assert.ok(await button(row(p),action).isEnabled());
    }
    try {
      await entry(p,nav,exact(p,NOTE),starLabel); await button(row(p),starLabel).click();
      const old=await first.wait(); await reconnect(A);
      await button(row(p),checkLabel).waitFor(); await discard(first,old,'旧连接甲回执',checkLabel);
      await button(row(p),checkLabel).click(); const oldReject=await second.wait();
      await reconnect(B); await exact(row(p),'乙的桌灯笔记').waitFor();
      assert.equal(await exact(row(p),NOTE).count(),0);
      await discard(second,oldReject,'旧连接乙回执',starLabel);
      assert.deepEqual(writes(h),[req(STAR),req(CHECK,ITEM,A,2)]);
      await button(row(p),starLabel).click(); await countTab(p,'已入库 102').click();
      await row(p,bHistory[99].id).waitFor(); assert.equal(await row(p).count(),0);
      await button(p,'加载更多').click(); await exact(row(p),'乙的桌灯笔记').waitFor();
      const order=[...bHistory.map(r=>r.id),ITEM], show=button(row(p),'查看资料库');
      assert.deepEqual(await allIds(p),order);
      await show.scrollIntoViewIfNeeded(); const y=(await show.boundingBox()).y, start=h.ipc.length;
      await show.click();
      const panel=p.getByRole('tabpanel');
      await exact(panel,'乙的桌灯笔记').waitFor(); assert.equal(await exact(panel,NOTE).count(),0);
      assert.equal(await panel.getByRole('link',{name:sources[0].title}).count(),0);
      assert.deepEqual(calls(h,'get_library_detail',start).map(e=>e.args),[{id:'15002:65001'}]);
      await button(p,'返回收集箱').click(); await show.and(p.locator(':focus')).waitFor();
      assert.equal(await countTab(p,'已入库 102').getAttribute('aria-pressed'),'true');
      assert.deepEqual(await allIds(p),order,'返回后仍是两页完整的 B 窗口');
      assert.ok(Math.abs((await show.boundingBox()).y-y)<=2,'同一行没有移动，恢复详情按钮的滚动锚点');
      await photo(p,'account-b-returned-page-two');
      assert.deepEqual(writes(h),[req(STAR),req(CHECK,ITEM,A,2),req(STAR,ITEM,B,3)]);
      assert.equal(h.accounts[A][0].starImportState,'starred_pending_sync');
      return clean(h);
    } finally { first.release(); second.release(); }
  },opts(wide,'light'));

  await run('170-inbox-star-cancelled-and-denied',async p=>{
    const keep='cap015-kept', denied='cap015-denied';
    const other=(id,slug,extra)=>repo({id,title:'cap015-lab/'+slug,originalUrl:'https://github.com/cap015-lab/'+slug,
      normalizedUrl:'https://github.com/cap015-lab/'+slug,sources:[],userNote:'合成备忘-'+slug,...extra});
    // 第二项是全量同步后已知 GitHub 收藏、尚未单仓绑定的投影，不能降级走 Star。
    const h=host([repo(),other(keep,'kept',{githubStarred:true,retainedLocally:true,repositoryId:'15001:65004'}),
      other(denied,'denied',{})]); await bind(p,h);
    let refusals=0;
    h.action=(cmd,r)=>{
      if(r.id===denied) {
        assert.equal(cmd,STAR);
        if(++refusals===1) throw Error('模拟命令拒绝');
        Object.assign(r,{status:'failed',starImportError:'模拟远端失败'});
        return {...result(r,'failed','模拟远端失败'),githubRepositoryId:null,fullName:null};
      }
      if(cmd===STAR) {
        assert.equal(r.id,ITEM);
        r.starImportState='pending'; // 远端确认并未落盘，本次返回与下次持久读取有意不同。
        return {...result(r,'starred_pending_sync','模拟确认未落盘'),githubStarred:true};
      }
      Object.assign(r,{githubStarred:false,starImportState:'unstarred',status:r.id===keep?'ready':'pending'});
      return {...result(r,'unstarred'),githubRepositoryId:r.id===keep?'65004':'65001'};
    };
    await priorWindow(p,async old=>{
      await nav(old,'收集'); const fresh=button(row(old),starLabel);
      await key(old,fresh,'Enter');
      await button(row(old),checkLabel).waitFor(); await photo(old,'partial-before-close');
    });
    await nav(p,'收集'); await button(row(p),checkLabel).waitFor();
    assert.equal(await button(row(p),starLabel).count(),0);
    assert.deepEqual(writes(h),[req(STAR)]);
    await key(p,button(row(p),checkLabel),'Space');
    const cancelled=/未收藏|没有收藏|已取消(?:了)?(?:收藏|\s*Star)/;
    await row(p).getByText(cancelled).first().waitFor();
    assert.match(await row(p).innerText(),/未保留|没有保留|未入库|没有入库|未留存/);
    assert.equal(await view(p).count(),0);
    assert.equal(await button(row(p,keep),starLabel).count(),0);
    await key(p,button(row(p,keep),checkLabel),'Enter');
    await countTab(p,'已入库 1').click(); await view(p,keep).waitFor();
    assert.match(await row(p,keep).innerText(),cancelled);
    assert.match(await row(p,keep).innerText(),/保留|留存/);
    await countTab(p,'待处理 2').click();
    const action=button(row(p,denied),starLabel);
    await action.click(); await p.getByText(/模拟命令拒绝/).first().waitFor();
    assert.deepEqual(writes(h),[req(STAR),req(CHECK),req(CHECK,keep),req(STAR,denied)]);
    await photo(p,'rejected');
    await action.click(); await countTab(p,'失败 1').click(); await row(p,denied).waitFor();
    assert.match(await row(p,denied).innerText(),/模拟远端失败/);
    assert.equal(await view(p,denied).count(),0);
    assert.deepEqual(writes(h),[req(STAR),req(CHECK),req(CHECK,keep),req(STAR,denied),req(STAR,denied)]);
    return clean(h);
  },opts(narrow,'dark'));
}
