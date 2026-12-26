import assert from 'node:assert/strict';
import { join } from 'node:path';
import { writeFile } from 'node:fs/promises';

const sizes=[{width:720,height:560},{width:1280,height:820}];
const repo='https://github.com/demo/helper';
const box=(p,name)=>p.getByRole('textbox',{name,exact:true});
const button=(p,name)=>p.getByRole('button',{name,exact:true}).first();
const options={keyword:'',offset:0,archived:false};
const top=loc=>loc.evaluate(el=>el.getBoundingClientRect().top);

export async function captureLayout({run,nav,output,backend,prepare}){
  for(const [i,viewport] of sizes.entries()){
    const size=viewport.width+'x'+viewport.height;
    const config={viewport,backend,prepare};
    await backend('start',{guest:false});
    await run(229+i+'-capture-order',async p=>{
      await backend('seed_posts');
      await nav(p,'收集');
      await p.getByText('账号历史记录',{exact:true}).first().waitFor();
      await box(p,'粘贴内容').fill(repo);
      await p.getByLabel('本机候选').getByRole('checkbox').check();
      const local=button(p,'保存到本机（已选 1 项）'), account=button(p,'加入收集箱（1）');
      await account.waitFor();
      await local.evaluate(el=>el.scrollIntoView({block:'center'}));
      const positions={
        local:await top(local),account:await top(account),
        accountHistory:await top(p.getByRole('group',{name:'收集箱筛选'})),
      };
      await p.screenshot({path:join(output,'capture-'+size+'.png')});
      await writeFile(join(output,'capture-'+size+'.json'),JSON.stringify(positions));
      assert.ok(Math.max(positions.local,positions.account)<positions.accountHistory,JSON.stringify(positions));
      assert.ok(await p.getByLabel('内容预览').getByText(/本机识别/).isVisible());
      await p.getByRole('button',{name:/^本机暂存/}).click();
      await p.locator('article summary').nth(19).waitFor();
      const edit=button(p,'编辑备注');
      assert.equal(await edit.isDisabled(),true);
      assert.ok(await edit.evaluate(el=>Number(getComputedStyle(el).opacity)<0.7));
      assert.equal(await p.evaluate(()=>window.writes.length),0);
      return positions;
    },config);

    await backend('start',{guest:false});
    await run(231+i+'-capture-edit',async p=>{
      const body=[repo,repo+'/blob/main/a/SKILL.md',repo+'/blob/main/b/SKILL.md',repo+'-next'].join('\n');
      const targets=await backend('preview_local_capture',{request:{body}});
      assert.deepEqual(targets.map(t=>t.kind),['项目','Skill','Skill','项目']);
      const ids=targets.map(t=>t.id);
      const request={body,title:'设计资源',note:'原备注',requestId:'editing',selected:ids.slice(0,3)};
      await backend('save_local_capture',{request});
      // 第四个项目在别的原文中已关联，不可用全库出处计数推断本帖的选择。
      await backend('save_local_capture',{request:{body:repo+'-next',title:'另一帖',requestId:'other',selected:[ids[3]]}});
      const read=async()=> (await backend('list_local_captures',options)).find(x=>x.title===request.title);
      const edit=async()=>p.locator('article',{hasText:'设计资源'}).getByRole('button',{name:'编辑备注',exact:true}).click();
      const candidates=p.getByLabel('本机候选').getByRole('checkbox');
      const state=async()=>candidates.evaluateAll(xs=>xs.map(x=>[x.checked,x.disabled]));
      const locked=[[true,true],[true,true],[true,true]];
      await nav(p,'收集');await p.getByRole('button',{name:/^本机暂存/}).click();await edit();await candidates.nth(3).waitFor();
      await p.screenshot({path:join(output,'edit-'+size+'.png')});
      assert.deepEqual(await state(),[...locked,[false,false]]);
      await p.getByText(/正在补充.*设计资源/).waitFor();
      for(const name of ['标题（可选）','原帖链接（可选）'])assert.ok(await p.getByText(name,{exact:true}).isVisible());
      assert.equal(await p.getByLabel('本机候选').getByText('已关联',{exact:true}).count(),3);
      assert.equal(await p.getByLabel('内容预览').count(),0);
      await box(p,'粘贴内容').fill(repo+'-next');
      await candidates.nth(3).waitFor();
      assert.deepEqual(await state(),[...locked,[false,false]]);
      await box(p,'备注').fill('取消的修改');await candidates.nth(3).check();await nav(p,'取消补充');
      assert.equal((await read()).note,'原备注');
      assert.equal((await read()).body,body);
      await edit();await box(p,'备注').fill('只改备注');await nav(p,'保存补充');
      await button(p,'保存补充').waitFor({state:'hidden'});
      const updated=await read();
      assert.equal(updated.note,'只改备注');assert.deepEqual(updated.targets.map(t=>t.id),ids.slice(0,3));
      await edit();await candidates.nth(3).check();await box(p,'备注').fill('补充工具');
      await nav(p,'今日');await nav(p,'收集');await candidates.nth(3).waitFor();
      assert.equal(await box(p,'备注').inputValue(),'补充工具');
      assert.deepEqual(await state(),[...locked,[true,false]]);
      const action='保存补充（新增 1 项）';
      await button(p,action).evaluate(el=>el.scrollIntoView({block:'center'}));
      await p.screenshot({path:join(output,'edit-add-'+size+'.png')});
      await nav(p,action);await button(p,action).waitFor({state:'hidden'});
      const saved=await read();
      assert.equal(saved.note,'补充工具');assert.equal(saved.revision,3);
      assert.deepEqual(saved.targets.map(t=>t.id),ids);
      assert.equal(saved.targets[3].origins,2);
      assert.deepEqual(await p.evaluate(()=>window.writes.map(w=>w.args.request.selected)),[[],[ids[3]]]);
      assert.ok(await p.evaluate(()=>window.writes.every(w=>!('supplement' in w.args.request))));
      assert.deepEqual(await backend('counts'),[2,0,0,5]);
      return {original:3,after:saved.targets.length,revision:saved.revision};
    },config);
  }
}

