export function readingFixture(name,{fixture=4,guest=false,mode='',limit=300000}={}){
 const api=window.__TAURI_INTERNALS__,raw=api.invoke;
 const f=window.__FSL_ACCEPTANCE__;
 f.spend.seed({onDemandLimit:limit,pauseAllPaidAi:mode==='pause',onDemandUsed:mode==='exhausted'?limit:0});
 window.reader={sends:0,requests:[],images:[],puts:0,repairs:0,opens:0,offline:false,mode,fixture};
 const r=window.reader;
 api.invoke=async(cmd,args={})=>{
   if(cmd==='get_app_settings'){
     const settings=await raw(cmd,args);
     if(guest)settings.general.showWelcomeOnStartup=true;
     if(mode!=='unconfigured')settings.ai={provider:'openai-compatible',baseUrl:'http://localhost:11434/v1',model:'local'};
     return settings;
   }
   if(cmd==='get_github_auth_state'&&guest)return {hasToken:false,user:null};
   if(cmd==='list_discover_feed'){
     const result=await raw(cmd,args);
     if(mode==='origin'){
       result.items=['fox/canonical','fixture/cover'].map((fullName,i)=>({...result.items[0],fullName,repoId:i?'1':'42',htmlUrl:'https://github.com/'+fullName}));
       return result;
     }
     if(mode==='truth'){
       result.items=[{...result.items[0],fullName:'fixture/daily-star',repoId:'5',htmlUrl:'https://github.com/fixture/daily-star',mine:false,inInbox:false}];
       return result;
     }
     const n=mode==='list'?12:1;
     result.items=Array.from({length:n},(_,i)=>({...result.items[0],fullName:n===1?'fixture/daily-star':'fixture/paper-'+(i+31),description:'Public text for the project.'}));
     return result;
   }
   if(cmd==='sync_github_stars'&&mode==='layout')return new Promise(resolve=>window.finishSync=resolve);
   const bridge=()=>window.captureIPC(cmd,{...args,fixture:r.fixture,offline:r.offline,broken:r.broken});
   if(cmd==='list_discovery_marks'&&mode==='truth')return bridge();
   if(cmd==='open_reading'){
      if(args.sourceRef.activeOnly)throw Error('无活动引用');
      const doc=await bridge();
      if(!args.sourceRef.descriptionOnly){r.opens++;r.total=doc.segments.length;r.n=doc.originalMarkdown.length;r.slug=doc.headings.map(h=>h.originalSlug)}
      if(!args.sourceRef.descriptionOnly&&mode.startsWith('proof')){
        if(mode==='proof-gap')doc.segments[0].slots[0].startUtf16=0;
        window.readingProof={doc,patches:Object.fromEntries(doc.segments.filter(s=>s.cachedTextBySlot).map(s=>[s.id,s.cachedTextBySlot]))};
      }
      return doc;
   }
   if(cmd==='load_reading_image'){
      const url=await bridge();r.images.push(url);
      const c=document.createElement('canvas');c.width=128;c.height=60;
      const ctx=c.getContext('2d');ctx.fillStyle='#274769';ctx.fillRect(0,0,128,60);ctx.fillStyle='white';ctx.fillText('Preview',20,30);
      return c.toDataURL().split(',')[1];
   }
   if(cmd==='read_segments'){
      r.requests.push(args.request.items.length);
      const result=await bridge();r.sends+=result.sends;
      if(r.hold)await new Promise(resolve=>window.releaseReading=resolve);
      if(window.readingProof)for(const row of result.rows)if(row.textBySlot)window.readingProof.patches[row.id]=row.textBySlot;
      return result.rows;
   }
   if(cmd==='star_reading_project'){
     if(args.repair)r.repairs++;else r.puts++;
     if(!args.confirmed)throw Error('未确认');
     if(!args.repair&&mode==='timeout')throw '收藏结果未确认，请补本机同步核对。';
     if(mode==='repeat'&&(!args.repair||r.repairs===1))return {
       status:'starred_pending_sync',githubStarred:true,githubRepositoryId:'5',
       error:args.repair?'再次同步失败，请稍后重试。':'首次同步失败，请稍后重试。'
     };
     if(!args.repair&&mode==='pending')return {status:'starred_pending_sync',githubStarred:true,githubRepositoryId:'5'};
     if(mode==='reject')return {status:'failed',githubStarred:false,error:'收藏未完成，请重试。'};
     const result=await bridge();
     if(r.hold)await new Promise(resolve=>window.releaseReading=resolve);
     return result;
   }
   if(mode==='origin'&&cmd==='list_library_view'){
     const data=await bridge();
     (r.libraryReads??=[]).push({ids:data.items.map(i=>i.id),tag:args.filters.tag,tags:data.counts?.tags});
     return data;
   }
   if(cmd==='save_trial_record'&&r.delayTrial){
     const saved=await bridge();
     await new Promise(resolve=>{window.releaseTrial=()=>{delete window.releaseTrial;r.delayTrial=false;resolve()}});
     if(!args.request.tags&&args.request.note)r.expectTrialReload=args.request.note;
     return saved;
   }
   if(cmd==='get_library_detail'&&r.expectTrialReload&&args.id==='1:42'){
     const item=await bridge();
     if(item.trial?.note===r.expectTrialReload)r.trialRefreshed=true;
     return item;
   }
   if(['save_trial_record','clear_reading_cache','archive_local_capture','get_local_capture_record','list_local_captures','cancel_reading','set_library_reading','preview_local_capture','save_local_capture'].includes(cmd)||cmd==='get_library_detail'&&args.id.startsWith('1:'))return bridge();
   return raw(cmd,args);
 }
}
