import { question, submit } from './flow-helpers.mjs';
import assert from 'node:assert/strict';
import { join } from 'node:path';
import { startBackend } from './local-rework.mjs';
import { prepare } from './batch-two.mjs';

const x='https://x.com/demoposter/status/1843721603553374433';
const alias=x.replace('x.com','twitter.com');
const repo='https://github.com/demo/fresh';
const text='我的推荐\n'+repo;
const manual='https://blog.example.org/recommend';
const cases=[
  ['first',x+'\n'+text,x], ['last',text+'\n'+x,x],
  ['inline','原帖 '+x+' 推荐\n'+repo,x], ['ordinary',text,''],
  ['tracked',x+'?s=20\n'+text,x+'?s=20'],
  ['twitter','我的推荐\n'+alias+'\n'+repo,alias],
  ['replace',x+'\n'+text,manual],['clear',x+'\n'+text,''],
];

export async function runBatchTwoReview({run,nav,output}) {
  const {backend,close}=startBackend();
  try {
    let n=305;
    for(const [name,body,source] of cases) for(const links of [false,true]) {
      const id=n++ +'-post-'+name+(links?'-links':'-body');
      const edited=['replace','clear'].includes(name);
      const targets=edited?[repo,x].sort():[repo];
      await backend('start',{guest:false});
      await backend('seed_b2');
      await run(id,async p=>{
        await nav(p,'收集');
        const box=p.getByLabel('粘贴内容',{exact:true}), origin=p.getByLabel('推荐出处',{exact:true});
        const local=p.getByLabel('本机候选',{exact:true}), account=p.getByLabel('内容预览',{exact:true});
        await box.fill(body);
        await account.getByRole('checkbox',{name:/fresh/}).waitFor();
        if(edited) {
          await origin.fill(source);
          await local.getByText('只选新项目（2）').waitFor();
        }
        for(const scope of [local,account]) {
          await scope.getByRole('button',{name:'只选新项目（'+targets.length+'）'}).click();
          assert.equal(await scope.getByRole('checkbox',{checked:true}).count(),targets.length);
        }
        assert.equal(await origin.inputValue(),source);
        if(['tracked','last','replace'].includes(name)) await p.screenshot({path:join(output,id+'.png')});
        await account.getByRole('button',{name:links?/^只放所选链接/:'保存正文'}).click();
        await p.waitForFunction(()=>document.querySelector('textarea[aria-label="粘贴内容"]').value===''||document.querySelector('[role="alert"]'));
        assert.equal(await box.inputValue(),'',(await p.locator('[role=alert]').allTextContents()).join());
        const requests=await p.evaluate(()=>window.b2.filter(r=>r.cmd==='save_capture_source').map(r=>r.args.request));
        assert.equal(requests.length,1);
        const [req]=requests;
        assert.deepEqual(Object.keys(req.selection.stamps).sort(),targets);
        assert.equal(req.sourceUrl??'',source);
        assert.equal(req.selection.linksOnly,links);
        const direct=links && !source;
        const saved=await backend('review_post');
        assert.equal(saved.inbox,targets.length+Number(!direct));
        assert.equal(saved.original,source);
        assert.equal(saved.body,links?'':name==='first'||name==='tracked'?text:body);
        assert.deepEqual(saved.targets,targets);
        assert.equal(saved.links,direct?0:targets.length);
        assert.equal(saved.receipts,1);
        await p.getByText('新收 '+targets.length+' 条',{exact:true}).first().waitFor();
        return {source,links,saved};
      },{backend,prepare});
    }
  } finally {await close()}
}

// 同库核对候选与真实交接请求，账号和选中状态都走应用本身。
export async function runQueryReview({run,nav,output}) {
  const {backend,close}=startBackend();
  try{
    await backend('start',{guest:false});
    await backend('seed_b2');
    await run('321-query-groups-and-handoff',async p=>{
      const evidence=[];
      for(const [query,expected] of [
        ...['抠图','rembg','remove background','抠图 rembg','rembg 抠图','抠图 remove background','rembg remove background','抠图 抠图'].map(q=>[q,'1234']),
        ['抠图 whisper',''],['抠图 paint','1'],['抠图 unknownxyz',''],['语音转文字 other','5'],
        ['抠图 不存在的工具',''],['语音转文字 whisper','5'],['whisper','5'],['字幕 抠图','']
      ]){
        const library=await backend('list_library_view',{filters:{keyword:query,sort:'relevance',cardState:'all',limit:20}});
        const quick=await backend('search_command_palette',{query});
        const solve=await backend('solve_v2',{query});
        const ids=Array.from(expected,n=>'1:'+n);
        for(const rows of [library.items,quick,solve.hits]) assert.deepEqual(rows.map(h=>h.id).sort(),ids,query);
        assert.equal(solve.fullMatchCount,ids.length,query);
        assert(solve.hits.every(h=>h.fullMatch && !h.missing.length && h.why));
        assert.deepEqual([...solve.preselected].sort(),ids.filter(id=>!['1:2','1:3'].includes(id)));
        evidence.push({query,ids,reasons:solve.hits.map(h=>h.matchReason||h.why),selected:solve.preselected});
      }
      await nav(p,'找方案');
      for(const [query,ids] of [['抠图 rembg',['1:1','1:4']],['抠图 paint',['1:1']]]){
        await question(p).fill(query);
        await submit(p);
        await p.waitForFunction(({query,ids})=>{
          const latest=window.b2.findLast(c=>c.cmd==='solve_v2');
          const pack=window.b2.findLast(c=>c.cmd==='build_reference_pack_v2');
          return latest?.args.query===query && window.b2.indexOf(pack)>window.b2.indexOf(latest)
            && pack.args.request.items.map(i=>i.repoId).sort().join(',')===ids.join(',');
        },{query,ids});
        assert.equal(await p.getByRole('button',{name:/^从交接单移除 demo\//}).count(),ids.length);
        await p.screenshot({path:join(output,'321-'+ids.length+'.png')});
      }
      assert(!await p.evaluate(()=>window.b2.some(c=>c.cmd==='solve_rerank_v2')));
      return evidence;
    },{backend,prepare});
  }finally{await close()}
}
