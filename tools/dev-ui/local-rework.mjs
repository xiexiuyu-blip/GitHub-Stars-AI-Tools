import { captureLayout } from './collection-layout.mjs';
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { once } from 'node:events';
import { createInterface } from 'node:readline';
import { join, win32 } from 'node:path';
import { lstatSync, realpathSync } from 'node:fs';

export function browserCommand(platform, env) {
  if (platform !== 'win32') return ['tools/cards/run.sh', ['rust-test', 'local_browser_session']];
  // PowerShell 已核对本次构建的可执行文件和摘要，Node 不借助 shell、PATH 或文件关联。
  const normal = value => {
    if (typeof value !== 'string' || !/^[a-z]:[\\/]/i.test(value)) return null;
    const path = win32.normalize(value);
    return value.replaceAll('/', '\\') === path ? path : null;
  };
  const file = normal(env.FSL_WIN01_BROWSER_EXE);
  const root = normal(env.CARGO_TARGET_DIR);
  const id = file && /^gsat_desktop_lib-([0-9a-f]+)\.exe$/.exec(win32.basename(file))?.[1];
  if (!root || !id) throw Error('缺少本次 Windows x64 构建的 Rust 测试程序。');
  const release = win32.join(root, 'x86_64-pc-windows-msvc', 'release');
  const exact = (...parts) => win32.relative(win32.join(release, ...parts), win32.dirname(file)) === '';
  if (!exact('deps') && !(id.length === 16 && exact('build', 'gsat-desktop', id, 'out'))) {
    throw Error('布局测试需要本次 Windows x64 构建的 Rust 测试程序。');
  }
  // 与 run.sh 保持一致。单线程 libtest 会把测试名拼在首条 FSL: 回执之前。
  return [file, ['--exact', 'local_captures::tests::browser::local_browser_session',
    '--nocapture', '--test-threads=8', '--color', 'never']];
}

// 每个旅程新建一份真实迁移库，标准流只连接当前测试进程。
export function startBackend() {
  const [file, args] = browserCommand(process.platform, process.env);
  if (process.platform === 'win32' &&
      (!lstatSync(file).isFile() || win32.relative(file, realpathSync.native(file)) !== '')) {
    throw Error('布局测试程序路径已变化。');
  }
  const child=spawn(file,args,{
    shell:false,windowsHide:true,
    env:{...process.env,FSL_LOCAL_BROWSER:'stdio',RUST_TEST_NOCAPTURE:'1'},stdio:['pipe','pipe','inherit']
  });
  const pending=[];
  const exit=once(child,'close');
  createInterface({input:child.stdout.setEncoding('utf8'), crlfDelay:Infinity}).on('line',line=>{
    if(!line.startsWith('FSL:'))return;
    const {Ok,Err}=JSON.parse(line.slice(4)), {resolve,reject}=pending.shift();
    if(Err)reject(Error(Err));else resolve(Ok);
  });
  const rejectPending = error => pending.splice(0).forEach(p => p.reject(error));
  exit.then(() => rejectPending(Error('测试进程中断')), rejectPending);
  function backend(cmd,args={}){
    return new Promise((resolve,reject)=>{
      if(child.exitCode!==null)return reject(Error('测试进程已退出'));
      pending.push({resolve,reject});
      child.stdin.write(JSON.stringify([cmd,args])+'\n','utf8');
    });
  }
  return {backend,close:async()=>{child.stdin.end();assert.equal((await exit)[0],0);}};
}

function prepare(name,guest){
  const api=window.__TAURI_INTERNALS__, raw=api.invoke;
  if(name.endsWith('-capture-order')){
    void raw('save_capture_source',{request:{text:'账号历史记录',sourcePlatform:'other'}});
  }
  window.writes=[];
  api.invoke=async(cmd,args={})=>{
    if(guest && cmd==='get_github_auth_state')return {hasToken:false,user:null};
    if(guest && cmd==='get_app_settings')return {...await raw(cmd,args),general:{showWelcomeOnStartup:true}};
    if(!['preview_capture','get_capture_source','save_local_capture','preview_local_capture','list_local_captures','archive_local_capture','save_capture_source','commit_capture_batch'].includes(cmd))
      return raw(cmd,args);
    if(window.delay && name.endsWith('rollback') && cmd==='save_local_capture'){
      window.delay=false;
      await new Promise(resolve=>window.release=resolve);
    }
    const reply=await window.captureIPC(cmd,args);
    if(cmd.startsWith('save_') || cmd==='commit_capture_batch'){
      window.writes.push({cmd,args,reply});
      if(window.delay){
        window.delay=false;
        await new Promise(resolve=>window.release=resolve);
        if(name.endsWith('lost'))throw Error('回执丢失');
      }
    }
    return reply;
  };
}

