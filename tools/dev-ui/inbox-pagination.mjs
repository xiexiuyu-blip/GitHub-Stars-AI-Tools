import assert from 'node:assert/strict';

// 写数据库和把响应交给页面是两个时刻。冻结结果后再放行，复现已经提交但页面还没收到通知的窗口。
function prepare(name) {
  // 主导航对照只用一条未绑定的 ready 记录；原分页样本保持 215 条。
  const single = ['160', '161'].includes(name.split('-')[0]);
  const rows = Array.from({length:single ? 1 : 215}, (_, i) => {
    const n = single ? 214 : 215 - i;
    return {
      id:String(n), title:'分页项目-' + n, itemType:'webpage', platform:'web',
      originalUrl:'https://example.invalid/'+n, normalizedUrl:'https://example.invalid/'+n,
      status:[3,214].includes(n) ? 'ready' : 'pending',
      fetchStatus:!single && [1,3,214].includes(n) ? 'failed' : 'skipped', repositoryId:null,
      userNote:'', sourceContext:'', createdAt:'2026-01-01T00:00:00Z',
    };
  });
  const api = window.__TAURI_INTERNALS__;
  const raw = api.invoke;
  const second = name.startsWith('160-')
    ? [{...rows[0], status:'archived', fetchStatus:'pending'}]
    : [{...rows[0], status:'pending'}, {...rows[0], id:'314', title:'分页项目-314'}];
  const state = window.inboxTest = { rows, account:1, holds:{}, calls:[], commits:[], fetches:0 };
  api.invoke = async (cmd, args) => {
    if (single && cmd === 'fetch_inbox_pending') {
      state.fetches++;
      // 原文仍在队列，本批未处理。用调用数区分本地列表读取和联网读取。
      return {done:0, failed:0, skipped:0, remaining:state.rows.filter(r=>r.fetchStatus==='pending' && r.status!=='archived').length};
    }
    if (single && ['clear_github_token','save_github_token'].includes(cmd)) {
      const reply = await raw(cmd,args);
      state.account = cmd === 'save_github_token' ? reply.id : null;
      state.rows = state.account === 1 ? rows : state.account === 2 ? second : [];
      return reply;
    }
    if (!['list_inbox','set_inbox_status'].includes(cmd)) return raw(cmd,args);
    const {status, id, offset, limit} = args;
    const key = id ? 'write' : offset ? 'next' : limit === 200 ? 'undo' : limit === 1 ? 'count' : 'first';
    const gate = state.holds[key];
    if (gate) delete state.holds[key];
    state.calls.push({key,offset,limit,status,id,...(single ? {account:state.account} : {})});
    if (gate?.fail === true) throw Error('模拟失败');
    let reply;
    if (id) {
      state.rows.find(r=>r.id===id).status = status;
      state.commits.push([state.account,id,status]);
    } else {
      const pending = state.rows.filter(r=>r.status!=='archived');
      const archived = state.rows.filter(r=>r.status==='archived');
      const failed = pending.filter(r=>r.fetchStatus==='failed');
      const items = {pending,archived,failed}[status];
      reply = structuredClone({items:items.slice(offset,offset+limit),totalCount:items.length,
        counts:{pending:pending.length,ready:pending.filter(r=>r.status==='ready').length,archived:archived.length,failed:failed.length}});
    }
    if (gate) await new Promise(resolve=>{state[gate.label]=resolve});
    if (gate?.fail === 'late') throw Error('旧首屏晚到的错误');
    return reply;
  };
}

const button = (p,name)=>p.getByRole('button',{name,exact:true}).first();
const more = p=>button(p,'加载更多');
const row = (p,n)=>p.getByTitle('分页项目-'+n,{exact:true});
const hold = (p,key,fail=false,label=key)=>p.evaluate(([k,fail,label])=>{
  window.inboxTest.holds[k]={fail,label};
},[key,fail,label]);
const held = (p,key)=>p.waitForFunction(k=>!!window.inboxTest[k],key);
async function release(p,key) {
  await held(p,key);
  await p.evaluate(k=>{
    window.inboxTest[k]();
    delete window.inboxTest[k];
  },key);
  await p.evaluate(()=>new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(()=>r(true)))));
}
async function archive(p,n) {
  await row(p,n).hover();
  await row(p,n).locator('xpath=../..').getByRole('button',{name:'归档',exact:true}).click();
}
async function check(p,n,archived=[]) {
  const ids = Array.from({length:215},(_,i)=>215-i).filter(id=>!archived.includes(id));
  const counts = [ids.length,ids.filter(i=>[1,3,214].includes(i)).length,archived.length];
  await p.waitForFunction(size=>document.querySelectorAll('b[title^="分页项目-"]').length===size,n);
  const actual = await p.locator('b[title^="分页项目-"]').evaluateAll(nodes=>nodes.map(el=>Number(el.title.split('-')[1])));
  assert.deepEqual(actual,ids.slice(0,n));
  const badges = [...(await p.locator('body').innerText()).matchAll(/(?:待处理|失败|已归档) (\d+)/g)].map(m=>+m[1]);
  assert.deepEqual(badges.slice(0,3),counts);
  assert.equal(await more(p).count(),Number(n<ids.length));
}
export { prepare, row, hold, held, release, archive };

