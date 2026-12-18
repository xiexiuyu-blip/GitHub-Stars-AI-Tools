/** LIB-02。同一批 82 个项目，只改变替身已提交的数据和 IPC 返回顺序，不替页面翻页或切筛选。 */
import assert from 'node:assert/strict';
import { button, configure, pendingRead, releaseRead, settle } from './flow-helpers.mjs';
import { calls, heading, more, row } from './library-helpers.mjs';
import { connect, disconnect } from './flow-session.mjs';

const list = 'list_library_view';
const legacyReadsAtOpen = new WeakMap();
const writes = ['retry_item_step', 'retry_failed_ai_jobs', 'regenerate_library_card', 'sync_github_stars', 'set_library_reading'];
const ids = (from, to) => Array.from({length: to - from + 1}, (_, i) => 'paged:' + (from + i));
const visible = page => page.locator('[data-repo-id]').evaluateAll(rows => rows.map(row => row.dataset.repoId));
const filter = (page, name, n) => button(page, new RegExp('^' + name + '\\s*' + n + '$'));
const count = (page, n) => page.getByText(n + ' 个', {exact:true});
const activeFilter = (page, name, n) => page.getByRole('button', {name:new RegExp('^' + name + '\\s*' + n + '$'), pressed:true});
const coordinates = (page, n) => row(page,n).evaluate(el => {
  const line = el.closest('[data-repo-id]');
  return line.getBoundingClientRect().top - line.parentElement.getBoundingClientRect().top;
});

function prepare() {
  const f = window.__FSL_ACCEPTANCE__;
  f.items.splice(82);
  const pad = value => String(value).padStart(2,'0');
  for (const item of f.items) {
    // 与 SQLite 对账样本同序；同秒时数据库按文本 ID 而非数字序打破并列。
    const v = 82 - Number(item.id.slice('paged:'.length));
    Object.assign(item, {hasCard:false, oneLiner:null, cardReview:null,
      starredAt:`2026-10-01T00:${pad(Math.floor(v/60))}:${pad(v%60)}Z`});
  }
}

async function open(page, nav, {pending = true, size = 82} = {}) {
  if (size !== 82) await page.evaluate(n => window.__FSL_ACCEPTANCE__.items.splice(n), size);
  await nav(page, '资料库');
  await heading(page, 'paged-1');
  if (pending) await filter(page, '待 AI 整理', size).click();
  await activeFilter(page, pending ? '待 AI 整理' : '全部', size).waitFor();
  await count(page, size).waitFor();
  await row(page, Math.min(size,80)).waitFor();
  await page.getByRole('region', {name:'整理进度'}).getByText('已入库 · 没有待办', {exact:true}).waitFor();
  assert.deepEqual(await visible(page), ids(1,Math.min(size,80)));
  legacyReadsAtOpen.set(page, (await calls(page,'list_repositories')).length);
}

async function notify(page, numbers, generated = true) {
  await page.evaluate(({numbers,generated}) => {
    const f = window.__FSL_ACCEPTANCE__;
    for (const n of numbers) {
      const id = 'paged:' + n;
      const index = f.items.findIndex(i => i.id === id);
      // 原生 IPC 返回快照；绝不就地改上一次已经交给页面的对象。
      if (generated) f.items[index] = {...f.items[index], hasCard:true, oneLiner:'中文说明 ' + n, cardReview:'suggested'};
      // 有卡片 JSON 不等于已存中文一句话；只有后者决定资料库的成员资格。
      (f.progress ??= {})[id] = {hasCard:true, card:{state:generated ? 'done' : 'paused'}};
      f.emit('item-progress-changed', id);
    }
  }, {numbers,generated});
}

async function offsets(page, from) {
  return (await calls(page,list)).slice(from).map(({filters:{offset,limit}}) => [offset,limit]);
}

async function noWrites(page) {
  const commands = Object.fromEntries(await Promise.all(writes.map(async key => [key, (await calls(page,key)).length])));
  assert.deepEqual(Object.values(commands), writes.map(() => 0), '列表恢复不能触发任何写入或 AI 重试');
  return commands;
}

