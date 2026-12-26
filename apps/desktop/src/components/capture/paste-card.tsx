import { Card } from '@/components/kit';
import { CAPTURE_SOURCES, type CaptureSource } from '@/lib/capture-view';
import { cn } from '@/lib/utils';

export function PasteCard(props: {
  text: string;
  source: CaptureSource | '发现';
  note: string;
  disabled?: boolean;
  compact?: boolean;
  onText: (value: string) => void;
  onSource: (value: CaptureSource) => void;
  onNote: (value: string) => void;
}) {
  const hasText = Boolean(props.text.trim());
  return (
    <Card className={cn('flex flex-col gap-2.5 p-3',
      props.compact && 'max-[900px]:grid max-[900px]:grid-cols-[minmax(0,1fr)_minmax(0,1fr)] max-[900px]:gap-2 max-[900px]:p-2')}>
      <textarea
        aria-label="粘贴内容"
        rows={props.compact ? 2 : 3}
        className={cn('min-h-[56px] max-h-[220px] w-full resize-none overflow-y-auto rounded-lg border border-input bg-card px-3 py-2 text-sm leading-relaxed text-foreground placeholder:text-on-surface-variant transition-colors focus-visible:border-primary disabled:opacity-60',
          props.compact && 'max-[900px]:h-[60px] max-[900px]:min-h-[60px]')}
        disabled={props.disabled}
        placeholder="粘贴一段聊天记录或帖子"
        value={props.text}
        onChange={(event) => props.onText(event.target.value)}
      />
      <div className={cn('flex flex-wrap items-center gap-2',
        props.compact && 'max-[900px]:content-center max-[900px]:gap-1')}>
        <span className="text-xs text-on-surface-variant">来源</span>
        <select
          aria-label="来源"
          className="h-8 rounded-md border border-input bg-card px-2.5 text-sm text-foreground outline-none focus-visible:border-primary disabled:opacity-60"
          disabled={props.disabled}
          value={props.source}
          onChange={(event) => {
            const value = event.target.value;
            if ((CAPTURE_SOURCES as readonly string[]).includes(value)) {
              props.onSource(value as CaptureSource);
            }
          }}
        >
          {props.source === '发现' && <option>发现</option>}
          {CAPTURE_SOURCES.map((option) => (
            <option key={option} value={option}>{option}</option>
          ))}
        </select>
        <input
          aria-label="备注"
          className="h-8 min-w-[140px] flex-1 max-w-[280px] rounded-md border border-input bg-card px-2.5 text-sm text-foreground placeholder:text-on-surface-variant disabled:opacity-60"
          disabled={props.disabled}
          placeholder="备注，比如：某某群 10 月 3 日"
          value={props.note}
          onChange={(event) => props.onNote(event.target.value)}
        />
        <span className={cn('ml-auto inline-flex h-7 items-center rounded-md px-2.5 text-xs whitespace-nowrap',
          hasText ? 'bg-accent text-accent-foreground font-medium' : 'bg-muted text-on-surface-variant')}>
          {hasText ? '已输入 · 下方识别预览' : '粘贴后识别项目'}
        </span>
      </div>
    </Card>
  );
}