export async function runInboxPagination({run,nav}) {
  const test = (name,fn)=>run(name,async p=>{
    await nav(p,'收集');
    await check(p,100);
    await fn(p);
    return p.evaluate(()=>window.inboxTest.calls);
  },{prepare});
  for (const [id,pageFirst] of [[143,false],[144,true]]) {
    await test(id+'-inbox-write-first',async p=>{
      await hold(p,'write');
      await archive(p,116);
      await held(p,'write');
      assert.equal(await p.evaluate(()=>window.inboxTest.rows[99].status),'archived');
      await hold(p,'next');
      await more(p).click();
      const started = await p.evaluate(()=>!!window.inboxTest.next);
      if (started && pageFirst) await release(p,'next');
      await release(p,'write');
      if (!started || !pageFirst) await release(p,'next');
      await check(p,199,[116]);
      await more(p).click();
      await check(p,214,[116]);
    });
  }
  await test('145-inbox-page-before-write',async p=>{
    await hold(p,'next');await more(p).click();await held(p,'next');
    await archive(p,214);await check(p,99,[214]);
    await release(p,'next');await check(p,199,[214]);
    await more(p).click();await check(p,214,[214]);
  });
  for (const [id,target] of [[146,214],[147,3]]) {
    await test(id+'-inbox-undo-window',async p=>{
      await more(p).click();await check(p,200);
      await more(p).click();await check(p,215);
      await row(p,target).evaluate(e=>e.scrollIntoView({block:'center'}));
      const y = (await row(p,target).boundingBox()).y;
      await archive(p,target);await check(p,214,[target]);
      await button(p,'撤销').click();await check(p,215);
      assert(Math.abs((await row(p,target).boundingBox()).y-y)<=2);
    });
  }
  for (const [id,loadFirst] of [[148,true],[149,false]]) {
    await test(id+'-inbox-undo-load-archive',async p=>{
      await more(p).click();await check(p,200);
      await archive(p,214);await check(p,199,[214]);
      await hold(p,'undo');await button(p,'撤销').click();await held(p,'undo');
      await hold(p,'next');await more(p).click();await held(p,'next');
      await archive(p,16);await check(p,199,[16]);
      for(const k of loadFirst?['next','undo']:['undo','next'])await release(p,k);
      await check(p,214,[16]);
    });
  }
  await test('150-inbox-tab',async p=>{
    await hold(p,'next');await more(p).click();await held(p,'next');
    await p.getByText('失败 3',{exact:true}).click();await row(p,1).waitFor();
    await release(p,'next');
    assert.deepEqual(await p.locator('b[title^="分页项目-"]').allInnerTexts(),[214,3,1].map(n=>'分页项目-'+n));
    await p.getByText('待处理 215',{exact:true}).click();await check(p,100);
    await more(p).click();await check(p,200);
  });
  await test('151-inbox-retry',async p=>{
    await hold(p,'write',true);await archive(p,116);
    await p.waitForFunction(()=>!window.inboxTest.holds.write);
    await check(p,100);await archive(p,116);await check(p,99,[116]);
    await hold(p,'next',true);await more(p).click();
    await p.waitForFunction(()=>!window.inboxTest.holds.next);
    await check(p,99,[116]);await more(p).click();await check(p,199,[116]);
  });

  // 先冻结旧页签首屏快照，再控制新的撤销回读。两次读取的参数可能完全相同。
  for (const [id,order] of [[152,'control'],[153,'late'],[154,'error'],[155,'early'],[156,'retry'],[157,'failed']]) {
    await test(id+'-inbox-tab-undo-'+order,async p=>{
      await archive(p,214);
      await check(p,99,[214]);
      await hold(p,'first',order==='error' ? 'late' : false,'old');
      const failed = order==='failed';
      await p.getByText(failed?'失败 2':'已归档 1',{exact:true}).click();
      await held(p,'old');
      if (order==='control') {
        await release(p,'old');
        await row(p,214).waitFor();
      }
      await hold(p,'first',order==='retry' ? 'late' : false,'fresh');
      await button(p,'撤销').click();
      await held(p,'fresh');
      if (order==='early') await release(p,'old');
      if (order==='control'||order==='early') {
        // 写入已经成功，新列表仍在路上。此时也不能再把 ready 改成 pending。
        await tryObsoleteRestore(p);
        await verifyWrites(p);
      }
      await release(p,'fresh');
      if (order==='retry') {
        await p.waitForFunction(()=>window.inboxTest.calls.filter(c=>c.status==='archived'&&!c.id).length===3);
      }
      await p.getByText('待处理 215',{exact:true}).waitFor();
      const loading = await p.getByText('正在读取收集箱…',{exact:true}).count();
      if (order!=='control' && order!=='early') await release(p,'old');
      await tryObsoleteRestore(p);
      await verifyWrites(p);
      assert.equal(loading,0,'新结果必须能独立结束加载');
      assert.equal(await button(p,'恢复').count(),0);
      assert.equal(await p.getByRole('button',{name:'重试',exact:true}).count(),failed?3:0,'失败页只有逐项重试，首屏没有错误提示');
      assert.equal(await p.getByText('正在读取收集箱…',{exact:true}).count(),0);
      const rows = await p.locator('b[title^="分页项目-"]').allInnerTexts();
      assert.deepEqual(rows,failed?[214,3,1].map(n=>'分页项目-'+n):[]);
      if (!failed) await p.getByText('还没有归档的链接。',{exact:true}).waitFor();
      for (const label of ['待处理 215','失败 3','已归档 0']) {
        assert.equal(await p.getByText(label,{exact:true}).count(),1);
      }
      assert.equal(await more(p).count(),0);
      await p.getByText('待处理 215',{exact:true}).click();
      await check(p,100);
      await verifyWrites(p);
    });
  }
  await test('158-inbox-undo-restore-pending',async p=>{
    await archive(p,214);
    await check(p,99,[214]);
    await p.getByText('已归档 1',{exact:true}).click();
    await row(p,214).hover();
    await row(p,214).locator('xpath=../..').getByRole('button',{name:'恢复',exact:true}).click();
    await p.getByText('还没有归档的链接。',{exact:true}).waitFor();
    await hold(p,'first',false,'old');
    await p.getByText('待处理 215',{exact:true}).click();
    await held(p,'old');
    // 归档和恢复的提示可能同时在场，只撤销刚刚的恢复。
    await p.getByRole('status').filter({hasText:'已恢复'}).getByRole('button',{name:'撤销'}).click();
    await check(p,100,[214]);
    await release(p,'old');
    await check(p,100,[214]);
    assert.deepEqual(await p.evaluate(()=>window.inboxTest.calls.filter(c=>c.id).map(c=>[c.id,c.status])),
      [['214','archived'],['214','pending'],['214','archived']]);
    assert.equal(await p.evaluate(()=>window.inboxTest.rows.find(r=>r.id==='214').status),'archived');
  });
  await test('159-inbox-tab-undo-write-error',async p=>{
    await archive(p,214);
    await check(p,99,[214]);
    await hold(p,'first');
    await p.getByText('已归档 1',{exact:true}).click();
    await held(p,'first');
    await hold(p,'write',true);
    await button(p,'撤销').click();
    await p.waitForFunction(()=>!window.inboxTest.holds.write);
    await release(p,'first');
    await row(p,214).waitFor();
    assert.equal(await button(p,'恢复').count(),1);
    assert.equal(await p.evaluate(()=>window.inboxTest.rows.find(r=>r.id==='214').status),'archived');
    for (const label of ['待处理 214','失败 2','已归档 1']) {
      assert.equal(await p.getByText(label,{exact:true}).count(),1);
    }
  });
}

async function tryObsoleteRestore(p) {
  const restore = row(p,214).locator('xpath=../..').getByRole('button',{name:'恢复',exact:true});
  if (await restore.count() && await restore.isEnabled()) {
    await row(p,214).hover();
    await restore.click();
  }
}

async function verifyWrites(p) {
  const actual = await p.evaluate(()=>({
    status:window.inboxTest.rows.find(r=>r.id==='214').status,
    writes:window.inboxTest.calls.filter(c=>c.id).map(c=>[c.id,c.status]),
  }));
  assert.deepEqual(actual,{status:'ready',writes:[['214','archived'],['214','ready']]});
}
