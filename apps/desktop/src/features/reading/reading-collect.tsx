import {useState} from 'react';
import {describeInvokeError} from '@/lib/api';
import {Button} from '@/components/kit';
import {archiveLocal,saveDiscovery,type CaptureReceipt} from '@/lib/local-captures';
import type {ReadingDocument} from './types';

type Props={doc:ReadingDocument;onOpen?:(id:string)=>void};
export function ReadingCollect({doc,onOpen}:Props){
  const [receipt,setReceipt]=useState<CaptureReceipt>();
  const [busy,wait]=useState(false);
  const [error,warn]=useState('');
  async function collect(){
    if(busy)return;
    wait(true);warn('');
    try{
      if(receipt?.archived){
        await archiveLocal(receipt.id,false);
        setReceipt({...receipt,archived:false,duplicate:false});
      }else{
        const saved=await saveDiscovery(doc.fullName,'https://github.com/'+doc.fullName,doc.repoId);
        setReceipt(saved.receipt);
        if(saved.receipt.archived)return;
      }
      window.dispatchEvent(new Event('discovery-marks'));
    }catch(reason){
      const action=receipt?.archived?'恢复失败':'没能放进收集箱';
      warn(action+'。'+describeInvokeError(reason));
    }
    finally{wait(false)}
  }
  return <>
    {receipt?.archived?<>
      <span role="status">这条本机资料已归档</span>
      <Button size="sm" disabled={busy} onClick={collect}>恢复本机条目</Button>
    </>:receipt?<>
      <Button size="sm" disabled>{receipt.duplicate?'已在本机收集箱':'已放进收集箱'}</Button>
      {onOpen&&<Button size="sm" variant="text" onClick={()=>onOpen(receipt.id)}>去看看</Button>}
    </>:<Button size="sm" disabled={busy} onClick={collect}>先放进收集箱</Button>}
    {error&&<span role="alert" className="text-error">{error}</span>}
  </>;
}
