import { accountChoices, selection, type OpenExisting } from '@/components/capture/selection';
import { hasLocalInput, useLocalPreview, LOCAL_HELP, useLocalList, type LocalDraft } from '@/lib/local-captures';
import type { CaptureEditor } from '@/hooks/use-capture-draft';
import { LocalHistory } from '@/components/capture/local-history';
import { LocalCapture } from '@/components/capture/local';
import { useInboxWindow } from '@/hooks/use-inbox-window';
import type { InboxStatusSession } from '@/lib/inbox-status-session';
import { lazy, Suspense, useEffect, useRef, useState } from 'react';
import type { CapturePreview, InboxItem } from '@/lib/contracts';
import {
  commitCaptureBatch,
  describeInvokeError,
  fetchInboxPending,
  isMissingCommandError,
  previewCapture,
  saveCaptureSource,
  setInboxNote,
} from '@/lib/api';
import {
  buildSourceContext,
  canCommit,
  type CaptureSource,
  describeCommit,
  detectSourceXPost,
  inboxHeading,
  mentionSummary,
  mentionText,
  type InboxFilter,
  isTooLong,
  noteError,
  previewDecision,
} from '@/lib/capture-view';
import { PageHeader, useToast } from '@/components/kit';
import { OriginReader } from '@/components/capture/origin-reader';
import { InboxCard, PasteCard, PreviewCard } from '@/components/capture';

const PREVIEW_DELAY_MS = 300;

const CaptureSourceDialog = lazy(() =>
  import('@/components/capture/source-dialog').then((module) => ({ default: module.CaptureSourceDialog })),
);
const SOURCE_PLATFORMS: Record<CaptureSource, string> = {
  微信群: 'wechat',
  X: 'x',
  论坛: 'forum',
  其他: 'other',
};

