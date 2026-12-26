import { ReactNode } from 'react';
import { Icon } from '@/components/ui/icon';

export function EmptyState(props: { icon: string; title: string; description?: string; action?: ReactNode }) {
  return (
    <div className="m-auto flex flex-col items-center gap-2 px-4 py-10 text-center text-sm text-on-surface-variant">
      <span className="mb-1 grid size-[52px] place-items-center rounded-2xl border border-primary/15 bg-accent/70 text-primary">
        <Icon name={props.icon} size={24} />
      </span>
      <b className="font-medium text-foreground">{props.title}</b>
      {props.description ? <span className="max-w-[320px] leading-relaxed">{props.description}</span> : null}
      {props.action}
    </div>
  );
}