async function checkStarredOrder(page, visibleIds) {
  // ID 取自实际渲染顺序；行不展示完整时间，按这些 ID 核对夹具原值。
  const rows = await page.evaluate(ids => {
    const times = new Map(window.__FSL_ACCEPTANCE__.items.map(item => [item.id,item.starredAt]));
    return ids.map(id => ({id,starredAt:times.get(id)}));
  }, visibleIds);
  const newest = Date.parse('2026-10-01T00:01:21Z');
  let previous = Infinity;
  for (const {id,starredAt} of rows) {
    const time = Date.parse(starredAt);
    assert.equal(time,newest - (Number(id.slice('paged:'.length))-1)*1000,id);
    assert(time < previous,'收藏时间必须按界面行序严格递减');
    previous = time;
  }
  return {first:rows[0] ?? null,last:rows.at(-1) ?? null};
}

async function end(page, expected, label, switched = false) {
  const actual = await visible(page);
  const reads = await offsets(page,0);
  console.log(JSON.stringify({case:label, actual, reads}));
  assert.deepEqual(actual, expected, label);
  assert.equal(new Set(actual).size,expected.length);
  await count(page,expected.length).waitFor();
  assert.equal(await button(page,'加载更多').count(),0);
  const legacyReads = (await calls(page,'list_repositories')).length - legacyReadsAtOpen.get(page);
  if (!switched) assert.equal(legacyReads,0,'进度与翻页不能重读旧工作区全库');
  return {ids:actual, reads, legacyReads, writes:await noWrites(page),
    starredOrder:switched ? null : await checkStarredOrder(page,actual),
    details:(await calls(page,'get_library_detail')).map(a => a.id),
    progress:(await calls(page,'get_item_progress')).map(a => [a.accountId,a.repoId])};
}

// 日常编号保持唯一，每个子场景都从新的合成库开始；基线某一条失败不掩盖其他路径。
async function matrix(page, scenarios) {
  const evidence = {};
  const errors = [];
  for (const [label,test] of Object.entries(scenarios)) {
    if (Object.keys(evidence).length || errors.length) {
      await page.reload();
      await page.getByRole('heading',{name:/验收数据/}).waitFor();
    }
    try { evidence[label] = await test(); }
    catch (reason) { errors.push(label + ': ' + reason.message); }
  }
  assert.equal(errors.length,0,errors.join('\n'));
  return evidence;
}

