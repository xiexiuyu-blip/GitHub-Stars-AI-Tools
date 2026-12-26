window.addEventListener('DOMContentLoaded', async () => {
  const mode = window.clearMode;
  const invoke = (name,args={}) => window.__TAURI_INTERNALS__.invoke(name,args);
  const emit = (event,payload) => invoke('plugin:event|emit',{event,payload});
  const verify = (value,message) => { if (!value) throw new Error(message); };
  function until(test, label) {
    return new Promise((resolve,reject)=>{
      const watch = new MutationObserver(check);
      const timeout = setTimeout(()=>{watch.disconnect();reject(Error('超时 '+label+' '+document.body.innerText.slice(0,330)));},10000);
      function check() {
        const result=test();
        if (result){watch.disconnect();clearTimeout(timeout);resolve(result);}
      }
      watch.observe(document.body,{subtree:true,childList:true,attributes:true,characterData:true});
      check();
    });
  }
  const button = label => [...document.querySelectorAll('button')].find(el=>{
    if (el.disabled || !el.getClientRects().length) return false;
    const copy=el.cloneNode(true);
    copy.querySelectorAll('[aria-hidden=true],svg').forEach(n=>n.remove());
    return (el.getAttribute('aria-label') || copy.textContent.trim())===label;
  });
  const click = async label => {
    const target=await until(()=>button(label),label);
    await emit('fixture-step',label);
    target.click();
  };
  const text = value => until(()=>document.body.innerText.includes(value),value);
  const receipt = data=>emit('fixture-clear-result',{passed:true,...data});
  const closed = ()=>verify(!button('开始设置') && !button('打开设置') && !button('先去收集'),'旧进程不能使用新库');
  const original = '断网重开后仍可找到这条记录';
  try {
    await emit('fixture-step',mode);
    if (mode==='guest' || mode==='again') {
      if (mode==='guest') {
        await until(()=>button('开始设置'),'首次设置');
        await click('先去收集');
        const input=await until(()=>document.querySelector('textarea[aria-label="粘贴内容"]'),'粘贴内容');
        Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype,'value').set.call(input,original);
        input.dispatchEvent(new Event('input',{bubbles:true}));
        await click('保存到本机（已选 0 项）');
      } else await click('收集');
      await until(()=>[...document.querySelectorAll('article summary')].some(el=>el.textContent===original),'本机收集记录');
      const rows=await invoke('list_local_captures',{keyword:original,archived:false,offset:0,targetId:null});
      verify(rows.length===1 && rows[0].body===original,'实际记录内容有误');
      return await receipt({capture:rows[0].id, count:rows.length,welcome:mode==='guest'});
    }
    if (sessionStorage.getItem('cycle')) {
      await text('本机数据已清空');
      closed();
      verify((await invoke('get_backend_status')).localClear.phase==='complete','刷新后状态错误');
      return await receipt({cycle:true,reload:true,blocked:JSON.parse(sessionStorage.getItem('cycle'))});
    }
    if (mode==='resume') {
      await text('资料库已清空，还有步骤未完成');
      closed();
      const left=(await invoke('get_backend_status')).localClear.remaining;
      verify(left.join(',')==='本机设置,GitHub 令牌,清空进度记录','中断进度错误');
      await click('只重试未完成的步骤');
    } else {
      if(mode==='disconnect'){
        await invoke('save_ai_api_key',{provider:'openai',apiKey:'fixture-only'});
        verify(await invoke('has_ai_api_key',{provider:'openai'}),'测试模型密钥未按端点绑定');
      }
      await click('打开设置');
      if (mode==='restore') {
        await click('备份、恢复与导出');
        await click('恢复到这一份…');
        await click('继续恢复');
        await click('稍后重启');
      }
      await click('外观与关于');
      await click('清空本机数据');
      if(mode==='interrupt') await emit('fixture-occupy-settings');
      await click('确认清空');
      if (['restore','unknown','review','disconnect'].includes(mode)) {
        // 旧记录只有日期，不能当作有确切请求时刻的可结转估算。
        const incomplete=mode==='unknown' || mode==='disconnect';
        const reason=mode==='restore'?'待完成的恢复':
          incomplete?'有用量记录无法核实，已保留资料库':'待核对用量';
        const alertText=()=>document.querySelector('dialog [role=alert]')?.textContent;
        await until(()=>alertText()?.includes(reason),reason);
        if(incomplete){
          verify(!alertText().includes('结转') && !button('按预留量结转'),'不可核实的记录不应提示结转');
          const rejected=await invoke('review_ai_estimates',{previewId:null,confirmed:false})
            .then(()=>false,error=>String(error).includes('无法确认待核对用量的来源'));
          verify(rejected,'只有日期的旧记录不应生成可确认的预览');
          const s=await invoke('get_ai_spend_snapshot');
          verify(s.onDemandPending===10000 && s.onDemandLimit===0 && s.pauseAllPaidAi,'拒绝后待核对用量或授权异常');
        }
        if(mode==='review') verify(alertText().includes('按预留量结转'),'可核实的历史估算缺少结转指引');
        verify(!!button(mode==='restore'?'查看备份、恢复与导出':'查看额度与自动整理'),'清空拒绝后没有指向正确的设置');
        verify(!document.body.innerText.includes('重试中'),'确认弹窗不应同时显示背景重试');
        verify(!button('开始设置') && (await invoke('get_github_auth_state')).hasToken,'拒绝后登录丢失');
        if(mode==='disconnect'){
          verify(await invoke('has_ai_api_key',{provider:'openai'}),'拒绝后模型密钥丢失');
          await invoke('clear_ai_api_key',{provider:'openai'});
          verify(!await invoke('has_ai_api_key',{provider:'openai'}),'未能单独移除模型密钥');
          await invoke('clear_github_token');
          verify(!(await invoke('get_github_auth_state')).hasToken,'未断开');
          return await receipt({reason,disconnected:true});
        }
        if(mode!=='review') return await receipt({reason,connected:true});
        const check = async (demand,background)=>{
          const s=await invoke('get_ai_spend_snapshot');
          verify(s.onDemandPending===demand && s.backgroundPending===background && s.onDemandLimit===0 &&
            s.backgroundLimit===0 && s.pauseAllPaidAi, '待核对范围或授权错误 '+JSON.stringify(s));
        };
        await check(10000,12000);
        await click('查看额度与自动整理');
        await click('按预留量结转');
        await text('已满 24 小时，确认后不再占额');
        await check(10000,12000);
        await click('确认结转');
        await text('已按预留量结转');
        await check(0,0);
        await click('外观与关于');
        await click('清空本机数据');
        await click('确认清空');
      }
      if(mode==='interrupt'){
        await text('资料库已清空，还有步骤未完成');
        closed();
        return await receipt({interrupted:true});
      }
    }
    await text('本机数据已清空');
    closed();
    const blocked=[];
    for(const [key,args] of [
      ['save_github_token',{token:''}],['sync_github_stars',{requestId:7}],
      ['commit_capture_batch',{text:'https://example.invalid/item'}],
      ['retry_item_step',{accountId:'42',repoId:'42:1',step:'readme',version:'old'}],
      ['save_app_settings',{settings:{}}],['save_ai_api_key',{provider:'openai',apiKey:'fixture-late-write'}],
      ['clear_local_database',{}],
    ]){
      const error=await invoke(key,args).then(()=>'',String);
      verify(/已清空|已停止使用原资料库|尚未通过启动检查/.test(error),key+' 未正确拦截 '+error);
      blocked.push(key);
    }
    sessionStorage.setItem('cycle',JSON.stringify(blocked));
    await emit('fixture-cycle');
  } catch (error) {await emit('fixture-clear-result',{passed:false,message:String(error)});}
});
