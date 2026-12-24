import { useCallback, useEffect, useRef, useState } from 'react';
import { inspectSolveAi, type SolveAiNotice } from '@/lib/solve-ai';

export function useSolveAiAccess(configured: boolean) {
  const [notice, setNotice] = useState<SolveAiNotice | null>(null);
  const sequence = useRef(0);
  const resetAccess = useCallback(() => {
    sequence.current++;
    setNotice(null);
  }, []);
  const checkAccess = useCallback((current: () => boolean, run?: () => void | Promise<void>) => {
    const ticket = ++sequence.current;
    return inspectSolveAi(configured, () => ticket === sequence.current && current(), setNotice, run);
  }, [configured]);
  useEffect(() => () => { sequence.current++; }, [configured]);
  return { notice, resetAccess, checkAccess };
}