export async function runLibraryProgressPages({run,nav}) {
  await run('162-lib-pages-progress-order', page => {
    async function completeFirst(late) {
      await open(page,nav);
      const start = (await calls(page,list)).length;
      if (late) {
        await configure(page,{delayNext:list});
        await more(page);
        await pendingRead(page);
      }
      const before = (await calls(page,'get_library_detail')).length;
      await notify(page,[1]);
      // 等进度得到真实详情而不是猜一个固定延时。旧版此时只更新详情，仍可翻页。
      await page.waitForFunction(n => window.__FSL_ACCEPTANCE__.calls.filter(c => c.command === 'get_library_detail').length > n, before);
      await settle(page);
      if (late) await releaseRead(page);
      const first = await visible(page);
      if (await button(page,'加载更多').count()) await more(page);
      await row(page,82).waitFor();
      const result = await end(page,ids(2,82),late ? '迟到的旧页' : '先生成后翻页');
      assert.deepEqual(first,ids(2,81),'已展开首屏逐项补位');
      assert.deepEqual(await offsets(page,start),late ? [[80,80],[0,80],[80,80]] : [[0,80],[80,80]]);
      await activeFilter(page,'待 AI 整理',81).waitFor();
      return result;
    }
    async function control(pending) {
      await open(page,nav,{pending});
      const start = (await calls(page,list)).length;
      await notify(page,[1],!pending);
      await page.getByRole('region',{name:'整理进度'}).getByText(pending ? /已暂停/ : '已入库 · 中文说明已生成').first().waitFor();
      await settle(page);
      await heading(page,'paged-1');
      await more(page);
      await row(page,82).waitFor();
      assert.deepEqual(await offsets(page,start),[[80,80]],'对照组只有主动翻页');
      return end(page,ids(1,82),pending ? '说明未生成' : '全部筛选');
    }
    return matrix(page,{
      'LIB-02.1a':() => completeFirst(false),
      'LIB-02.1b':() => completeFirst(true),
      'LIB-02.1c':() => control(true),
      'LIB-02.1d':() => control(false),
      'LIB-02.1e':async () => {
        await open(page,nav);
        await more(page);
        await row(page,82).waitFor();
        await row(page,60).click();
        await heading(page,'paged-60');
        const top = await coordinates(page,60);
        const start = (await calls(page,list)).length;
        await notify(page,[1,2]);
        await count(page,80).waitFor();
        await heading(page,'paged-60');
        assert(Math.abs(await coordinates(page,60)-top)<=1,'保留有效行的位置');
        const ranges = (await offsets(page,start)).filter(([,limit]) => limit > 1);
        assert.deepEqual(ranges,[[0,160]],'连续多个后台完成合并核对已展开范围');
        return end(page,ids(3,82),'非选中项先后完成');
      },
      'LIB-02.1f':async () => {
        await open(page,nav,{size:1});
        await notify(page,[1]);
        await page.getByText('没有待 AI 整理的收藏，都整理好了。',{exact:true}).waitFor();
        await activeFilter(page,'待 AI 整理',0).waitFor();
        return end(page,[],'末项移出');
      },
      'LIB-02.1g':async () => {
        await open(page,nav);
        await configure(page,{delayNext:'get_library_detail'});
        await notify(page,[1]);
        await pendingRead(page);
        await row(page,60).click();
        await heading(page,'paged-60');
        await releaseRead(page);
        await count(page,81).waitFor();
        assert.deepEqual(await visible(page),ids(2,81));
        await more(page);
        await row(page,82).waitFor();
        await heading(page,'paged-60');
        return end(page,ids(2,82),'改选不能吃掉原项目的完成通知');
      },
      'mixed · 2 开始、3 完成，第二页先回':() => batchOrder(page,nav,'mixed'),
      'mixedReverse · 3 完成、2 开始，第二页先回':() => batchOrder(page,nav,'mixedReverse'),
      'bothDone · 2 和 3 都完成，第二页先回':() => batchOrder(page,nav,'bothDone'),
      'mixedWait · 先刷新首屏，再加载更多':() => batchOrder(page,nav,'mixedWait'),
    });
  },{prepare});

  await run('163-lib-pages-progress-recovery', page => {
    async function failAndRetry(late) {
      await open(page,nav);
      const start = (await calls(page,list)).length;
      if (late) {
        await configure(page,{delayNext:list});
        await more(page);
        await pendingRead(page);
      }
      await configure(page,{failNext:list});
      await notify(page,[1]);
      const retry = button(page,'重试刷新');
      await retry.waitFor();
      await row(page,60).waitFor();
      assert.equal(await button(page,'加载更多').isEnabled(),false);
      if (late) await releaseRead(page);
      // 在重试等待时改选；列表、页尾、计数和详情必须共同落在最新一版。
      await configure(page,{delayNext:list});
      await retry.click();
      await pendingRead(page);
      await row(page,60).click();
      await heading(page,'paged-60');
      const top = await coordinates(page,60);
      await releaseRead(page);
      await count(page,81).waitFor();
      assert.deepEqual(await visible(page),ids(2,81));
      assert(Math.abs(await coordinates(page,60)-top)<=1);
      await more(page);
      await row(page,82).waitFor();
      await heading(page,'paged-60');
      assert.deepEqual(await offsets(page,start),[...(late ? [[80,80]] : []),[0,80],[0,80],[80,80]]);
      return end(page,ids(2,82),late ? '旧页及重读失败后恢复' : '重读失败后恢复');
    }
    return matrix(page,{
      'LIB-02.2a':() => failAndRetry(false),
      'LIB-02.2b':() => failAndRetry(true),
      'LIB-02.2c':async () => {
        await open(page,nav);
        await configure(page,{failNext:list});
        await notify(page,[1]);
        await button(page,'重试刷新').waitFor();
        await configure(page,{delayNext:list});
        await button(page,'重试刷新').click();
        await pendingRead(page);
        await filter(page,'全部',82).click();
        await activeFilter(page,'全部',82).waitFor();
        await count(page,82).waitFor();
        await row(page,1).waitFor();
        await releaseRead(page);
        await more(page);
        await row(page,82).waitFor();
        return end(page,ids(1,82),'新筛选不接收旧查询');
      },
      'LIB-02.2d':async () => {
        await open(page,nav);
        await configure(page,{delayNext:'get_library_detail'});
        await notify(page,[1]);
        await pendingRead(page);
        await disconnect(page);
        await connect(page);
        await nav(page,'资料库');
        await heading(page,'second');
        await releaseRead(page);
        await heading(page,'second');
        return end(page,['second:1'],'新账号不接收旧进度',true);
      },
      'LIB-02.2e':async () => {
        await open(page,nav);
        await configure(page,{delayNext:'get_library_detail'});
        await notify(page,[1]);
        await pendingRead(page);
        // 被扣住的详情是旧文本；新筛选读取时本地已是第二版，返回旧值也不能覆盖同一 ID。
        await page.evaluate(() => {
          const f = window.__FSL_ACCEPTANCE__;
          f.items[0] = {...f.items[0],oneLiner:'第二版中文说明'};
        });
        await filter(page,'全部',82).click();
        await activeFilter(page,'全部',82).waitFor();
        const current = page.locator('[data-repo-id="paged:1"]').getByText('第二版中文说明',{exact:true});
        await current.waitFor();
        await filter(page,'AI 已整理',1).waitFor();
        const start = (await calls(page,list)).length;
        await releaseRead(page);
        await filter(page,'AI 已整理',1).waitFor();
        await current.waitFor();
        assert.deepEqual(await offsets(page,start),[],'同 ID 的旧进度不得重读新筛选');
        await more(page);
        await row(page,82).waitFor();
        return end(page,ids(1,82),'同一项换筛选后旧进度迟到');
      },
      'LIB-02.2f':async () => {
        await open(page,nav,{pending:false});
        await configure(page,{delayNext:list});
        await filter(page,'待 AI 整理',82).click();
        await pendingRead(page);
        await notify(page,[2]);
        await releaseRead(page);
        await count(page,81).waitFor();
        assert.deepEqual(await visible(page),['paged:1',...ids(3,81)]);
        await more(page);
        await row(page,82).waitFor();
        return end(page,['paged:1',...ids(3,82)],'筛选切换中完成的非选中项');
      },
      'LIB-02.2g':async () => {
        await open(page,nav);
        await configure(page,{failNext:'get_library_detail'});
        await notify(page,[1]);
        await page.getByRole('region',{name:'整理进度'}).getByRole('status').filter({hasText:'暂时无法完成，请稍后刷新进度'}).waitFor();
        await row(page,60).waitFor();
        await button(page,'刷新进度').click();
        await count(page,81).waitFor();
        assert.deepEqual(await visible(page),ids(2,81));
        await more(page);
        await row(page,82).waitFor();
        return end(page,ids(2,82),'项目详情读取失败后恢复');
      },
      'LIB-02.2i':async () => {
        await open(page,nav);
        await configure(page,{delayNext:list});
        await notify(page,[1]);
        await pendingRead(page);
        await disconnect(page);
        await connect(page);
        await nav(page,'资料库');
        await heading(page,'second');
        await releaseRead(page);
        await heading(page,'second');
        return end(page,['second:1'],'新账号不接收旧分页重读',true);
      },
      '展开重读失败 · 保留原列表和改选项，只读重试':() => batchRecovery(page,nav,false),
      '展开重读迟到 · 新筛选和新选择不回滚':() => batchRecovery(page,nav,true),
    });
  },{prepare});
}

