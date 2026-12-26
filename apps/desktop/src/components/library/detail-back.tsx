import type { RefObject } from 'react';
import { Button } from '@/components/kit';
import { Icon } from '@/components/ui/icon';

export function DetailBack({ onBack, list, title }: {
  onBack: () => void;
  list: RefObject<HTMLDivElement | null>;
  title?: string;
}) {
  return (
    <div className="sticky top-0 z-30 flex h-11 shrink-0 items-center gap-2 border-b border-border bg-card px-3">
      <Button variant="text" size="sm" className="min-h-8 shrink-0 px-2" title="返回列表" onClick={() => {
        onBack();
        requestAnimationFrame(() => list.current?.focus({ preventScroll: true }));
      }}>
        <Icon name="arrow_back" size={16} />返回
      </Button>
      {title ? <span className="min-w-0 flex-1 truncate text-sm font-medium text-foreground">{title}</span> : null}
    </div>
  );
}