const repo='https://github.com/fox/canonical';
const box=(p,name)=>p.getByRole('textbox',{name,exact:true});
const input=p=>box(p,'粘贴内容');
const check=p=>p.getByLabel('本机候选').getByRole('checkbox').first();
const button=(p,name)=>p.getByRole('button',{name,exact:true}).first();
const label=n=>'保存到本机（已选 '+n+' 项）';
const titles=p=>p.locator('article summary').allTextContents();
async function save(p,n=0){
  const action=n==='edit'?'保存补充':label(n);
  await button(p,action).click();
  await button(p,action).waitFor({state:'hidden'});
}
export async function runRework({run,nav,output}){
  const {backend,close}=startBackend();
  const journey=async(name,test,guest=false)=>{
    await backend('start',{guest});
    await run(name,test,{backend,prepare,prepareData:guest,welcome:guest});
  };
  try {
    await captureLayout({run,nav,output,backend,prepare});
    let i=217;
    for(const mode of ['guest','connected','account','links'])for(const lost of [false,true]){
      const name=(mode==='links'?(lost?227:226):i++)+'-late-'+mode+(lost?'-lost':'-success');
      await journey(name,async p=>{
        await nav(p,mode==='guest'?'先去收集':'收集');
        const first=mode==='links'?repo:'甲的正文';
        await input(p).fill(first);await box(p,'备注').fill('甲备注');
        await p.evaluate(()=>window.delay=true);
        const action=mode==='account'?'保存正文':mode==='links'?'加入收集箱（1）':label(0);
        await nav(p,action);await p.waitForFunction(()=>!!window.release);
        await nav(p,'今日');await nav(p,'收集');
        await input(p).fill('乙的正文\n'+repo);await box(p,'本机标题').fill('乙标题');await box(p,'备注').fill('乙备注');
        await check(p).check();
        const fields=async()=>[await input(p).inputValue(),await box(p,'本机标题').inputValue(),await box(p,'备注').inputValue(),await check(p).isChecked()];
        const before=await fields();
        await p.evaluate(()=>window.release());
        await p.evaluate(()=>new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(()=>r()))));
        assert.equal(await input(p).inputValue(),before[0]);
        assert.deepEqual(await fields(),before);
        await save(p,1);await p.locator('summary',{hasText:'乙标题'}).click();
        await p.getByText('乙备注',{exact:true}).waitFor();
        if(lost){
          await nav(p,'恢复未保存的草稿');
          assert.equal(await input(p).inputValue(),first);
          assert.equal(await box(p,'备注').inputValue(),'甲备注');
          if(mode==='links'){
            // 已写入的链接重开时不再可选。用同一请求复核后端重放也不多写。
            const add=button(p,'加入收集箱');
            await add.waitFor();assert.equal(await add.isDisabled(),true);
            const {cmd,args}=await p.evaluate(()=>window.writes[0]);
            assert.equal((await backend(cmd,args)).duplicateBatch,true);
          }else{
            await nav(p,action);await p.waitForFunction(()=>window.writes.length===3);
            const [a,,retry]=await p.evaluate(()=>window.writes);
            assert.deepEqual(a.args,retry.args);
            if(mode==='account')assert.equal(retry.reply.duplicateSubmission,true);
            else assert.equal(a.reply.id,retry.reply.id);
          }
        }
        const counts=await backend('counts');
        assert.deepEqual(counts,mode==='account'?[1,1,0,1]:mode==='links'?[1,0,0,1]:[2,0,0,1]);
        if(mode==='links')assert.equal(await backend('inbox_count'),1);
        return {counts};
      },mode==='guest');
    }
    await journey('223-exact-origins',async p=>{
      await backend('seed_posts');await nav(p,'收集');
      await nav(p,'推荐出处 21 条');
      await p.locator('summary',{hasText:/^帖子1$/}).waitFor();
      const page1=await titles(p);
      assert.deepEqual(page1,Array.from({length:20},(_,i)=>'帖子'+(20-i)));
      await nav(p,'下一页本机资料');
      await p.getByText('帖子0',{exact:true}).waitFor();
      assert.deepEqual(await titles(p),['帖子0']);
      await nav(p,'归档');await button(p,'恢复').waitFor();
      await nav(p,'上一页本机资料');await nav(p,'推荐出处 21 条');
      await nav(p,'下一页本机资料');await button(p,'恢复').waitFor();
      assert.deepEqual(await titles(p),['帖子0']);
      await p.screenshot({path:join(output,'archived-origin.png')});
      await nav(p,'恢复');await button(p,'归档').waitFor();
      assert.deepEqual(await titles(p),['帖子0']);
      await nav(p,'返回本机列表');await p.getByText('帖子21',{exact:true}).waitFor();
      return {page1,archivedAndRestored:'帖子0'};
    });
    await journey('224-rediscover-archived',async p=>{
      await nav(p,'发现');await nav(p,'先放进收集箱');await p.getByText('已在本机收集',{exact:false}).first().waitFor();
      await nav(p,'收集');await nav(p,'编辑备注');await box(p,'备注').fill('保留发现备注');await save(p,'edit');
      await nav(p,'归档');await button(p,'归档').waitFor({state:'hidden'});
      await p.reload(); // 清掉首次保存的提示，保留同一 SQLite 库
      await nav(p,'发现');await nav(p,'先放进收集箱');
      await p.getByText(/已归档/).first().waitFor();
      assert.equal(await p.getByText('已保存到本机收集箱',{exact:true}).count(),0);
      await nav(p,'恢复本机条目');await p.getByText('已恢复到本机收集箱').waitFor();await nav(p,'收集');await p.locator('article summary').click();
      await p.getByText('保留发现备注',{exact:true}).waitFor();
      assert.deepEqual(await backend('counts'),[1,0,0,1]);
    });
    await journey('225-replace-auto-source',async p=>{
      await nav(p,'收集');
      const post='https://x.com/demo/status/123',other=post+'4';
      const origin=box(p,'推荐出处');
      await input(p).fill(post);assert.equal(await origin.inputValue(),post);
      await input(p).fill(other);assert.equal(await origin.inputValue(),other);
      await input(p).fill('无关教程');assert.equal(await origin.inputValue(),'');
      await save(p);
      await input(p).fill('手填示例');await origin.fill(post);await input(p).fill(other+'\n手填保留');
      assert.equal(await origin.inputValue(),post);
      await save(p);
      await p.locator('article',{hasText:other}).first().getByRole('button',{name:'编辑备注',exact:true}).click();
      await input(p).fill('补充原文');assert.equal(await origin.inputValue(),post);await save(p,'edit');
      assert.deepEqual((await backend('list_local_captures',{keyword:'',archived:false,offset:0})).map(r=>[r.body,r.sourceUrl]),[['补充原文',post],['无关教程','']]);
    });
    await journey('228-write-rollback',async p=>{
      await nav(p,'收集');
      await input(p).fill('未落库的甲');await box(p,'本机标题').fill('甲标题');
      await backend('reject_first');
      await p.evaluate(()=>window.delay=true);
      await nav(p,label(0));await p.waitForFunction(()=>!!window.release);
      await nav(p,'今日');await nav(p,'收集');
      await input(p).fill('乙');await box(p,'本机标题').fill('乙标题');
      await p.evaluate(()=>window.release());
      await button(p,'恢复未保存的草稿').waitFor();
      assert.equal(await input(p).inputValue(),'乙');
      assert.deepEqual(await backend('counts'),[0,0,0,0]);
      await save(p);
      await backend('allow_first');
      await nav(p,'恢复未保存的草稿');assert.equal(await box(p,'本机标题').inputValue(),'甲标题');
      await save(p);await p.getByText('甲标题',{exact:true}).waitFor();
      assert.deepEqual(await titles(p),['甲标题','乙标题']);
    });
  } finally {await close();}
}
