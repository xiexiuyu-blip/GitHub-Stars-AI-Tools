import { invoke } from '@tauri-apps/api/core';
import { Dialog } from 'radix-ui';
import { useEffect, useState } from 'react';
import { Button, Tag, useToast } from '@/components/kit';
import { ToastDock } from '@/components/kit/toast';
import { Icon } from '@/components/ui/icon';
import type { OriginRef } from '@/hooks/use-capture-draft';
import type { Original } from '@/lib/local-captures';
import { canOpenUrl } from '@/lib/capture-view';
import { describeInvokeError, getCaptureSource } from '@/lib/api';

type OriginContent = { title: string; url: string; body: string; note: string; extra: string[] };

async function read(target: OriginRef): Promise<OriginContent> {
  if (target.kind === 'local') {
    const r = await invoke<Original>('get_local_capture_record', { id: target.id });
    return {
      title: r.title || '',
      url: r.sourceUrl || '',
      body: r.body || '',
      note: r.note || '',
      extra: r.projectUrls ?? [],
    };
  }
  const r = await getCaptureSource(target.id);
  return {
    title: r.title || '',
    url: r.originalUrl || '',
    body: r.body || '',
    note: r.fetchedExcerpt || '',
    extra: [],
  };
}

export function OriginReader({ target, close }: { target: OriginRef; close: () => void }) {
  const toast = useToast();
  const [content, setContent] = useState<OriginContent | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [attempt, setAttempt] = useState(0);

  useEffect(() => {
    let current = true;
    setError(null);
    setContent(null);
    read(target)
      .then((data) => { if (current) setContent(data); })
      .catch((e) => { if (current) setError(describeInvokeError(e)); });
    return () => { current = false; };
  }, [target, attempt]);

  async function copyLink(url: string) {
    try {
      await navigator.clipboard.writeText(url);
      toast.show({ title: '已复制链接' });
    } catch {
      toast.show({ tone: 'error', title: '复制失败，请手动复制' });
    }
  }

  return (
    <Dialog.Root open onOpenChange={(opened) => { if (!opened) close(); }}>
      <Dialog.Portal>
        <Dialog.Overlay className="fixed inset-0 z-50 bg-black/35" />
        <Dialog.Content aria-describedby={undefined} className="fixed top-1/2 left-1/2 z-50 flex max-h-[85vh] w-[min(92vw,38rem)] -translate-x-1/2 -translate-y-1/2 flex-col overflow-hidden rounded-xl border border-border bg-card shadow-xl">
          <ToastDock position="dialog" />
          <header className="flex shrink-0 flex-wrap items-center gap-2 border-b border-border bg-surface-container-low px-4 py-3">
            <Tag tone={target.kind === 'local' ? 'gray' : 'blue'}>{target.kind === 'local' ? '本机' : '账号'}</Tag>
            <Dialog.Title className="min-w-0 flex-1 truncate text-[15px] font-semibold text-foreground">
              {target.kind === 'local' ? '本机收集记录' : '账号收集记录'}
            </Dialog.Title>
            <Button size="sm" onClick={close}>{target.fromPreview ? '返回收集预览' : '返回收集箱'}</Button>
          </header>
          <div className="min-h-0 flex-1 space-y-3 overflow-y-auto p-4 text-sm">
            {error ? (
              <div role="alert" className="flex flex-col items-start gap-2 rounded-lg border border-error/25 bg-error/10 p-3 text-error">
                <p className="m-0 break-words">{error}</p>
                <Button size="sm" onClick={() => setAttempt((n) => n + 1)}>重试</Button>
              </div>
            ) : !content ? (
              <p className="m-0 py-6 text-center text-on-surface-variant">正在读取…</p>
            ) : (
              <>
                {content.title ? (
                  <h3 className="m-0 text-sm font-semibold break-words text-foreground">{content.title}</h3>
                ) : null}
                {content.url ? (
                  <div className="flex flex-wrap items-center gap-2 text-xs">
                    {canOpenUrl(content.url) ? (
                      <a href={content.url} target="_blank" rel="noopener noreferrer" className="inline-flex min-w-0 max-w-full items-center gap-1 break-words text-primary hover:underline">
                        <span className="break-words">{content.url}</span>
                        <Icon name="open_in_new" size={13} className="shrink-0" />
                      </a>
                    ) : (
                      <span className="break-words text-on-surface-variant">{content.url}</span>
                    )}
                    <Button size="sm" variant="text" className="h-7 px-2 text-xs" onClick={() => copyLink(content.url)}>复制链接</Button>
                  </div>
                ) : null}
                {content.body ? (
                  <div className="max-h-[46vh] overflow-y-auto rounded-lg bg-surface-container-low p-3.5 leading-relaxed break-words whitespace-pre-wrap text-foreground">
                    {content.body}
                  </div>
                ) : null}
                {content.note ? (
                  <p className="m-0 rounded-lg border border-border bg-card px-3 py-2 leading-relaxed break-words whitespace-pre-wrap text-on-surface-variant">
                    {content.note}
                  </p>
                ) : null}
                {content.extra.length > 0 ? (
                  <div className="space-y-1">
                    <div className="text-xs font-medium text-on-surface-variant">涉及项目地址</div>
                    <ul className="m-0 list-none space-y-1 p-0 text-xs">
                      {content.extra.map((url) => (
                        <li key={url} className="break-words text-primary">{url}</li>
                      ))}
                    </ul>
                  </div>
                ) : null}
              </>
            )}
          </div>
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