// 闸门只属于当前子场景（matrix 重载页面即销毁）。读数和分页都走原 fixture；
// 先拍真实查询快照，再按 offset/limit 扣住一次回执，不用命令级 failNext 猜哪次读会失败。
async function stageBatch(page, {reverse = false, bothDone = false, holdRange = false} = {}) {
  return page.evaluate(({reverse,bothDone,holdRange,list}) => {
    const f = window.__FSL_ACCEPTANCE__;
    const order = reverse ? [3,2] : [2,3];
    for (const n of order) {
      const item = f.items[n-1], done = bothDone || n === 3;
      if (done) f.items[n-1] = {...item,oneLiner:'中文说明 ' + n,hasCard:true,cardReview:'suggested'};
      (f.progress ??= {})[item.id] = {hasCard:done,card:{state:done ? 'done' : 'running'}};
    }
    const batch = f.lib02Batch = {held:{}, returned:[], second:null,
      notify:() => order.forEach(n => f.emit('item-progress-changed','paged:' + n))};
    const once = new Set(['80/80','0/1',...(holdRange ? ['0/160'] : [])]);
    const host = window.__TAURI_INTERNALS__, invoke = host.invoke;
    host.invoke = async (command,args) => {
      if (command !== list || args.filters.cardState !== 'pending') return invoke(command,args);
      const {offset,limit} = args.filters, key = offset + '/' + limit;
      const snapshot = structuredClone(await invoke(command,args));
      if (once.delete(key)) {
        const failed = await new Promise(resolve => { batch.held[key] = resolve; });
        delete batch.held[key];
        if (failed) {
          batch.returned.push(key + ':failed');
          throw new Error('隔离验收：展开重读失败');
        }
      }
      if (key === '80/80') batch.second = {total:snapshot.totalCount,ids:snapshot.items.map(item => item.id)};
      batch.returned.push(key);
      return snapshot;
    };
    return f.calls.length;
  }, {reverse,bothDone,holdRange,list});
}

