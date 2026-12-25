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