export async function solveLayout({run,find,copyButton,output}){
  for(const [i,viewport] of sizes.entries()){
    const size=viewport.width+'x'+viewport.height;
    await run(233+i+'-solve-viewport',async p=>{
      await find(p);
      const toggles=p.getByRole('button',{name:/^(从交接单移除|加入交接单) fixture\//});
      await toggles.nth(2).waitFor();
      const stats=await toggles.evaluateAll(async buttons=>{
        const list=buttons[0].parentElement.parentElement;
        const page=list.closest('section.h-full');
        if(innerWidth<900)list.scrollIntoView({block:'center'});
        await new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r)));
        function bounds(el){
          const {top,bottom}=el.getBoundingClientRect();
          return [Math.ceil(top),Math.floor(bottom)];
        }
        const [start,end]=bounds(list),[outerStart,outerEnd]=bounds(page);
        const [cardStart,cardEnd]=bounds(list.closest('section'));
        const top=Math.max(0,start,outerStart,cardStart),bottom=Math.min(innerHeight,end,outerEnd,cardEnd);
        const rows=buttons.map(button=>{
          const row=button.parentElement.getBoundingClientRect();
          const b=button.getBoundingClientRect();
          return {height:row.height,full:row.top>=top-1 && row.bottom<=bottom+1 &&
            !button.disabled && button.contains(document.elementFromPoint(b.x+b.width/2,b.y+b.height/2))};
        });
        return {height:list.clientHeight,visible:bottom-top,rows,outerScroll:page.scrollTop};
      });
      await p.screenshot({path:join(output,'solve-'+size+'.png')});
      await writeFile(join(output,'solve-'+size+'.json'),JSON.stringify(stats));
      assert.ok(stats.rows.filter(r=>r.full).length>=2,JSON.stringify(stats));
      assert.ok(stats.visible>=stats.rows[0].height+stats.rows[1].height-2);
      if(viewport.width===720)assert.ok(stats.outerScroll>0);
      assert.equal(await p.locator('#solve-ai-cost').innerText(),"默认关闭，先显示本地查找结果。开启后，AI 会按你的需求重新排列候选项目，使用按需额度。发送前会先预留额度，实际用量按回执记录，费用以服务商账单为准。关闭只影响后续查找。");
      for(let k=0;k<2;k++){
        const btn=toggles.nth(k);
        const before=await btn.getAttribute('aria-pressed');
        // cover 默认预选（true），疑似停更的 legacy 默认不预选（false）
        assert.equal(before, k===0?'true':'false');
        await btn.click();assert.equal(await btn.getAttribute('aria-pressed'),before==='true'?'false':'true');
        await btn.click();assert.equal(await btn.getAttribute('aria-pressed'),before);
      }
      const copy=copyButton(p);
      await copy.scrollIntoViewIfNeeded();
      await copy.click({trial:true});
      await p.screenshot({path:join(output,'handoff-'+size+'.png')});
      await copy.click();
      await p.waitForFunction(()=>window.__FSL_ACCEPTANCE__.clipboard?.includes('fixture/cover') &&
        !window.__FSL_ACCEPTANCE__.clipboard.includes('fixture/legacy'));
      await p.getByRole('button',{name:'加入交接单 fixture/legacy',exact:true}).click();
      await p.waitForFunction(()=>window.__FSL_ACCEPTANCE__.clipboard!==undefined);
      await copy.click();
      await p.waitForFunction(()=>window.__FSL_ACCEPTANCE__.clipboard?.includes('fixture/legacy') &&
        window.__FSL_ACCEPTANCE__.clipboard.includes('注意：该工具疑似停更'));
      return stats;
    },{viewport});
  }
}