const heldBatch = (page,key) => page.waitForFunction(key => !!window.__FSL_ACCEPTANCE__.lib02Batch.held[key],key);
const sendBatch = page => page.evaluate(() => window.__FSL_ACCEPTANCE__.lib02Batch.notify());
async function returnBatch(page, key, {notify = false, fail = false} = {}) {
  await heldBatch(page,key);
  await page.evaluate(({key,notify,fail}) => {
    const batch = window.__FSL_ACCEPTANCE__.lib02Batch;
    // 同一 JS 任务发完两条通知、解锁追加页。批核对另有独立闸门，不能抢先返回。
    if (notify) batch.notify();
    batch.held[key](fail);
  }, {key,notify,fail});
  await settle(page);
}

const listRead = (offset,limit,selectedId,cardState = 'pending') => ({
  filters:{cardState,sort:'starred',offset,limit,...(selectedId ? {selectedId} : {})},
});
async function batchLog(page, from) {
  return page.evaluate(from => {
    const f = window.__FSL_ACCEPTANCE__, delta = f.calls.slice(from);
    const args = key => delta.filter(c => c.command === key).map(c => c.args);
    const {second,returned} = f.lib02Batch;
    return {lists:args('list_library_view'),detail:args('get_library_detail'),progress:args('get_item_progress'),second,returned};
  },from);
}

async function selectedRow(page, n) {
  await heading(page,'paged-' + n);
  const current = await page.locator('[data-repo-id][aria-current="true"]').evaluateAll(rows => rows.map(r => r.dataset.repoId));
  assert.deepEqual(current,['paged:' + n],'选中行必须唯一且与详情相符');
}

async function finishBatch(page, from, expected, label, {ranges, details, progress = [], selected = 1, all = false, refreshFirst = false, bothDone = false}) {
  await row(page,82).waitFor();
  await selectedRow(page,selected);
  await activeFilter(page,all ? '全部' : '待 AI 整理',expected.length).waitFor();
  const log = await batchLog(page,from);
  const commands = await noWrites(page);
  const actual = await visible(page);
  console.log(JSON.stringify({case:label,...log,writes:commands,missing:expected.filter(id => !actual.includes(id)),unexpected:actual.filter(id => !expected.includes(id))}));
  const result = await end(page,expected,label);
  assert.equal(await button(page,'重试刷新').count(),0);
  assert.deepEqual(log.second,{total:bothDone ? 80 : 81, ids:bothDone ? [] : ['paged:82']},'偏移 80 读取的是变化后的集合');
  assert.deepEqual(log.returned.filter(key => key === '80/80' || key === '0/1'),
    refreshFirst ? ['0/1','80/80'] : ['80/80','0/1'],'按实际 IPC 回执而非发起顺序对账');
  const probes = log.lists.filter(({filters}) => filters.limit === 1);
  assert.equal(probes.length,1,'两条非选中通知只作一次成员核对');
  const id = probes[0].filters.selectedId;
  assert(['paged:2','paged:3'].includes(id),'只能抽查本批通知的 ID');
  assert.deepEqual(probes[0],listRead(0,1,id));
  assert.deepEqual(log.lists.filter(({filters}) => filters.limit !== 1),ranges,'每次展开、重读和翻页的筛选、范围及次数');
  assert.deepEqual(log.detail,details.map(n => ({id:'paged:' + n})));
  assert.deepEqual(log.progress,progress.map(n => ({accountId:'1',repoId:'paged:' + n})));
  return {...result,selected:'paged:' + selected,readDelta:log};
}

