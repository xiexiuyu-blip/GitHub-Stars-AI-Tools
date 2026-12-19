/** CAP-01.5：真实页面调用合成 IPC。这里不计 HTTP PUT，也不连接 Rust、SQLite 或 GitHub。 */
import assert from 'node:assert/strict';
import { writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import { button, settle } from './flow-helpers.mjs';

const A = '15001', B = '15002', ITEM = 'cap015-item-a', RID = '15001:65001';
const LOGIN = 'cap015-reader', NAME = 'cap015-lab/lantern', NOTE = '甲的纸灯笔记';
const STAR = 'star_inbox_repository', CHECK = 'reconcile_inbox_repository';
const starLabel = '在 GitHub 上 Star', checkLabel = '补本机同步';
const sources = [
  { id:'cap015-post', title:'纸灯试读帖', originalUrl:'https://x.com/cap015_fixture/status/1', platform:'x' },
  { id:'cap015-article', title:'纸灯测评', originalUrl:'https://review.invalid/cap015/article', platform:'web' },
];
const repo = (extra = {}) => ({
  id:ITEM, originalUrl:'https://github.com/' + NAME, normalizedUrl:'https://github.com/' + NAME,
  title:NAME, itemType:'github_repository', platform:'github', status:'pending', repositoryId:null,
  githubStarred:false, retainedLocally:false, starImportState:null, fetchStatus:'skipped',
  createdAt:'2026-01-01T00:00:00Z', sourceContext:'微信群 · 合成读书会', userNote:NOTE,
  sources:sources.map(({id,title}) => ({id,title})), ...extra,
});
const imported = {status:'ready', repositoryId:RID, githubStarred:true, retainedLocally:true, starImportState:'imported'};
const partial = {githubStarred:true, starImportState:'starred_pending_sync', starImportError:'模拟本机写入中断'};
function controls() {
  return [...sources, {id:'cap015-doc', title:'安装教程', originalUrl:'https://github.com/'+NAME+'/blob/main/docs/tutorial.md', platform:'github'},
    {id:'cap015-skill', title:'纸灯 Skill 说明', originalUrl:'https://github.com/'+NAME+'/blob/main/skills/demo/SKILL.md', platform:'github'}]
    .map((s,i) => repo({...s, normalizedUrl:s.originalUrl, itemType:'webpage', sources:[], userNote:'',
      githubRepos:i === 0 ? [{fullName:'cap015-lab/paper', starred:false, inInbox:false}] : []}));
}

// runner 将此函数串接在 installFixture 后面；不能闭包引用 Node 常量。
function prepare() {
  const api = window.__TAURI_INTERNALS__, raw = api.invoke;
  window.__cap015Boot = []; window.__cap015Delivered = [];
  api.invoke = async (command, args = {}) => {
    if (!command.startsWith('plugin:')) {
      if (window.__cap015Invoke) {
        const answer = await window.__cap015Invoke(command, args);
        window.__cap015Delivered.push(answer.seq);
        if (answer.error) throw Error(answer.error);
        if (answer.handled) return answer.value;
      } else {
        window.__cap015Boot.push(command);
        if (command === 'get_github_auth_state') return {hasToken:true,
          user:{id:15001,login:'cap015-reader',name:'验收数据甲',avatarUrl:null,htmlUrl:null}};
        if (/^(star_inbox|reconcile_inbox|sync_github|fetch_inbox)/.test(command)) throw Error('启动时意外业务 IPC：'+command);
      }
    }
    return raw(command,args);
  };
}

// 同时防止错误接去发现页 Star、全库同步或有费用的命令；这是 IPC 守卫，不是计费收据。
const unsafe = /^(?:sync_github_stars|star_github_.*|.*unstar.*|fetch_inbox_pending|fetch_repository_readmes?|retry_item_step|retry_failed_ai_jobs|regenerate_library_card|start_full_scan|(?:batch_)?generate_.*|enqueue_.*|test_ai_connection|diagnose_ai_request|resume_ai_queue|set_ai_automation|set_ai_daily_budget|run_ai_.*|reclassify_scenarios|solve_rerank_v2)$/;
const localWrites = new Set(['set_inbox_status','set_inbox_note','commit_capture_batch','save_capture_source','save_capture_source_body','collect_capture_candidates','set_library_reading']);
function library(h, command, args) {
  if (!['list_library_view','get_library_detail','get_item_progress'].includes(command)) return;
  const data = h.accounts[h.account] ?? [];
  const target = data.find(r => r.id === ITEM && r.repositoryId && r.retainedLocally);
  const make = (id, fullName, oneLiner) => ({id,fullName,oneLiner,htmlUrl:'https://github.com/'+fullName,
    description:oneLiner,language:'Rust',starsCount:1,starredAt:'2026-01-01T00:00:00Z',pushedAt:null,
    form:'app',scenarioIds:[],readingStatus:'unread',readingGroup:'unseen',hasCard:true,confidence:1,cardReview:'confirmed'});
  // 同名项在首页，真正目标在第 82 位。名称搜索或「默认选首行」会读到错误详情。
  const items = [make(h.account+':65002','cap015-neighbour/lantern','库内原搜索')];
  for (let i=1;i<=80;i++) items.push(make('cap-lib-'+i,'cap015-lab/book-'+i,'合成书目 '+i));
  if (target) items.push(make(target.repositoryId,NAME,'纸灯目标详情'));
  if (command === 'list_library_view') {
    const {keyword='',offset=0,limit=80,selectedId} = args.filters ?? {};
    const found = items.filter(r => (r.fullName+' '+r.oneLiner).includes(keyword));
    const page = found.slice(offset,offset+limit), n = found.length;
    return {items:page,totalCount:n,
      retainedId:found.find(r=>r.id===selectedId && !page.includes(r))?.id,
      counts:{total:items.length,scenarios:{},reading:{unseen:n,want:0,tried:0,in_use:0,dropped:0},
        cardState:{done:n,pending:0},forms:{app:n},maintenance:{active:0,slow:0,stale:0,archived:0}}};
  }
  if (command === 'get_item_progress') return {accountId:args.accountId,repoId:args.repoId,version:'cap015',
    hasCard:true,readme:{state:'done'},classify:{state:'done'},queue:{state:'done'},card:{state:'done'}};
  const item = items.find(r=>r.id===args.id);
  if (!item) return; // 今日等原有页面仍由基础夹具提供
  if (target && args.id === target.repositoryId && h.failDetail) { h.failDetail=false; throw Error('模拟详情读取失败'); }
  return {...item,whatItIs:item.oneLiner,capabilities:[],problemsSolved:[],useWhen:[],notFor:[],howToTry:null,
    integratesWith:[],alternativesHint:[],inspirationForFox:null,risks:[],license:null,maturity:null,zhFriendly:null,
    keywords:[],topics:[],forksCount:0,readmeExcerpt:null,
    captureSources:target && item.id===target.repositoryId ? [
      ...sources.filter(s=>target.sources.some(ref=>ref.id===s.id)).map(s=>({...s,kind:'recommendation',createdAt:target.createdAt})),
      {...target,kind:'capture_note'},
    ] : []};
}
function buckets(rows) {
  const active = rows.filter(r => r.status !== 'archived');
  const done = active.filter(r => r.repositoryId && ['imported','unstarred'].includes(r.starImportState));
  return {pending:active.filter(r => ['pending','ready'].includes(r.status) && !done.includes(r)),
    failed:active.filter(r => r.status === 'failed' || r.fetchStatus === 'failed'), imported:done,
    ready:active.filter(r => r.status === 'ready'), archived:rows.filter(r => r.status === 'archived')};
}
function result(r, status, error = null) {
  return {status, repositoryId:r.repositoryId, githubRepositoryId:'65001', fullName:r.title,
    githubStarred:r.githubStarred, retainedLocally:r.retainedLocally, error};
}
function host(rows) {
  const h = {accounts:{[A]:rows,[B]:[]}, account:A, session:1, nextAccount:A, ipc:[], fixtureErrors:[], action:null, list:null};
  h.invoke = async (command, args, page) => {
    // 不保存连接表单的值，包括合成值。
    const event = {seq:h.ipc.length+1, page, session:h.session, account:h.account, command, args:command === 'save_github_token' ? {} : args};
    const data = h.accounts[h.account] ?? [];
    async function dispatch() {
      const user = id => ({id:Number(id),login:LOGIN,name:'验收数据'+(id===A?'甲':'乙'),avatarUrl:null,htmlUrl:null});
      if (command === 'get_github_auth_state') return {hasToken:!!h.account,user:h.account ? user(h.account) : null};
      if (command === 'clear_github_token') { h.account=null; return null; }
      if (command === 'save_github_token') { h.account=h.nextAccount; h.session++; return user(h.account); }
      if (command === 'get_capture_source') {
        const s=sources.find(s=>s.id===args.id); assert.ok(s,'原文按出处 ID 读取');
        return {...s,body:'合成原文：'+s.title,fetchedExcerpt:'',candidates:[]};
      }
      if (command === 'set_inbox_note' || command === 'set_inbox_status') {
        const r=data.find(entry=>entry.id===args.id); assert.ok(r);
        if (command==='set_inbox_note') r.userNote=args.note;
        else r.status=args.status;
        return null;
      }
      if (command === 'commit_capture_batch') {
        const mention=data[0].githubRepos?.[0]; assert.ok(mention && !mention.inInbox);
        const url='https://github.com/'+mention.fullName; assert.equal(args.text,url);
        mention.inInbox=true; data.unshift(repo({id:'cap015-paper',title:mention.fullName,originalUrl:url,normalizedUrl:url,userNote:'',sources:[]}));
        return {created:1,skipped:0,duplicateBatch:false,alreadyStarred:0,alreadyInInbox:0,blocked:0,linksFound:1};
      }
      if (command === 'list_inbox') {
        const {status,limit,offset} = args;
        assert.deepEqual(Object.keys(args).sort(), ['limit','offset','status']);
        assert.ok(Number.isInteger(limit) && limit > 0 && limit <= 200 && Number.isInteger(offset) && offset >= 0);
        const groups = buckets(data), all = groups[status];
        assert.ok(all, '未知筛选 '+status);
        const counts = Object.fromEntries(Object.entries(groups).map(([k,g]) => [k,g.length]));
        const reply = structuredClone({items:all.slice(offset,offset+limit),totalCount:all.length,counts});
        event.returned = reply.items.map(r => r.id); event.counts = counts;
        await h.list?.(event); // 快照已取；可延迟或拒绝交付
        return reply;
      }
      if ([STAR,CHECK].includes(command)) {
        const r = data.find(entry => entry.id === args.request?.itemId);
        assert.ok(r, '条目必须属于当前账号');
        assert.deepEqual(args,{request:{accountId:h.account,itemId:r.id}});
        assert.equal(r.itemType,'github_repository');
        assert.ok(h.action,'这里不应发起单仓命令');
        return h.action(command,r,event);
      }
      if (unsafe.test(command)) throw Error('意外业务 IPC：'+command);
      return library(h,command,args);
    }
    h.ipc.push(event);
    try {
      const value = await dispatch();
      event.outcome = value === undefined ? 'base-fixture' : (value?.status ?? 'ok');
      if ([STAR,CHECK].includes(command)) event.receipt=structuredClone(value);
      return {seq:event.seq,handled:value!==undefined,value};
    } catch (e) {
      event.outcome='reject'; event.error=e.message;
      if (e.code==='ERR_ASSERTION') h.fixtureErrors.push(e.message);
      return {seq:event.seq,error:e.message};
    }
  };
  return h;
}
function writes(h) {
  return h.ipc.filter(e => [STAR,CHECK].includes(e.command)).map(e => [e.session,e.command,e.args]);
}
const req = (cmd, itemId=ITEM, accountId=A, session=1) => [session,cmd,{request:{accountId,itemId}}];
const row = (p,id=ITEM) => p.locator('[data-inbox-item-id="'+id+'"]');
const view = (p,id=ITEM) => p.locator('button[data-inbox-detail-id="'+id+'"]');
async function entry(p,nav,control,label) {
  await nav(p,'收集');
  await control.waitFor();
  await control.scrollIntoViewIfNeeded();
  assert.equal(await button(p,label).count(),1,'缺少或重复入口：'+label);
}
function clean(h, allowed=[]) {
  assert.deepEqual(h.ipc.filter(e=>localWrites.has(e.command) && !allowed.includes(e.command)),[],'未授权的旁路写入');
  assert.deepEqual(h.fixtureErrors,[],'合成 IPC 合同不匹配');
  assert.deepEqual(h.ipc.filter(e=>unsafe.test(e.command)),[],'不得触发全库、抓取、重做或取消收藏');
  return {layer:'browser IPC (synthetic host)', ipc:h.ipc.filter(e=>e.outcome !== 'base-fixture')};
}
const records = new WeakMap();
const exact = (scope,t) => scope.getByText(t,{exact:true});
const filters = p => p.getByRole('group',{name:'收集箱筛选'});
const countTab = (p,s) => button(filters(p),s);
const allIds = p => p.locator('[data-inbox-item-id]').evaluateAll(nodes=>nodes.map(n=>n.dataset.inboxItemId));
const calls = (h,cmd,start=0) => h.ipc.slice(start).filter(e=>e.command===cmd);
const busyOrAbsent = async (action) => !await action.count() || !await action.isEnabled();
function timed(promise, label) {
  let timer;
  return Promise.race([promise,new Promise((_,reject)=>{
    timer = setTimeout(()=>reject(Error('未收到 '+label)),5000);
  })]).finally(()=>clearTimeout(timer));
}
function barrier(label) {
  const entered = Promise.withResolvers(), blocked = Promise.withResolvers();
  return {wait:()=>timed(entered.promise,label),release:blocked.resolve,hold:async e=>{
    entered.resolve(e); await blocked.promise;
  }};
}
async function delivered(p,event) {
  await p.waitForFunction(seq=>window.__cap015Delivered.includes(seq),event.seq);
  await settle(p);
}
function point(p) {
  return p.evaluate(()=>{
    const e=document.activeElement, b=e?.getBoundingClientRect();
    return {viewport:[innerWidth,innerHeight],dark:document.documentElement.classList.contains('dark'),
      label:e?.getAttribute('aria-label') ?? e?.textContent?.trim().slice(0,80),
      row:e?.closest('[data-inbox-item-id]')?.dataset.inboxItemId,detail:e?.dataset.inboxDetailId,
      rect:b && [b.x,b.y,b.width,b.height]};
  });
}
async function photo(p, stage) {
  const rec=records.get(p);
  rec.checkpoints.push({stage,...await point(p)});
  if (rec.output) await p.screenshot({path:join(rec.output,'cap-ui-'+rec.name+'-'+stage+'.png')});
}
async function bind(p,h) {
  const rec=records.get(p); rec.h=h;
  const early=await p.evaluate(()=>window.__cap015Boot);
  assert.deepEqual(early.filter(c=>unsafe.test(c)||[STAR,CHECK].includes(c)),[]);
  const pages=new WeakMap(); let next=0;
  await p.context().exposeBinding('__cap015Invoke',({page},cmd,args)=>{
    if (!pages.has(page)) pages.set(page,++next);
    return h.invoke(cmd,args,pages.get(page));
  });
}
// 在另一张同源空白标签里跑前一段，然后关闭整页；不从 React、Toast、localStorage 复制条目。
async function priorWindow(p, previous) {
  const old=await p.context().newPage(), errors=[];
  records.set(old,records.get(p));
  old.on('pageerror',e=>errors.push(e.message)); old.setDefaultTimeout(5000);
  try {
    await old.goto(p.url()); await old.getByRole('heading',{name:/验收数据/}).waitFor();
    await previous(old); await settle(old); assert.deepEqual(errors,[]);
  } catch (e) { await photo(old,'prior-failed'); throw e; }
  finally { await old.close(); }
  await p.reload(); await p.getByRole('heading',{name:/验收数据/}).waitFor();
}
async function tabTo(p,target) {
  await target.waitFor();
  for (let i=0;i<=120;i++) {
    if (await target.evaluate(e=>e===document.activeElement)) {
      const exposed=await target.evaluate(e=>{
        const b=e.getBoundingClientRect(),x=b.x+b.width/2,y=b.y+b.height/2;
        return b.x>=0 && b.right<=innerWidth && b.y>=0 && b.bottom<=innerHeight && e.contains(document.elementFromPoint(x,y));
      });
      assert.ok(exposed,'键盘焦点或主操作被遮挡');
      return;
    }
    await p.keyboard.press('Tab');
  }
  assert.fail('自然 Tab 顺序无法到达 '+await target.innerText());
}
async function key(p,target,key) { await tabTo(p,target); await p.keyboard.press(key); }
function registration(run,output) {
  return (name,test,options)=>run(name,async p=>{
    const rec={name,output,checkpoints:[]}; records.set(p,rec);
    try {
      const measured=await point(p);
      assert.deepEqual(measured.viewport,[options.viewport.width,options.viewport.height]);
      assert.equal(measured.dark,options.colorScheme==='dark');
      const evidence=await test(p);
      await photo(p,'end');
      return {...evidence,checkpoints:rec.checkpoints};
    } catch(e) {
      await photo(p,'failed');
      if(output) await writeFile(join(output,'cap-ui-'+name+'-failed.json'),JSON.stringify({
        error:e.message,checkpoints:rec.checkpoints,layer:'browser IPC (synthetic host)',ipc:rec.h?.ipc,
      },null,2));
      throw e;
    }
  },options);
}
const wide = {width:1280,height:820}, narrow = {width:720,height:560};
const opts = (viewport,colorScheme) => ({prepare,viewport,colorScheme});

export {
  A, B, ITEM, RID, NAME, NOTE, STAR, CHECK, starLabel, checkLabel, sources,
  repo, imported, partial, controls, host, result, writes, req, clean, calls, localWrites, unsafe,
  row, view, entry, exact, filters, countTab, allIds, busyOrAbsent,
  barrier, delivered, point, photo, bind, priorWindow, tabTo, key,
  registration, wide, narrow, opts,
};
