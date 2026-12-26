import assert from 'node:assert/strict';
import path from 'node:path';
import { button } from './flow-helpers.mjs';

// 只替代 IPC 的存储与网络。正文解析和数据库原子性另走原生测试。
function prepare(name){
  const host=window.__TAURI_INTERNALS__, base=host.invoke, state=window.__FSL_ACCEPTANCE__;
  let guest=name.startsWith('205') || name.startsWith('208');
  let data=JSON.parse(sessionStorage.getItem('captures') || '[]');
  const persist=()=>sessionStorage.setItem('captures',JSON.stringify(data));
  function candidates(d){
    const links=d.body.split(/\s+/).filter(value=>value.startsWith('https://') && value!==d.sourceUrl);
    if(d.readLater)links.push(d.sourceUrl);
    return [...new Set(links)].map(url=>{
      const label=url.replace('https://github.com/','');
      const kind=url.endsWith('SKILL.md')?'Skill':label.split('/').length===2?'项目':'教程';
      return {id:url,url,label,kind,origins:data.filter(row=>row.targets.some(t=>t.url===url)).length};
    });
  }
  host.invoke=async(cmd,args={})=>{
    const result=await base(cmd,args);
    if(cmd==='get_github_auth_state' && guest)return {hasToken:false,user:null};
    if(cmd==='get_app_settings' && guest)result.general.showWelcomeOnStartup=true;
    if(cmd==='save_github_token')guest=false;
    const d=args.request;
    if(cmd==='preview_local_capture'){
      if(d.body==='slow')await new Promise(resolve=>state.releasePreview=resolve);
      return candidates(d);
    }
    if(cmd==='save_local_capture'){
      const id=d.sourceId||d.requestId;
      const row=data.find(r=>r.id===id);
      if(!row || d.sourceId){
        const targets=[...(row?.targets??[]),...candidates(d).filter(t=>d.selected.includes(t.id))];
        data=[{...d,id,targets,projectUrls:targets.filter(t=>t.kind==='项目').map(t=>t.url),revision:1,archived:false,platform:'本机'},...data.filter(r=>r.id!==id)];
        persist();
      }
      if(state.lost){state.lost=false;throw Error('回执丢失');}
      return {id,archived:row?.archived??false,duplicate:!!row};
    }
    if(cmd==='archive_local_capture'){data.find(r=>r.id===args.id).archived=args.archived; persist();}
    if(cmd==='list_local_captures')return data.filter(r=>r.archived===args.archived &&
      [r.title,r.note,r.body,...r.targets.map(t=>t.label)].some(t=>t.includes(args.keyword))).map(r=>({...r,
        targets:r.targets.map(t=>({...t,origins:data.filter(s=>s.targets.some(x=>x.id===t.id)).length}))}));
    if(cmd==='star_local_repository'){
      if(!args.repair)state.puts=(state.puts||0)+1;
      return {status:name.startsWith('215')&&!args.repair?'starred_pending_sync':'imported',githubStarred:true};
    }
    return result;
  };
}
export async function runLocal({run,nav,output}) {
  const options={prepare}, guest={prepare,welcome:true};
  const box=(p,name)=>p.getByRole('textbox',{name,exact:true});
  const input=p=>box(p,'粘贴内容');
  const enter=async p=>{await nav(p,'收集');await input(p).waitFor();};
  const save=async(p,n=0,editing=false)=>{
    const action=editing?'保存补充（新增 '+n+' 项）':'保存到本机（已选 '+n+' 项）';
    await nav(p,action);await button(p,action).waitFor({state:'hidden'});
  };
  const calls=(p,key)=>p.evaluate(k=>window.__FSL_ACCEPTANCE__.calls.filter(x=>x.command===k).map(x=>x.args),key);
  const repo='https://github.com/demo/helper';
  const one=async(p,title)=>{await input(p).fill(title+'\n'+repo);await p.getByRole('checkbox',{name:/项目 · demo/}).check();await save(p,1);};
  await run('204-discover-local-star',async p=>{
    await nav(p,'发现');await nav(p,'先放进收集箱');await p.getByText('已在本机收集',{exact:false}).first().waitFor();
    assert.equal((await calls(p,'star_local_repository')).length,0);
    await nav(p,'在 GitHub 收藏');await p.getByText('已加入资料库').first().waitFor();
    assert.equal((await calls(p,'star_local_repository'))[0].accountId,'1');
    await enter(p);await p.getByText('fixture/daily-star',{exact:true}).first().waitFor();
  },options);
  await run('205-welcome-local',async p=>{
    await p.getByText(/不连账号也能/).waitFor();await nav(p,'先去收集');await input(p).waitFor();
    await nav(p,'今日');await nav(p,'去收集');await input(p).waitFor();
    await nav(p,'发现');await nav(p,'先放进收集箱');
    assert.equal(await button(p,'在 GitHub 收藏').count(),0);
    await enter(p);await p.getByText('fixture/daily-star',{exact:true}).first().waitFor();
    assert.equal((await calls(p,'save_github_token')).length,0);
  },guest);
  await run('208-guest-offline',async p=>{
    await nav(p,'先去收集');await input(p).fill('纯文字\n保留第二段');await box(p,'备注').fill('关键词');
    await save(p);await box(p,'查找本机资料').fill('关键词');await p.getByText('纯文字',{exact:true}).click();
    assert.equal(await p.getByText(/保留第二段/).textContent(),'纯文字\n保留第二段');
    for(const cmd of ['list_inbox','commit_capture_batch','star_local_repository','test_ai_connection','generate_ai_tag_network'])
      assert.equal((await calls(p,cmd)).length,0);
  },guest);
  await run('209-supplement-skills',async p=>{
    await enter(p);await input(p).fill('https://x.com/example/status/123');await save(p);
    await nav(p,'编辑备注');
    const links=[repo,repo+'/blob/main/a/SKILL.md',repo+'/blob/main/b/SKILL.md','https://example.org/a','https://example.org/b','https://example.org/no'];
    await input(p).fill(['第一帖',...links].join('\n'));
    assert.equal(await box(p,'推荐出处').inputValue(),'https://x.com/example/status/123');
    const rows=p.getByLabel('本机候选').getByRole('checkbox');
    await rows.nth(5).waitFor();
    for(let i=0;i<5;i++)await rows.nth(i).check();
    assert.equal(await rows.nth(5).isChecked(),false);await save(p,5,true);
    await p.getByRole('link',{name:/Skill/}).last().waitFor();
    assert.equal(await p.getByRole('link',{name:/Skill/}).count(),2);
    assert.equal(await p.getByRole('link',{name:/example.org\/no/}).count(),0);
    await input(p).fill('第二帖\n'+repo);
    await p.getByRole('checkbox',{name:/项目 · demo/}).check();
    await p.getByText(/将追加推荐出处/).waitFor();
    await save(p,1);
    await button(p,'推荐出处 2 条').first().waitFor();
    assert.equal(await button(p,'推荐出处 2 条').count(),2);
    await p.screenshot({path:path.join(output,'two-origins.png')});
  },options);
  await run('210-lost-receipt',async p=>{
    await enter(p);await input(p).fill('重试不要重复');await p.evaluate(()=>window.__FSL_ACCEPTANCE__.lost=true);
    await nav(p,'保存到本机（已选 0 项）');await p.getByText(/回执丢失/).waitFor();
    assert.equal(await input(p).inputValue(),'重试不要重复');await save(p);
    await p.locator('summary').filter({hasText:'重试不要重复'}).waitFor();
    const writes=await calls(p,'save_local_capture');assert.equal(writes.length,2);assert.deepEqual(writes[0],writes[1]);
  },options);
  await run('211-local-archive-reload',async p=>{
    await enter(p);await one(p,'归档示例');await nav(p,'归档');await p.getByRole('button',{name:/^已归档/}).first().click();await p.getByRole('button',{name:'本机已归档',exact:true}).click();await nav(p,'恢复');
    await p.reload();await enter(p);await p.getByText('归档示例',{exact:true}).waitFor();await button(p,'推荐出处 1 条').waitFor();
  },options);
  await run('212-stale-preview',async p=>{
    await enter(p);await input(p).fill('slow');await p.waitForFunction(()=>!!window.__FSL_ACCEPTANCE__.releasePreview);
    await input(p).fill(repo);await p.getByRole('checkbox',{name:/项目 · demo/}).check();
    await p.evaluate(()=>window.__FSL_ACCEPTANCE__.releasePreview());await save(p,1);
    await button(p,'推荐出处 1 条').waitFor();
  },options);
  await run('213-local-narrow',async p=>{
    await enter(p);await input(p).fill(Array.from({length:32},(_,i)=>'https://example.org/'+i).join('\n'));
    await nav(p,'折叠原文');const rows=p.getByLabel('本机候选');await rows.getByRole('checkbox').last().check();
    assert.ok(await rows.evaluate(el=>el.scrollHeight>el.clientHeight && el.scrollTop>0));
    const action=button(p,'保存到本机（已选 1 项）');await action.scrollIntoViewIfNeeded();
    assert.ok(await action.evaluate(el=>{const b=el.getBoundingClientRect();return el.contains(document.elementFromPoint(b.x+b.width/2,b.y+b.height/2));}));
    await p.screenshot({path:path.join(output,'local-narrow.png')});await save(p,1);
  },{prepare,viewport:{width:720,height:560}});
  await run('214-disconnect-and-reconnect',async p=>{
    await enter(p);await one(p,'留在本机');await nav(p,'打开设置');await nav(p,'断开连接');await p.locator('input[type=password]').waitFor();
    await enter(p);await p.getByText('留在本机',{exact:true}).waitFor();assert.equal(await button(p,'在 GitHub 收藏').count(),0);
    await input(p).fill('断开后新增');await save(p);await nav(p,'打开设置');
    await p.locator('input[type=password]').fill('fixture-only');await nav(p,'连接 GitHub');await button(p,'断开连接').waitFor();
    await enter(p);await p.locator('summary').filter({hasText:'断开后新增'}).waitFor();await p.getByText('留在本机',{exact:true}).waitFor();
    assert.equal((await calls(p,'star_local_repository')).length,0);
  },options);
  await run('215-repair-only',async p=>{
    await nav(p,'发现');await nav(p,'在 GitHub 收藏');await nav(p,'补本机同步');await p.getByText('已加入资料库').first().waitFor();
    assert.deepEqual((await calls(p,'star_local_repository')).map(x=>x.repair),[false,true]);
    assert.equal(await p.evaluate(()=>window.__FSL_ACCEPTANCE__.puts),1);
  },options);
  await run('216-local-draft-and-filter',async p=>{
    await enter(p);await input(p).fill('换页保留');await box(p,'本机标题').fill('复习清单');await nav(p,'今日');await enter(p);
    assert.equal(await input(p).inputValue(),'换页保留');await save(p);
    const search=box(p,'查找本机资料');await search.fill('无结果');await p.getByText(/没有匹配的本机资料/).waitFor();
    await search.fill('复习');await p.getByText('复习清单',{exact:true}).waitFor();
  },options);
}
