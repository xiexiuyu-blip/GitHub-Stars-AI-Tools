import { Button } from '@/components/kit';
import type { SolveAiNotice } from '@/lib/solve-ai';
import { RERANK_TOGGLE_LABEL, SOLVE_AI_COST } from '@/lib/solve-view';

type Controls = {
  enabled: boolean; notice: SolveAiNotice | null; status: string | null; retained?: boolean; preferenceError: string | null;
  onToggle: () => void; onOpenAi?: () => void; onOpenOrganize?: () => void;
};

export function SolveAiSettingsLink({ notice, onOpenAi, onOpenOrganize }: Pick<Controls, 'notice' | 'onOpenAi' | 'onOpenOrganize'>) {
  if (!notice) return null;
  const open = notice.tab === 'ai' ? onOpenAi : onOpenOrganize;
  return open ? <Button size="sm" variant="text" onClick={open}>{notice.action}</Button> : null;
}

export function SolveAiControls(props: Controls) {
  const notice = props.enabled ? props.notice : null;
  return (
    <div className="flex shrink-0 flex-wrap items-center gap-x-3 gap-y-1 border-b border-muted px-4 py-1.5">
      <span role="status" className="text-xs text-on-surface-variant">
        {props.retained && notice && props.status ? `已有结果：${props.status}。下次查找：` : ''}{notice?.message ?? props.status}
      </span>
      <SolveAiSettingsLink notice={notice} onOpenAi={props.onOpenAi} onOpenOrganize={props.onOpenOrganize} />
      <Button variant="text" size="sm" aria-pressed={props.enabled} aria-describedby="solve-ai-cost" onClick={props.onToggle}>
        {RERANK_TOGGLE_LABEL(props.enabled)}
      </Button>
      <p id="solve-ai-cost" className="m-0 w-full text-xs leading-5 text-on-surface-variant">{SOLVE_AI_COST}</p>
      {props.preferenceError && <p role="status" className="m-0 w-full text-xs text-error">{props.preferenceError}</p>}
    </div>
  );
}
