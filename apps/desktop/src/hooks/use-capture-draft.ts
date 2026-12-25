import { useRef, useState } from 'react';
import { hasLocalInput, emptyDraft, type LocalDraft } from '@/lib/local-captures';
import { describeInvokeError } from '@/lib/api';

export type OriginRef = { id:string; kind:"local"|"inbox"; fromPreview?:boolean };

// 跨页保留请求对应的草稿版本，旧回执只处理它自己的版本。
export function useCaptureDraft() {
  const [origin,inspect] = useState<OriginRef>();
  const [draft,setDraft] = useState(emptyDraft);
  const current = useRef(draft);
  const pending = useRef(new Set<string>());
  const [failed,setFailed] = useState<LocalDraft[]>([]);
  const [error,setError] = useState('');
  const [revision,refresh] = useState(0);

  function change(next:LocalDraft) {
    current.current = next;
    setDraft(next);
    setError('');
  }
  const [focusRequest,focus]=useState(0);
  function paste(body?:string){
    if(body && body !== draft.body){
      if(hasLocalInput(draft)||draft.title||draft.note) setFailed(old=>[...old,draft]);
      const first=body.trimStart().split('\n',1)[0].trim();
      change({...emptyDraft(),body,sourceUrl:/^https:\/\/(?:www\.)?(?:x|twitter)\.com\/[a-z0-9_]+\/status\/[0-9]+(?:\?.*)?$/i.test(first)?first:''});
    }
    inspect(undefined);
    focus(n=>n+1);
  }
  function begin() {
    if (pending.current.has(draft.requestId) || current.current !== draft) return false;
    pending.current.add(draft.requestId);
    return true;
  }
  function complete() {
    pending.current.delete(draft.requestId);
    refresh(n=>n+1);
    if (current.current !== draft) return false;
    change(emptyDraft());
    return true;
  }
  function fail(reason:unknown) {
    pending.current.delete(draft.requestId);
    if (current.current === draft) setError(describeInvokeError(reason));
    else setFailed(previous=>[...previous,draft]);
  }
  function recover() {
    if (!failed.length || current.current !== draft) return;
    change(failed[0]);
    setFailed(previous=>previous.slice(1));
  }
  return {focusRequest,paste,origin,inspect,draft,change,begin,complete,fail,error,revision,recover,recoverable:failed.length};
}
export type CaptureEditor = ReturnType<typeof useCaptureDraft>;
