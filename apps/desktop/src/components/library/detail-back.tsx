import type { RefObject } from 'react';
import { Button } from '@/components/kit';
import { Icon } from '@/components/ui/icon';

export function DetailBack({ onBack, list }: {
  onBack: () => void;
  list: RefObject<HTMLDivElement | null>;
}) {
  return (
    <Button title="返回列表" className="sticky top-3 z-30 self-start" onClick={() => {
      onBack();
      requestAnimationFrame(() => list.current?.focus({ preventScroll: true }));
    }}>
      <Icon name="arrow_back" size={16} />返回
    </Button>
  );
}
