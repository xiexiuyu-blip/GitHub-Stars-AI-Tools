import { useState } from 'react';
import { createSolveDraftStore } from '@/lib/solve-draft';

function emptySession(revision: number) {
  return { revision, drafts: createSolveDraftStore(), question: '' };
}

/** 草稿和待带入的问题随同一次连接存活。换号后旧页面的回调只能碰到自己的草稿。 */
export function useSolveSession() {
  const [session, setSession] = useState(() => emptySession(0));

  function reset() {
    setSession((current) => emptySession(current.revision + 1));
  }

  function setQuestion(question: string) {
    setSession((current) => current.revision === session.revision ? { ...current, question } : current);
  }

  return { ...session, setQuestion, reset };
}
