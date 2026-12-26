import {beforeEach,expect,it,vi} from 'vitest';
import {invoke} from '@tauri-apps/api/core';
import {saveDiscovery} from './local-captures';

vi.mock('@tauri-apps/api/core',()=>({invoke:vi.fn()}));
const send=vi.mocked(invoke);
const target={id:'target-1',label:'owner/project',kind:'项目'};
const receipt={id:'source-1',archived:true,duplicate:true};
beforeEach(()=>send.mockReset());

it('预览和保存传递同一个公开仓库身份，按单个预览目标提交并保留原始归档回执',async()=>{
  send.mockResolvedValueOnce([{...target,repositoryId:'1:42'}]).mockResolvedValueOnce(receipt);
  expect((await saveDiscovery(target.label,'','42')).receipt).toEqual(receipt);
  expect(send).toHaveBeenCalledTimes(2);
  const source={githubRepositoryId:'42',title:target.label,channel:'发现',body:'https://github.com/owner/project'};
  expect(send).toHaveBeenNthCalledWith(1,'preview_local_capture',{request:expect.objectContaining({...source,selected:[]})});
  expect(send).toHaveBeenNthCalledWith(2,'save_local_capture',{request:expect.objectContaining({...source,selected:[target.id],requestId:'discover-'+target.id})});
});

it('不猜测未提供的身份，收集结果缺字段不能报成功',async()=>{
  send.mockResolvedValueOnce([target]).mockResolvedValueOnce({id:'source-1'});
  await expect(saveDiscovery(target.label,'')).rejects.toThrow('未能确认收集结果');
  for(const [,args] of send.mock.calls)expect(args).not.toHaveProperty('request.githubRepositoryId');
});

it('身份格式不合法、名称或仓库 ID 不符都不能进入保存或收藏',async()=>{
  for(const key of ['0','1:42','42a','-1',' 2']){
    await expect(saveDiscovery(target.label,'',key)).rejects.toThrow('核对项目身份');
  }
  expect(send).not.toHaveBeenCalled();
  for(const item of [{...target,repositoryId:'1:43'},{...target,kind:'Skill'},{...target,label:'other/project'}]){
    send.mockResolvedValueOnce([item]);
    await expect(saveDiscovery(target.label,'','42')).rejects.toThrow();
  }
  expect(send.mock.calls.map(([name])=>name)).toEqual(Array(3).fill('preview_local_capture'));
});
