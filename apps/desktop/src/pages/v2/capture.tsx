import { postId, sameAddress, sourceBody, suggestedSource } from '@/lib/capture-origin';
import { accountChoices, selection, type OpenExisting } from '@/components/capture/selection';
import { hasLocalInput, useLocalPreview, LOCAL_HELP, useLocalList, type LocalDraft } from '@/lib/local-captures';
import type { CaptureEditor } from '@/hooks/use-capture-draft';
import { LocalHistory } from '@/components/capture/local-history';
import { LocalCapture } from '@/components/capture/local';
import { useInboxWindow } from '@/hooks/use-inbox-window';
import type { InboxStatusSession } from '@/lib/inbox-status-session';
import { lazy, Suspense, useEffect, useLayoutEffect, useRef, useState } from 'react';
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
import { Button, Card, useToast } from '@/components/kit';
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
  const localPreview = useLocalPreview(local,hasLocalInput(local) && !local.examplePending);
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
  const [localTab, setLocalTab] = useState(false);
  const [archivedScope, setArchivedScope] = useState<'account' | 'local'>('account');
  const userPickedTabRef = useRef(false);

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
    if (!session.accountId || local.sourceId || local.examplePending) return;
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
  }, [text, previewRetry, session, local.sourceId, local.examplePending]);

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
      if (!isMissingCommandError(reason) && mountedRef.current) toast.show({ tone: 'error', title: describeInvokeError(reason) });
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
      toast.show({ title: describeCommit(result), tone: !result.linksFound || result.blocked ? 'warning' : result.created ? 'success' : 'info' });
      await refreshSilently();
    } catch (reason: unknown) {
      toast.show({ tone: 'error', title: describeInvokeError(reason) });
    } finally {
      if (mountedRef.current) setCollectingId(null);
    }
  }

  const matchedPreview = preview && previewFor === text ? preview : null;

  const rows = matchedPreview?.rows ?? [];
  const automatic = detectSourceXPost(text, rows)?.post.url ?? local.sourceUrl;
  const url = (local.manualSource ? local.sourceUrl : automatic).trim();
  const singleAddress = rows.length === 1 && matchesAddress(text.trim(), rows[0].url);
  const modern = rows.some(r=>r.matchState);
  const manualPending = local.manualSource && modern && (localPreview.failed || localPreview.loading);
  // 手填和清空都以本次原帖字段参与的本机核对为准，不能沿用自动识别时的签名。
  const verified = new Map(localPreview.rows.map(t=>[t.url,t]));
  const choices = accountChoices(rows).flatMap((row,index)=>{
    if (!singleAddress && url && (sameAddress(row.key,url) || sameAddress(rows[index].url,url))) return [];
    if (!local.manualSource || !modern || row.matchState === 'blocked') return [row];
    const target = verified.get(row.key);
    if (!target) return [];
    return [{...row,matchState:target.matchState,identityKey:target.identityKey,
      libraryId:target.libraryId,inboxId:target.inboxId,localId:target.localId}];
  });
  const {selected, stamps}=selection(choices,local.accountPick);
  const commitReady=Boolean(matchedPreview && (modern ? selected.length : canCommit(matchedPreview)) && !isTooLong(text) && !manualPending);
  const previewSettled = Boolean(matchedPreview || previewPhase === 'error' || previewDecision(text) === 'skip');
  const canSaveSource = Boolean(text.trim() && !isTooLong(text) && previewSettled && !singleAddress && !manualPending);

  async function commit(mode: 'links' | 'source') {
    if (submittingRef.current) return;
    if (mode === 'links' ? !commitReady : !canSaveSource) return;
    const platform = postId(url) ? 'X' : source;
    const context = buildSourceContext(platform, note);
    if (!editor.begin()) return;
    submittingRef.current = true;
    setSubmitting(true);
    try {
      if (modern || mode === 'source' || (url && singleAddress)) {
        const body = sourceBody(text, url);
        const result = await saveCaptureSource({
          idempotencyKey: local.requestId,
          text: mode === 'source' ? body : modern ? text : '',
          selection:modern && session.accountId ? {accountId:session.accountId, stamps,linksOnly:mode==='links'} : undefined,
          sourceUrl: url || undefined,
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
        toast.show({ title: describeCommit(result), tone: !result.linksFound || result.blocked ? 'warning' : result.created ? 'success' : 'info' });
      }
      setPreview(null);
      setPreviewFor('');
      setPreviewPhase('idle');
      setPreviewError(null);
      setEditingId(null);
      setDraft('');
      setNoteMessage(null);
      setFilter('pending');
      if (mode !== 'source' && session.accountId) {
        userPickedTabRef.current = true;
        setLocalTab(false);
        if (list.archived) list.toggle(false);
      }
      setReloadKey((key) => key + 1);
    } catch (reason: unknown) {
      editor.fail(reason);
    } finally {
      submittingRef.current = false;
      setSubmitting(false);
    }
  }

  function chooseFilter(next: InboxFilter) {
    userPickedTabRef.current = true;
    setLocalTab(false);
    setEditingId(null);
    setDraft('');
    setNoteMessage(null);
    if (next === 'archived') {
      list.toggle(archivedScope === 'local');
    } else if (list.archived) {
      list.toggle(false);
    }
    setFilter(next);
  }

  function selectLocalTab() {
    userPickedTabRef.current = true;
    setLocalTab(true);
    setEditingId(null);
    setDraft('');
    setNoteMessage(null);
    if (list.archived) list.toggle(false);
  }

  useLayoutEffect(() => {
    // 从其他页面直达本机记录时，关闭原文后仍留在对应的本机页签。
    // 收集预览里临时查看关联原帖，则继续保留用户自己的筛选和页码。
    if (editor.origin?.kind !== 'local' || editor.origin.fromPreview) return;
    userPickedTabRef.current = true;
    setLocalTab(true);
    list.origins();
  }, [editor.origin]);

  function chooseArchivedScope(scope: 'account' | 'local') {
    setArchivedScope(scope);
    list.toggle(scope === 'local');
  }

  useEffect(() => {
    if (!session.accountId || userPickedTabRef.current || inboxPhase !== 'ready' || !inbox) return;
    if (inbox.counts.pending === 0 && inbox.counts.ready === 0 && !list.archived && list.rows.length > 0) {
      setLocalTab(true);
    }
  }, [session.accountId, inboxPhase, inbox, list.archived, list.rows.length]);

  useEffect(() => {
    if (list.target && session.accountId) {
      userPickedTabRef.current = true;
      setLocalTab(true);
    }
  }, [list.target, session.accountId]);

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
      toast.show({ tone: 'error', title: describeInvokeError(reason) });
    } finally {
      savingNoteRef.current = false;
      setSavingNote(false);
    }
  }

  const compact = !text.trim() && !matchedPreview && previewPhase === 'idle' && !previewError;
  const localHistoryEl = (
    <LocalHistory
      hideHeader
      hideArchiveToggle
      onOpenRepository={onOpenRepository}
      editor={editor}
      list={list}
      busy={submitting}
      setBusy={setSubmitting}
      account={session.accountId}
      refreshAccount={() => void refreshSilently()}
      onEdit={() => { if (viewportRef.current) viewportRef.current.scrollTop = 0; }}
    />
  );
  return (
    <section ref={viewportRef} className="flex h-full min-h-0 flex-col gap-3 overflow-auto px-5 pt-3 pb-5">
      <header className="flex min-h-9 shrink-0 flex-wrap items-baseline gap-x-3 gap-y-1">
        <h1 className="m-0 text-lg font-semibold tracking-tight text-foreground">收集</h1>
        {!local.sourceId ? (
          <p className="m-0 text-xs text-on-surface-variant">
            {session.accountId ? '粘贴链接或整段推荐帖，自动提取项目并留住出处（默认存本机，也可存入账号收集箱）。' : LOCAL_HELP}
          </p>
        ) : null}
      </header>
      <LocalCapture preview={localPreview} open={openExisting} editor={editor} busy={submitting} setBusy={setSubmitting}
        onSaved={() => list.origins()}>
        <PasteCard
          compact={compact}
          text={text}
          source={local.channel === '发现' ? '发现' : source}
          note={note}
          disabled={submitting}
          onText={body=>{
            update({body,examplePending:false,selected:[],manualPick:false,accountPick:undefined,sourceUrl:local.sourceId||local.manualSource?local.sourceUrl:suggestedSource(body)});
          }}
          onSource={channel=>update({channel})}
          onNote={note=>update({note})}
        />
        {!session.accountId && !text && !hasLocalInput(local) && !submitting &&
          <Button size="sm" onClick={() => update({body:'试试截图工具 https://github.com/ShareX/ShareX',examplePending:true})}>填入示例试试</Button>}
        {local.examplePending && <Button size="sm" onClick={() => update({examplePending:false})}>预览</Button>}
      </LocalCapture>
      {session.accountId && !local.sourceId && !local.examplePending && !compact && <div aria-label="内容预览" className="shrink-0">
        <p className="mb-1 text-xs text-on-surface-variant">存入账号收集箱 · 在本机识别链接。存入后，部分链接会联网读取标题和摘要。</p>
        <PreviewCard choices={choices} open={openExisting} picked={selected} set={accountPick=>update({accountPick})}
          phase={previewPhase}
          error={previewError}
          preview={matchedPreview}
          modern={modern}
          canCommit={commitReady}
          submitting={submitting}
          onCommit={() => { void commit('links'); }}
          onSaveSource={canSaveSource ? () => { void commit('source'); } : undefined}
          onRetry={() => setPreviewRetry((value) => value + 1)}
        />
      </div>}
      {editor.origin && <OriginReader key={editor.origin.kind+editor.origin.id} target={editor.origin} close={() => editor.inspect(undefined)} />}
      {!session.accountId ? (
        <Card className="shrink-0 overflow-hidden">
          <div className="flex flex-wrap items-center justify-between gap-2 border-b border-muted px-4 py-2.5">
            <div className="flex items-center gap-1.5">
              <button
                type="button"
                aria-pressed={!list.archived}
                onClick={() => list.toggle(false)}
                className={`h-7 rounded-md px-2.5 text-xs ${!list.archived ? 'bg-accent font-semibold text-accent-foreground' : 'text-on-surface-variant hover:bg-muted'}`}
              >
                本机暂存
              </button>
              <button
                type="button"
                aria-pressed={list.archived}
                onClick={() => list.toggle(true)}
                className={`h-7 rounded-md px-2.5 text-xs ${list.archived ? 'bg-accent font-semibold text-accent-foreground' : 'text-on-surface-variant hover:bg-muted'}`}
              >
                已归档
              </button>
            </div>
            <input
              type="text"
              aria-label="查找本机资料"
              placeholder="搜标题、原文、备注或工具"
              value={list.keyword}
              onChange={(event) => list.search(event.target.value)}
              className="h-7 min-w-[180px] flex-1 max-w-[260px] rounded-md border border-input bg-card px-2.5 text-xs text-foreground placeholder:text-on-surface-variant"
            />
          </div>
          {localHistoryEl}
        </Card>
      ) : (
        <InboxCard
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
          localTabActive={localTab}
          localCount={!list.archived && list.rows.length > 0 ? list.rows.length : undefined}
          onSelectLocalTab={selectLocalTab}
          localPanel={localHistoryEl}
          localSearch={{ value: list.keyword, onChange: list.search }}
          archivedScope={{ value: archivedScope, onChange: chooseArchivedScope }}
        />
      )}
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