function matchesAddress(value: string, url: string): boolean {
  return value === url || value === url.replace(/^https:\/\//i, '');
}

export function CapturePage({ editor, viewingLibrary, onPreviewRepository, session, accountLogin, onOpenRepository }: {
  editor: CaptureEditor;
  viewingLibrary?:boolean;
  onPreviewRepository?:(id:string)=>void;
  session: InboxStatusSession;
  accountLogin?: string;
  onOpenRepository?: (repositoryId: string, itemId?: string) => void;
}) {
  const toast = useToast();
  const {draft:local,change:changeLocal}=editor;
  const localPreview = useLocalPreview(local,hasLocalInput(local));
  const openExisting:OpenExisting = row => {
    if (row.libraryId && session.accountId && onPreviewRepository) onPreviewRepository(row.libraryId);
    else if (row.localId) editor.inspect({kind:'local',id:row.localId,fromPreview:true});
    else if (row.inboxId) editor.inspect({kind:'inbox',id:row.inboxId,fromPreview:true});
  };
  const list = useLocalList(editor.revision);
  const {body:text, note} = local;
  const source = local.channel === '发现' ? '其他' : local.channel as CaptureSource;
  const update = (fields:Partial<LocalDraft>) => changeLocal({...local,...fields,requestId:crypto.randomUUID()});
  const [preview, setPreview] = useState<CapturePreview | null>(null);
  const [previewFor, setPreviewFor] = useState('');
  const [previewPhase, setPreviewPhase] = useState<'idle' | 'loading' | 'error' | 'too-long'>('idle');
  const [previewError, setPreviewError] = useState<string | null>(null);
  const [previewRetry, setPreviewRetry] = useState(0);
  const [submitting, setSubmitting] = useState(false);
  const [editingId, setEditingId] = useState<string | null>(null);
  const [draft, setDraft] = useState('');
  const [noteMessage, setNoteMessage] = useState<string | null>(null);
  const [savingNote, setSavingNote] = useState(false);
  const [fetching, setFetching] = useState(false);
  const [collectingId, setCollectingId] = useState<string | null>(null);
  const [openSource, setOpenSource] = useState<{ id: string; editOnOpen: boolean; trigger?: HTMLElement } | null>(null);

  const previewGen = useRef(0);
  const submittingRef = useRef(false);
  const savingNoteRef = useRef(false);
  const fetchingRef = useRef(false);
  const mountedRef = useRef(true);
  const runFetchRef = useRef<(id?: string) => Promise<void>>(async () => {});
  const viewportRef = useRef<HTMLElement>(null);

  const {
    filter, setFilter, inbox, inboxPhase, inboxError, setInbox, setReloadKey,
    loadingMore, busyId, loadMore, archive, refreshSilently, retryRead,
    receipts, performRepository, openRepository, repositoryReadError, retryRepositoryRead,
  } = useInboxWindow(runFetchRef, session, viewportRef, onOpenRepository);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);

  useEffect(() => {
    if (!session.accountId || local.sourceId) return;
    const decision = previewDecision(text);
    const gen = ++previewGen.current;
    if (decision === 'too-long') {
      setPreviewPhase('too-long');
      setPreview(null);
      setPreviewFor('');
      setPreviewError(null);
      return;
    }
    if (decision === 'skip') {
      setPreviewPhase('idle');
      setPreview(null);
      setPreviewFor('');
      setPreviewError(null);
      return;
    }

    setPreviewPhase('loading');
    setPreview(null);
    setPreviewFor('');
    setPreviewError(null);
    let active = true;
    const timer = window.setTimeout(() => {
      previewCapture(text)
        .then((result) => {
          if (!active || gen !== previewGen.current) return;
          setPreview(result);
          setPreviewFor(text);
          setPreviewError(null);
          setPreviewPhase('idle');
        })
        .catch((reason: unknown) => {
          if (!active || gen !== previewGen.current) return;
          setPreview(null);
          setPreviewFor('');
          setPreviewError(describeInvokeError(reason));
          setPreviewPhase('error');
        });
    }, PREVIEW_DELAY_MS);
    return () => {
      active = false;
      window.clearTimeout(timer);
    };
  }, [text, previewRetry, session, local.sourceId]);

  /** 让后台联网读还没读过的链接。一次最多 20 条，还有剩的就再来一轮（最多 5 轮）。带 id 只读这一条（读不到的重试）。 */
  async function runFetch(id?: string) {
    if (fetchingRef.current) return;
    fetchingRef.current = true;
    setFetching(true);
    try {
      for (let round = 0; round < 5; round += 1) {
        const summary = await fetchInboxPending(id);
        await refreshSilently();
        if (id || summary.remaining <= 0 || summary.done + summary.failed + summary.skipped === 0) break;
      }
    } catch (reason: unknown) {
      if (!isMissingCommandError(reason) && mountedRef.current) toast.show({ title: describeInvokeError(reason) });
    } finally {
      fetchingRef.current = false;
      if (mountedRef.current) setFetching(false);
    }
  }
  runFetchRef.current = runFetch;

  /** 把文章里提到、还没收藏也没在收集箱里的 GitHub 项目放进收集箱。 */
  async function collectRepos(item: InboxItem) {
    const summary = mentionSummary(item.githubRepos);
    if (!summary || summary.fresh === 0 || collectingId) return;
    setCollectingId(item.id);
    try {
      const context = `来自文章：${inboxHeading(item.title, item.normalizedUrl)}`.slice(0, 190);
      const result = await commitCaptureBatch(mentionText(summary), context);
      toast.show({ title: describeCommit(result) });
      await refreshSilently();
    } catch (reason: unknown) {
      toast.show({ title: describeInvokeError(reason) });
    } finally {
      if (mountedRef.current) setCollectingId(null);
    }
  }

  const matchedPreview = preview && previewFor === text ? preview : null;

  const sourceText = text.trimStart();
  const matchedPost = detectSourceXPost(text, matchedPreview?.rows ?? []);
  const post = local.manualSource ? (local.sourceUrl ? {url:local.sourceUrl} : undefined) : matchedPost?.post;
  const choices=accountChoices(matchedPreview?.rows ?? []).filter(r=>r.normalizedUrl !== post?.url || matchedPreview?.rows.length===1);
  const modern=choices.some(r=>r.matchState);
  if(local.manualSource && modern){
    for(const row of choices){
      const target=localPreview.rows.find(t=>t.url===row.normalizedUrl);
      if(target) Object.assign(row, {matchState:target.matchState,identityKey:target.identityKey,
        libraryId:target.libraryId,inboxId:target.inboxId,localId:target.localId});
    }
  }
  const {selected, stamps}=selection(choices,local.accountPick);
  const commitReady=Boolean(matchedPreview && (modern ? selected.length : canCommit(matchedPreview)) && !isTooLong(text) &&
    !(local.manualSource && (localPreview.failed || localPreview.loading)));
  const singleAddress = matchedPreview?.rows.length === 1 && matchesAddress(text.trim(), matchedPreview.rows[0].url);
  const previewSettled = Boolean(matchedPreview || previewPhase === 'error' || previewDecision(text) === 'skip');
  const canSaveSource = Boolean(text.trim() && !isTooLong(text) && previewSettled && !singleAddress);

  async function commit(mode: 'links' | 'source') {
    if (submittingRef.current) return;
    if (mode === 'links' ? !commitReady : !canSaveSource) return;
    const platform = matchedPost ? 'X' : source;
    const context = buildSourceContext(platform, note);
    if (!editor.begin()) return;
    submittingRef.current = true;
    setSubmitting(true);
    try {
      if (modern || mode === 'source' || (post && singleAddress)) {
        const body = post && matchedPost?.stripFirstLine
          ? sourceText.slice(sourceText.indexOf('\n') + 1)
          : text;
        const result = await saveCaptureSource({
          idempotencyKey: local.requestId,
          text: mode === 'source' ? body : modern ? text : '',
          selection:modern && session.accountId ? {accountId:session.accountId, stamps,linksOnly:mode==='links'} : undefined,
          sourceUrl: post?.url,
          sourcePlatform: SOURCE_PLATFORMS[platform],
          sourceContext: context,
        });
        if (!editor.complete() || !mountedRef.current) return;
        if(result.report){
          const {added,appended}=result.report;
          toast.show({title:[added && '新收 '+added+' 条',appended && '已为 '+appended+' 个已有条目补充推荐出处'].filter(Boolean).join('，') || '已保存正文'});
        }
        if (mode === 'source') {
          setOpenSource({ id: result.sourceId, editOnOpen: false });
        } else if (!modern) {
          toast.show({ title: result.created ? '已把帖子放进收集箱。' : '这篇帖子已在收集箱。' });
        }
      } else {
        const result = await commitCaptureBatch(text, context);
        if (!editor.complete() || !mountedRef.current) return;
        toast.show({ title: describeCommit(result) });
      }
      setPreview(null);
      setPreviewFor('');
      setPreviewPhase('idle');
      setPreviewError(null);
      setEditingId(null);
      setDraft('');
      setNoteMessage(null);
      setFilter('pending');
      setReloadKey((key) => key + 1);
    } catch (reason: unknown) {
      editor.fail(reason);
    } finally {
      submittingRef.current = false;
      setSubmitting(false);
    }
  }

  function chooseFilter(next: InboxFilter) {
    setEditingId(null);
    setDraft('');
    setNoteMessage(null);
    setFilter(next);
  }

  function startNote(item: InboxItem) {
    setEditingId(item.id);
    setDraft(item.userNote);
    setNoteMessage(noteError(item.userNote));
  }

  function changeDraft(value: string) {
    setDraft(value);
    setNoteMessage(noteError(value));
  }

  function cancelNote() {
    setEditingId(null);
    setDraft('');
    setNoteMessage(null);
  }

  async function saveNote() {
    if (!editingId || savingNoteRef.current) return;
    const message = noteError(draft);
    if (message) {
      setNoteMessage(message);
      return;
    }
    const id = editingId;
    const saved = draft.trim();
    savingNoteRef.current = true;
    setSavingNote(true);
    try {
      await setInboxNote(id, saved);
      setInbox((current) => {
        if (!current) return current;
        return {
          ...current,
          items: current.items.map((item) => (item.id === id ? { ...item, userNote: saved } : item)),
        };
      });
      setEditingId(null);
      setDraft('');
      setNoteMessage(null);
    } catch (reason: unknown) {
      toast.show({ title: describeInvokeError(reason) });
    } finally {
      savingNoteRef.current = false;
      setSavingNote(false);
    }
  }

  const compact = !text.trim() && !matchedPreview && previewPhase === 'idle' && !previewError;
  return (
    <section ref={viewportRef} className="flex h-full min-h-0 flex-col gap-3 overflow-auto px-5 pt-4 pb-5">
      <PageHeader
        title="收集"
        subtitle={local.sourceId ? undefined : session.accountId ? "默认保存在本机。也可以单独选择下方的账号收集箱。" : LOCAL_HELP}
      />
      <LocalCapture preview={localPreview} open={openExisting} editor={editor} busy={submitting} setBusy={setSubmitting}
        onSaved={() => list.origins()}>
        <PasteCard
          compact={compact}
          text={text}
          source={local.channel === '发现' ? '发现' : source}
          note={note}
          disabled={submitting}
          onText={body=>{
            const first=body.trimStart().split('\n',1)[0].trim();
            const isPost=/^https:\/\/(?:www\.)?(?:x|twitter)\.com\/[a-z0-9_]+\/status\/[0-9]+(?:\?.*)?$/i.test(first);
            update({body,selected:[],manualPick:false,accountPick:undefined,sourceUrl:local.sourceId||local.manualSource?local.sourceUrl:isPost?first:''});
          }}
          onSource={channel=>update({channel})}
          onNote={note=>update({note})}
        />
      </LocalCapture>
      {session.accountId && !local.sourceId && !compact && <div aria-label="内容预览" className="shrink-0">
        <p className="mb-1 text-xs text-on-surface-variant">存入账号收集箱 · 在本机识别链接。存入后，部分链接会联网读取标题和摘要。</p>
        <PreviewCard choices={choices} open={openExisting} picked={selected} set={accountPick=>update({accountPick})}
          phase={previewPhase}
          error={previewError}
          preview={matchedPreview}
          canCommit={commitReady}
          submitting={submitting}
          onCommit={() => { void commit('links'); }}
          onSaveSource={canSaveSource ? () => { void commit('source'); } : undefined}
          onRetry={() => setPreviewRetry((value) => value + 1)}
        />
      </div>}
      {editor.origin && <OriginReader key={editor.origin.kind+editor.origin.id} target={editor.origin} close={() => editor.inspect(undefined)} />}
      <LocalHistory onOpenRepository={onOpenRepository} editor={editor} list={list} busy={submitting} setBusy={setSubmitting}
        account={session.accountId} refreshAccount={() => void refreshSilently()}
        onEdit={() => { if (viewportRef.current) viewportRef.current.scrollTop=0; }} />
      {session.accountId && <InboxCard
        accountLogin={session.accountId ? accountLogin?.trim() : undefined}
        receipts={receipts}
        writes={session.writes}
        onRepositoryAction={performRepository}
        onOpenRepository={onOpenRepository && openRepository}
        repositoryReadError={repositoryReadError}
        onRefreshRepository={retryRepositoryRead}
        filter={filter}
        page={inbox}
        phase={inboxPhase}
        error={inboxError}
        loadingMore={loadingMore}
        busyId={busyId}
        editingId={editingId}
        draft={draft}
        noteMessage={noteMessage}
        savingNote={savingNote}
        fetching={fetching}
        collectingId={collectingId}
        onCollectRepos={(item) => { void collectRepos(item); }}
        onFilter={chooseFilter}
        onLoadMore={() => { void loadMore(); }}
        onRetry={() => { void retryRead(); }}
        onStartNote={startNote}
        onDraft={changeDraft}
        onSaveNote={() => { void saveNote(); }}
        onCancelNote={cancelNote}
        onArchive={(item) => { void archive(item, () => { if (editingId === item.id) cancelNote(); }); }}
        onRetryFetch={(item) => { void runFetch(item.id); }}
        onOpenSource={(id, editOnOpen, trigger) => setOpenSource({ id, editOnOpen, trigger })}
      />}
      {openSource ? (
        <Suspense fallback={null}>
          <CaptureSourceDialog
            viewingLibrary={viewingLibrary} openExisting={openExisting}
            key={openSource.id}
            id={openSource.id}
            editOnOpen={openSource.editOnOpen}
            trigger={openSource.trigger}
            onClose={() => setOpenSource(null)}
            onChanged={(created) => {
              void refreshSilently();
              if (created > 0) void runFetchRef.current();
            }}
          />
        </Suspense>
      ) : null}
    </section>
  );
}
