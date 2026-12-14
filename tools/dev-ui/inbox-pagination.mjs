import assert from 'node:assert/strict';

// 写数据库和把响应交给页面是两个时刻。冻结结果后再放行，复现已经提交但页面还没收到通知的窗口。
function prepare() {
  const rows = Array.from({length:215}, (_, i) => {
    const n = 215 - i;
    return {
      id:String(n), title:'分页项目-' + n, itemType:'webpage', platform:'web',
      originalUrl:'https://example.invalid/'+n, normalizedUrl:'https://example.invalid/'+n,
      status:[3,214].includes(n) ? 'ready' : 'pending',
      fetchStatus:[1,3,214].includes(n) ? 'failed' : 'skipped', repositoryId:null,
      userNote:'', sourceContext:'', createdAt:'2026-01-01T00:00:00Z',
    };
  });
  const api = window.__TAURI_INTERNALS__;
  const raw = api.invoke;
  const state = window.inboxTest = { rows, holds:{}, calls:[] };
  api.invoke = async (cmd, args) => {
    if (!['list_inbox','set_inbox_status'].includes(cmd)) return raw(cmd,args);
    const {status, id, offset, limit} = args;
    const key = id ? 'write' : offset ? 'next' : limit === 200 ? 'undo' : limit === 1 ? 'count' : 'first';
    const gate = state.holds[key];
    if (gate) delete state.holds[key];
    state.calls.push({key,offset,limit,status,id});
    if (gate?.fail) throw Error('模拟失败');
    let reply;
    if (id) rows.find(r=>r.id===id).status = status;
    else {
      const pending = rows.filter(r=>r.status!=='archived');
      const archived = rows.filter(r=>r.status==='archived');
      const failed = pending.filter(r=>r.fetchStatus==='failed');
      const items = {pending,archived,failed}[status];
      reply = structuredClone({items:items.slice(offset,offset+limit),totalCount:items.length,
        counts:{pending:pending.length,ready:pending.filter(r=>r.status==='ready').length,archived:archived.length,failed:failed.length}});
    }
    if (gate) await new Promise(resolve=>{state[key]=resolve});
    return reply;
  };
}

const button = (p,name)=>p.getByRole('button',{name,exact:true}).first();
const more = p=>button(p,'加载更多');
const row = (p,n)=>p.getByTitle('分页项目-'+n,{exact:true});
const hold = (p,key,fail=false)=>p.evaluate(([k,fail])=>{window.inboxTest.holds[k]={fail}},[key,fail]);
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
}