async function batchOrder(page, nav, mode) {
  const bothDone = mode === 'bothDone', refreshFirst = mode === 'mixedWait';
  await open(page,nav);
  await selectedRow(page,1);
  const from = await stageBatch(page,{bothDone,reverse:mode === 'mixedReverse'});
  const expected = [...ids(1,bothDone ? 1 : 2),...ids(4,82)];
  if (refreshFirst) {
    await sendBatch(page);
    await returnBatch(page,'0/1');
    await row(page,81).waitFor();
    assert.deepEqual(await visible(page),expected.slice(0,80),'首屏补到 81，末项仍可翻到');
    await activeFilter(page,'待 AI 整理',81).waitFor();
    await selectedRow(page,1);
    await more(page);
    await returnBatch(page,'80/80');
  } else {
    await more(page);
    await returnBatch(page,'80/80',{notify:true});
    await returnBatch(page,'0/1');
  }
  const append = listRead(80,80);
  return finishBatch(page,from,expected,mode,{bothDone,refreshFirst,details:[1],
    ranges:refreshFirst ? [listRead(0,80,'paged:1'),append] : [append,listRead(0,160,'paged:1')]});
}

async function batchRecovery(page, nav, switchFilter) {
  await open(page,nav);
  const selected = switchFilter ? 1 : 60;
  if (!switchFilter) await row(page,selected).click();
  await selectedRow(page,selected);
  await page.getByRole('region',{name:'整理进度'}).getByText('已入库 · 没有待办',{exact:true}).waitFor();
  const from = await stageBatch(page,{holdRange:true});
  await more(page);
  await heldBatch(page,'80/80');
  await sendBatch(page);
  // 这两例让核对持有旧基线；等它真正挂起才放行第二页。失败不能被旧核对悄悄补好。
  await heldBatch(page,'0/1');
  await returnBatch(page,'80/80');
  await heldBatch(page,'0/160');
  const range = listRead(0,160,'paged:' + selected), ranges = [listRead(80,80),range];
  if (switchFilter) {
    await filter(page,'全部',82).click();
    await activeFilter(page,'全部',82).waitFor();
    await heading(page,'paged-1');
    await more(page);
    await row(page,82).waitFor();
    await row(page,3).click();
    await selectedRow(page,3);
    await page.getByRole('region',{name:'整理进度'}).getByText('已入库 · 中文说明已生成',{exact:true}).waitFor();
    const fresh = await batchLog(page,from);
    await returnBatch(page,'0/1');
    await returnBatch(page,'0/160');
    const late = await batchLog(page,from);
    for (const key of ['lists','detail','progress']) assert.deepEqual(late[key],fresh[key],'旧回执不得触发新读取：' + key);
    return finishBatch(page,from,ids(1,82),'旧待整理回执晚于全部筛选',{all:true,selected:3,details:[1,3],progress:[1,3],
      ranges:[...ranges,listRead(0,80,null,'all'),listRead(80,80,null,'all')]});
  }
  await returnBatch(page,'0/160',{fail:true});
  const retry = button(page,'重试刷新');
  await retry.waitFor();
  await returnBatch(page,'0/1');
  assert(await retry.isEnabled());
  assert.equal(await button(page,'加载更多').isEnabled(),false);
  assert.deepEqual(await visible(page),ids(1,80),'失败保留整段旧首屏，不能混入 82');
  await activeFilter(page,'待 AI 整理',82).waitFor();
  await count(page,82).waitFor();
  await selectedRow(page,selected);
  const failed = await batchLog(page,from);
  assert.deepEqual(failed.returned,['80/80','0/160:failed','0/1']);
  assert.deepEqual(failed.detail,[]);
  assert.deepEqual(failed.progress,[]);
  await noWrites(page);
  await retry.click();
  return finishBatch(page,from,[...ids(1,2),...ids(4,82)],'展开重读失败后只读重试',{selected,details:[selected],ranges:[...ranges,range]});
}
