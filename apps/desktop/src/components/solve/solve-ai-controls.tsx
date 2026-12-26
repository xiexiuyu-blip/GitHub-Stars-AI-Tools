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
  return open ? <Button size="sm" variant="text" className="h-6 px-1 text-xs font-medium text-primary underline underline-offset-[3px] hover:text-primary-container" onClick={open}>{notice.action}</Button> : null;
}

export function SolveAiControls(props: Controls) {
  const notice = props.enabled ? props.notice : null;
  return (
    <div className="flex shrink-0 flex-wrap items-center gap-x-3 gap-y-1 border-b border-muted px-4 py-1.5">
      <span role="status" className="text-xs text-on-surface-variant">
        {props.retained && notice && props.status ? `已有结果：${props.status}。下次查找：` : ''}{notice?.message ?? props.status}
      </span>
      <SolveAiSettingsLink notice={notice} onOpenAi={props.onOpenAi} onOpenOrganize={props.onOpenOrganize} />
      <button type="button" aria-pressed={props.enabled} aria-describedby="solve-ai-cost" onClick={props.onToggle}
        className={props.enabled
          ? notice
            ? 'ml-auto h-7 rounded-full border border-primary/35 bg-surface-container-low px-3 text-xs font-medium text-accent-foreground hover:bg-accent/60'
            : 'ml-auto h-7 rounded-full border border-primary bg-accent px-3 text-xs font-semibold text-accent-foreground hover:bg-primary-fixed-dim/50'
          : 'ml-auto h-7 rounded-full border border-input bg-surface-container-low px-3 text-xs font-medium text-on-surface-variant hover:bg-surface-container hover:text-foreground'}
      >{RERANK_TOGGLE_LABEL(props.enabled)}</button>
      <p id="solve-ai-cost" className="m-0 w-full text-xs leading-5 text-on-surface-variant">{SOLVE_AI_COST}</p>
      {props.preferenceError && <p role="status" className="m-0 w-full text-xs text-error">{props.preferenceError}</p>}
    </div>
  );
}
