import { invoke } from '@tauri-apps/api/core';
import { Dialog } from 'radix-ui';
import { useEffect, useState } from 'react';
import { Button } from '@/components/kit';
import type { OriginRef } from '@/hooks/use-capture-draft';
import type { Original } from '@/lib/local-captures';
import { describeInvokeError, getCaptureSource } from '@/lib/api';

async function read(target: OriginRef) {
  if (target.kind === 'local') {
    const r = await invoke<Original>('get_local_capture_record', {id:target.id});
    return [r.title,r.sourceUrl,r.body,r.note,...r.projectUrls];
  }
  const r = await getCaptureSource(target.id);
  return [r.title,r.originalUrl,r.body,r.fetchedExcerpt];
}

export function OriginReader({target,close}: {target:OriginRef;close:()=>void}) {
  const [parts, show] = useState<string[]>();
  useEffect(() => {
    let current = true;
    read(target).then(rows => { if (current) show(rows); })
      .catch(e => { if (current) show([describeInvokeError(e)]); });
    return () => { current = false; };
  }, [target]);
  return <Dialog.Root open onOpenChange={opened => { if (!opened) close(); }}>
    <Dialog.Portal>
      <Dialog.Overlay className="fixed inset-0 z-50 bg-black/25" />
      <Dialog.Content aria-describedby={undefined} className="fixed left-1/2 top-1/2 z-50 flex max-h-[85vh] w-[90vw] max-w-xl -translate-x-1/2 -translate-y-1/2 flex-col gap-3 rounded-lg bg-card p-4 shadow-lg">
        <header className="flex flex-wrap items-center justify-between gap-2 rounded-md border border-primary/40 bg-accent px-3 py-2 text-xs text-accent-foreground">
          <Dialog.Title className="text-base font-bold">{target.kind === 'local' ? '本机收集记录' : '账号收集记录'}</Dialog.Title>
          <Button size="sm" onClick={close}>{target.fromPreview ? '返回收集预览' : '返回收集箱'}</Button>
        </header>
        <div className="min-h-0 space-y-2 overflow-auto whitespace-pre-wrap break-all text-sm">
          {parts ? parts.filter(Boolean).map((part,i) => <p key={i}>{part}</p>) : '正在读取…'}
        </div>
      </Dialog.Content>
    </Dialog.Portal>
  </Dialog.Root>;
}
