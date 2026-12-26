import { ReadLink, Description } from '@/features/reading/controls';
import { useEffect, useMemo, useRef, useState } from 'react';
import type { LibraryDetail, ReadingGroup, ScenarioSummary } from '@/lib/contracts';
import {
  RISKS_EMPTY,
  cleanDescription,
  cleanHowToTry,
  clipText,
  copyButtonLabel,
  displayForYou,
  firstSentences,
  maturityTagLabel,
  monthDay,
  noInstallStepsNote,
  readmeBasisLabel,
  readmeTabLabel,
  redoConfirmCopy,
  relativeDays,
  splitRepoName,
  type CopyKind,
} from '@/lib/item-format';
import { explainerLinks, extractInstallSteps, extractPreviewImages, hasDownloadHint } from '@/lib/repo-assets';
import { canOpenUrl, platformLabel } from '@/lib/capture-view';
import { itemPendingNote } from '@/lib/automation-view';
import { formTagLabel } from '@/lib/library-filters';
import { maintenanceOf } from '@/lib/maintenance';
import { MaintenanceTag } from './maintenance-tag';
import { useAiAutomation } from '@/hooks/use-ai-automation';
import { useRepoReadme } from '@/hooks/use-repo-readme';
import { Button, CoverImage, EmptyState, LangDot, RepoAvatar, ScenarioChip, StarCount, Tag } from '@/components/kit';
import { Icon } from '@/components/ui/icon';
import { cn } from '@/lib/utils';
import { CommunityPanel, InstallPanel, PreviewPanel, ReadmePanel, SectionTitle, SoftCard } from './detail-panels';
import { ProgressPanel } from './item-progress';
import type { ItemProgressView } from '@/hooks/use-item-progress';
import { LocalSources, TrialRecord } from './trial-record';
import { ReadingSegmented } from './reading-segmented';

type TabKey = 'overview' | 'install' | 'preview' | 'readme' | 'community';

/** 记住上次停在哪一页：在「预览」里用 J/K 连着翻几个工具时，不用每次再点一遍。 */
let lastTab: TabKey = 'overview';

export function ItemDetail(props: {
  onOpenLocal?: (id:string) => void;
  progress?: ItemProgressView;
  detail: LibraryDetail | null;
  loading?: boolean;
  error?: string | null;
  scenarios?: ScenarioSummary[];
  onRetry?: () => void;
  onReadingChange: (group: ReadingGroup) => void;
  onConfirm: () => void;
  onRegenerate: () => void;
  /** 去自动整理与备份（开启 / 调整自动整理）。不传就不画这个按钮。 */
  onOpenToolbox?: () => void;
  onOpenAiSettings?: () => void;
  onCopyCodex: () => void;
  onCopyHow: (text: string) => void;
  /** 复制一段「给 AI 助手的话」（安装请求、查别人怎么用）。kind 说明是哪一种，页面据此给不同的提示。不传就用 onCopyHow。 */
  onCopyPrompt?: (text: string, kind: CopyKind) => void;
  /** 一键加入到当前「找方案」草稿 */
  onAddToSolve?: () => void;
}) {
  const [showSkeleton, setShowSkeleton] = useState(false);
  useEffect(() => {
    if (!props.loading || props.detail) {
      setShowSkeleton(false);
      return undefined;
    }
    const timer = window.setTimeout(() => setShowSkeleton(true), 120);
    return () => window.clearTimeout(timer);
  }, [props.loading, props.detail]);

  if (!props.detail) {
    if (props.loading) return showSkeleton ? <DetailSkeleton /> : <div className="flex-1 bg-card" aria-hidden="true" />;
    if (props.error) {
      return (
        <div className="flex flex-1 items-center justify-center p-6">
          <EmptyState
            icon="error"
            title="没有读出这个工具"
            description={props.error}
            action={props.onRetry ? <Button variant="primary" onClick={props.onRetry}>重试</Button> : undefined}
          />
        </div>
      );
    }
    return (
      <div className="flex flex-1 items-center justify-center p-6">
        <EmptyState
          icon="ads_click"
          title="选一个工具"
          description="点击左侧项目查看中文说明、试用记录与项目说明"
        />
      </div>
    );
  }
  // key：换一个工具就重新开始（重新读项目说明；停在哪一页会记住）
  return <DetailBody key={JSON.stringify([props.detail.trial?.accountId, props.detail.trial?.connected, props.detail.id])} {...props} detail={props.detail} />;
}

function DetailBody(props: Parameters<typeof ItemDetail>[0] & { detail: LibraryDetail }) {
  const { detail } = props;
  const [tab, setTabState] = useState<TabKey>(lastTab);
  const [askingRedo, setAskingRedo] = useState(false);
  const [scrolled, setScrolled] = useState(false);
  const scrollRef = useRef<HTMLDivElement>(null);
  const redoCopy = askingRedo ? redoConfirmCopy(detail.cardReview === 'confirmed') : null;
  const setTab = (next: TabKey) => {
    lastTab = next;
    setTabState(next);
  };
  const readme = useRepoReadme(detail.id);
  const markdown = readme.state === 'ready' ? readme.readme?.rawMarkdown ?? '' : '';
  const images = useMemo(() => extractPreviewImages(markdown, detail.fullName, 12), [markdown, detail.fullName]);
  const steps = useMemo(() => extractInstallSteps(markdown, 3), [markdown]);
  const downloadHint = useMemo(() => hasDownloadHint(markdown), [markdown]);
  const cover = images[0]?.url ?? null;

  const { owner, repo } = splitRepoName(detail.fullName);
  const how = cleanHowToTry(detail.howToTry);
  // 概览里的「怎么试」：中文说明写的优先；没有就用从项目说明里抽到的第一条命令（和「安装」页同一个来源，免得这里说没有、那边却有）
  const tryText = how || steps[0]?.command || '';
  const summarySource = detail.whatItIs?.trim() ? detail.whatItIs : detail.oneLiner;
  const capabilities = detail.capabilities.slice(0, 4).map((item) => clipText(item, 46));
  const useWhen = (detail.useWhen ?? []).map((item) => item.trim()).filter(Boolean).slice(0, 4);
  const notFor = (detail.notFor ?? []).map((item) => item.trim()).filter(Boolean).slice(0, 3);
  const risks = (detail.risks ?? []).map((item) => item.trim()).filter(Boolean).slice(0, 4);
  const scenarioList = detail.scenarioIds
    .map((id) => props.scenarios?.find((scenario) => scenario.id === id))
    .filter((scenario): scenario is ScenarioSummary => Boolean(scenario));
  const topics = detail.topics.map((topic) => topic.trim()).filter(Boolean);
  const formTag = formTagLabel(detail.form);
  const maturityTag = maturityTagLabel(detail.maturity);
  const forYou = displayForYou(detail.inspirationForFox);
  const fitSeen = new Set<string>();
  const fitItems: string[] = [];
  for (const item of [...detail.problemsSolved, ...useWhen]) {
    const text = item.trim();
    if (!text || fitSeen.has(text)) continue;
    fitSeen.add(text);
    fitItems.push(text);
  }
  const now = new Date();
  const copyPrompt: (text: string, kind: CopyKind) => void = props.onCopyPrompt ?? props.onCopyHow;

  const tabs: Array<{ key: TabKey; label: string; icon: string; count?: number }> = [
    { key: 'overview', label: '概览', icon: 'dashboard' },
    { key: 'install', label: '怎么试', icon: 'terminal', count: steps.length || undefined },
    { key: 'preview', label: '预览', icon: 'image', count: images.length || undefined },
    { key: 'readme', label: readmeTabLabel(detail.hasCard, summarySource), icon: 'description' },
    { key: 'community', label: '社区', icon: 'forum' },
  ];

  return (
    <div data-detail-repo-id={detail.id} className="flex min-h-0 min-w-0 flex-1 flex-col">
      <div
        ref={scrollRef}
        onScroll={(event) => setScrolled(event.currentTarget.scrollTop > 120)}
        className="min-h-0 min-w-0 flex-1 overflow-x-hidden overflow-y-auto"
      >
        {/* 顶部 3px 色相细条，替代 156px 模糊大封面，首屏直露正文与页签；真实截图保留在「预览」与右上缩略角标 */}
        <CoverImage
          src={null}
          seed={detail.fullName}
          fit="contain"
          letter={false}
          className="h-[3px] w-full shrink-0"
        />

        <div className="px-5 pb-8 sm:px-6">
          <div className="flex items-start gap-3 pt-3">
            <RepoAvatar name={detail.fullName} size="md" className="size-11 shrink-0" />
            <div className="min-w-0 flex-1">
              <div className="flex flex-wrap items-baseline gap-x-2 gap-y-0.5">
                <h2 className="m-0 text-[1.25rem] leading-[1.25] font-bold tracking-tight break-words text-foreground">{repo || detail.fullName}</h2>
                {owner ? <span className="text-[13px] text-on-surface-variant">{owner}</span> : null}
              </div>
              <div className="mt-1 flex flex-wrap items-center gap-x-2.5 gap-y-1">
                <StarCount value={detail.starsCount} className="text-[12px]" />
                <LangDot language={detail.language} className="text-[12px]" />
                <span className="text-xs text-on-surface-variant">项目最近更新：{relativeDays(detail.pushedAt, now)}</span>
                <span className={detail.license?.trim()
                  ? 'inline-flex h-5 max-w-full items-center gap-1 rounded-sm border border-border bg-surface-container-low px-1.5 text-[11px] font-medium text-on-surface-variant'
                  : 'inline-flex h-5 items-center gap-1 rounded-sm border border-dashed border-border bg-surface-container-low px-1.5 text-[11px] text-subtle'}>
                  <span className="truncate">{detail.license?.trim() || '许可未识别'}</span>
                </span>
                <MaintenanceTag tier={maintenanceOf(detail.pushedAt, now, detail.archived)} showActive />
                <span className="text-xs text-on-surface-variant">收藏于 {monthDay(detail.starredAt, now)}</span>
              </div>
            </div>
            {cover ? (
              <button
                type="button"
                title="查看截图预览"
                aria-label="查看截图预览"
                onClick={() => setTab('preview')}
                className="hidden h-14 w-[88px] shrink-0 overflow-hidden rounded-md border border-border bg-muted sm:block"
              >
                <CoverImage src={cover} seed={detail.fullName} letter={false} className="size-full" />
              </button>
            ) : null}
          </div>

          <div className="mt-2 flex flex-wrap items-center gap-1.5">
            {scenarioList.slice(0, 3).map((scenario) => (
              <ScenarioChip key={scenario.id} name={scenario.nameZh} scenarioKey={scenario.slug || scenario.id} />
            ))}
            {scenarioList.length > 3 ? <Tag>还有 {scenarioList.length - 3} 个场景</Tag> : null}
            {formTag ? <Tag>{formTag}</Tag> : null}
            {maturityTag ? <Tag>{maturityTag}</Tag> : null}
            {detail.zhFriendly === true ? <Tag tone="blue">中文友好</Tag> : null}
            <ReadLink name={detail.fullName} id={detail.id} />
          </div>

          <ReadingSegmented className="mt-2.5" value={detail.readingGroup} onChange={props.onReadingChange} />

          {props.progress ? <ProgressPanel view={props.progress} settings={props.onOpenToolbox} /> : null}

          {detail.trial && <TrialRecord initial={detail.trial} />}
          {detail.hasCard ? (
            <div className="mt-2.5 rounded-lg bg-accent px-3.5 py-2.5">
              <div className="flex flex-wrap items-center gap-1.5 text-xs font-medium text-accent-foreground">
                <Icon name="auto_awesome" size={14} fill />
                中文说明
                <span className="ml-auto font-normal text-on-surface-variant">{readmeBasisLabel(summarySource)}</span>
              </div>
              <p className="mt-1 text-sm leading-[1.7] text-foreground">{firstSentences(summarySource, 3)}</p>
              <div className="mt-1.5 flex flex-wrap items-center gap-0.5 text-xs text-on-surface-variant">
                {detail.cardReview === 'confirmed' ? (
                  <>
                    <span className="inline-flex items-center gap-1">
                      <Icon name="check" size={14} />
                      已确认（不会被自动覆盖）
                    </span>
                    <Button variant="text" size="sm" className="h-7 px-1.5 text-xs" onClick={() => setAskingRedo(true)}>重新整理这一张</Button>
                  </>
                ) : (
                  <>
                    这段说明准确吗？
                    <Button
                      variant="text"
                      size="sm"
                      className="h-7 px-1.5 text-xs"
                      title="确认后，后续自动整理不会覆盖这条说明"
                      onClick={props.onConfirm}
                    >
                      确认（不再自动覆盖）
                    </Button>
                    <Button variant="text" size="sm" className="h-7 px-1.5 text-xs" onClick={() => setAskingRedo(true)}>不太准，让 AI 重写（会花一点钱）</Button>
                  </>
                )}
              </div>
              {redoCopy ? (
                <div role="group" data-redo-confirm className="mt-3 rounded-lg border border-primary/40 bg-card p-3 text-sm leading-[1.7]">
                  <p className="m-0 font-medium text-foreground">{redoCopy.title}</p>
                  <p className="mt-1 mb-0 text-on-surface-variant">{redoCopy.body}</p>
                  <div className="mt-3 flex flex-wrap gap-2">
                    <Button
                      data-confirm-redo
                      variant="primary"
                      size="sm"
                      onClick={() => {
                        setAskingRedo(false);
                        props.onRegenerate();
                      }}
                    >
                      {redoCopy.confirmLabel}
                    </Button>
                    <Button size="sm" onClick={() => setAskingRedo(false)}>{redoCopy.cancelLabel}</Button>
                  </div>
                </div>
              ) : null}
            </div>
          ) : (
            <PendingNote local={!!props.progress} fullName={detail.fullName} description={detail.description} onOpenToolbox={props.onOpenToolbox} onOpenAiSettings={props.onOpenAiSettings} />
          )}

          <div role="tablist" aria-label="工具详情" className="sticky top-0 z-20 -mx-5 mt-3 flex items-center gap-0.5 overflow-x-auto border-b border-border bg-card/95 px-5 backdrop-blur-xs [scrollbar-width:none] sm:-mx-6 sm:px-6 [&::-webkit-scrollbar]:hidden">
            {scrolled ? <span className="mr-2 hidden max-w-[120px] shrink-0 truncate text-xs font-bold text-foreground sm:inline">{repo || detail.fullName}</span> : null}
            {tabs.map((item) => (
              <button
                key={item.key}
                type="button"
                role="tab"
                aria-selected={tab === item.key}
                onClick={() => setTab(item.key)}
                className={cn(
                  '-mb-px inline-flex h-9 shrink-0 items-center gap-1.5 border-b-2 px-2.5 text-[13px] whitespace-nowrap transition-colors',
                  tab === item.key
                    ? 'border-primary font-semibold text-primary'
                    : 'border-transparent text-on-surface-variant hover:text-foreground',
                )}
              >
                <Icon name={item.icon} size={16} fill={tab === item.key} />
                {item.label}
                {item.count ? (
                  <span className={cn('rounded-full px-1.5 text-[11px] leading-[16px] tabular-nums', tab === item.key ? 'bg-accent text-accent-foreground' : 'bg-muted text-on-surface-variant')}>{item.count}</span>
                ) : null}
              </button>
            ))}
            {scrolled ? (
              <button
                type="button"
                aria-label="回到顶部"
                title="回到顶部"
                onClick={() => scrollRef.current?.scrollTo({ top: 0, behavior: 'smooth' })}
                className="ml-auto inline-flex h-7 shrink-0 items-center gap-0.5 rounded px-1.5 text-xs text-on-surface-variant hover:bg-surface-container hover:text-foreground"
              >
                <Icon name="arrow_upward" size={14} />顶部
              </button>
            ) : null}
          </div>

          <div className="mt-4" role="tabpanel">
            {tab === 'overview' ? (
              <div className="flex flex-col gap-3">
                <LocalSources detail={detail} open={props.onOpenLocal} />
                {(() => {
                  const sources = detail.captureSources ?? [];
                  const captureNotes = sources
                    .filter((source) => source.kind === 'capture_note')
                    .map((source) => ({ source, note: source.userNote?.trim() ?? '' }))
                    .filter((entry) => entry.note.length > 0);
                  const recommendations = sources.filter((source) => source.kind !== 'capture_note');
                  return (
                    <>
                      {captureNotes.length > 0 ? (
                        <SoftCard>
                          <SectionTitle icon="edit_note" hue={38}>收集备注</SectionTitle>
                          <ul className="m-0 flex list-none flex-col gap-2 p-0">
                            {captureNotes.map(({ source, note }) => {
                              const when = relativeDays(source.createdAt, new Date());
                              return (
                                <li key={source.id} className="flex items-start justify-between gap-3 text-sm leading-[1.6]">
                                  <p className="m-0 min-w-0 flex-1 whitespace-pre-wrap break-words text-foreground">{note}</p>
                                  {when ? (
                                    <span className="shrink-0 text-xs text-on-surface-variant">{when}</span>
                                  ) : null}
                                </li>
                              );
                            })}
                          </ul>
                        </SoftCard>
                      ) : null}

                      {recommendations.length > 0 ? (
                        <SoftCard>
                          <SectionTitle icon="forum" hue={210}>推荐出处</SectionTitle>
                          <ul className="m-0 flex list-none flex-col gap-2 p-0">
                            {recommendations.map((source) => {
                              const meta = [platformLabel(source.platform), relativeDays(source.createdAt, new Date())]
                                .filter(Boolean)
                                .join(' · ');
                              const note = source.userNote?.trim() ?? '';
                              return (
                                <li key={source.id} className="flex items-start justify-between gap-3 text-sm leading-[1.5]">
                                  <div className="min-w-0 flex-1 break-words">
                                    {canOpenUrl(source.originalUrl) ? (
                                      <a
                                        href={source.originalUrl}
                                        target="_blank"
                                        rel="noopener noreferrer"
                                        className="font-medium text-foreground hover:underline"
                                      >
                                        {source.title || source.originalUrl}
                                      </a>
                                    ) : (
                                      <span className="font-medium text-foreground">{source.title || '收集原文'}</span>
                                    )}
                                    {note ? (
                                      <p className="mt-1 mb-0 whitespace-pre-wrap text-xs leading-[1.5] text-on-surface-variant">{note}</p>
                                    ) : null}
                                  </div>
                                  {meta ? (
                                    <span className="shrink-0 text-xs text-on-surface-variant">{meta}</span>
                                  ) : null}
                                </li>
                              );
                            })}
                          </ul>
                        </SoftCard>
                      ) : null}
                    </>
                  );
                })()}
                {capabilities.length > 0 ? (
                  <SoftCard>
                    <SectionTitle icon="bolt" hue={222}>它能做</SectionTitle>
                    <ul className="m-0 flex list-none flex-col gap-1.5 p-0">
                      {capabilities.map((item, index) => (
                        <li key={`${index}-${item}`} className="flex items-start gap-2 text-sm leading-[1.6] text-foreground">
                          <Icon name="check_circle" size={16} fill className="mt-[3px] shrink-0 text-[hsl(148_55%_42%)]" />
                          <span className="min-w-0">{item}</span>
                        </li>
                      ))}
                    </ul>
                  </SoftCard>
                ) : null}

                {fitItems.length > 0 ? (
                  <SoftCard>
                    <SectionTitle icon="flag" hue={28}>适合谁 / 什么时候用</SectionTitle>
                    <ul className="m-0 flex list-none flex-col gap-1.5 p-0">
                      {fitItems.map((item, index) => (
                        <li key={`${index}-${item}`} className="flex items-start gap-2 text-sm leading-[1.6] text-foreground">
                          <Icon name="arrow_right" size={18} className="mt-0.5 shrink-0 text-[hsl(28_85%_50%)]" />
                          <span className="min-w-0">{item}</span>
                        </li>
                      ))}
                    </ul>
                  </SoftCard>
                ) : null}

                {notFor.length > 0 ? (
                  <SoftCard>
                    <SectionTitle icon="block" hue={4}>不太适合</SectionTitle>
                    <ul className="m-0 flex list-none flex-col gap-1.5 p-0">
                      {notFor.map((item, index) => (
                        <li key={`${index}-${item}`} className="flex items-start gap-2 text-sm leading-[1.6] text-foreground">
                          <Icon name="close" size={16} className="mt-[3px] shrink-0 text-[hsl(4_65%_52%)]" />
                          <span className="min-w-0">{item}</span>
                        </li>
                      ))}
                    </ul>
                  </SoftCard>
                ) : null}

                {detail.hasCard || risks.length > 0 ? (
                  <div className="rounded-lg border border-[hsl(36_80%_80%)] bg-[hsl(36_100%_96%)] p-4 dark:border-[hsl(36_40%_30%)] dark:bg-[hsl(36_30%_16%)]">
                    <SectionTitle icon="warning" hue={36}>用之前注意</SectionTitle>
                    {risks.length > 0 ? (
                      <ul className="m-0 flex list-none flex-col gap-1.5 p-0">
                        {risks.map((item, index) => (
                          <li key={`${index}-${item}`} className="flex items-start gap-2 text-sm leading-[1.6] text-foreground">
                            <Icon name="priority_high" size={16} className="mt-[3px] shrink-0 text-[hsl(36_90%_42%)]" />
                            <span className="min-w-0">{item}</span>
                          </li>
                        ))}
                      </ul>
                    ) : (
                      <p className="m-0 text-sm leading-[1.6] text-on-surface-variant">{RISKS_EMPTY}</p>
                    )}
                  </div>
                ) : null}

                {detail.hasCard || steps.length > 0 ? (
                  <SoftCard>
                    <SectionTitle icon="play_circle" hue={148}>怎么试</SectionTitle>
                    {tryText ? (
                      <pre className="code-block relative m-0 rounded-lg px-3 py-2.5 pr-11 text-xs leading-[1.7] break-words whitespace-pre-wrap">
                        {tryText}
                        <button
                          type="button"
                          className="absolute top-1.5 right-1.5 inline-grid size-7 place-items-center rounded-md text-white/70 hover:bg-white/10 hover:text-white"
                          title="复制"
                          aria-label="复制怎么试"
                          onClick={() => props.onCopyHow(tryText)}
                        >
                          <Icon name="content_copy" size={16} />
                        </button>
                      </pre>
                    ) : (
                      <p className="m-0 text-sm leading-[1.6] text-on-surface-variant">{noInstallStepsNote(readme)}</p>
                    )}
                    <button type="button" className="mt-2 text-xs text-accent-foreground hover:underline" onClick={() => setTab('install')}>
                      {tryText ? '看完整的怎么试 →' : '去「怎么试」页，让 AI 助手帮你装 →'}
                    </button>
                  </SoftCard>
                ) : null}

                {forYou ? (
                  <section className="px-1" aria-label="灵感">
                    <h3 className="m-0 mb-0.5 text-xs font-medium text-on-surface-variant">灵感</h3>
                    <p className="m-0 text-xs leading-[1.6] text-on-surface-variant">{forYou}</p>
                  </section>
                ) : null}



                <details className="group">
                  <summary className="flex cursor-pointer list-none items-center gap-1 text-xs text-on-surface-variant [&::-webkit-details-marker]:hidden">
                    <Icon name="chevron_right" size={16} className="transition-transform group-open:rotate-90" />
                    更多信息
                  </summary>
                  <section className="mt-2">
                    <h3 className="mb-1.5 text-xs text-on-surface-variant">GitHub 原文描述</h3>
                    <p className="text-sm text-on-surface-variant">{detail.description?.trim() || '—'}</p>
                  </section>
                  {topics.length > 0 ? (
                    <section className="mt-4">
                      <h3 className="mb-1.5 text-xs text-on-surface-variant">话题标签</h3>
                      <div className="flex flex-wrap gap-1.5">
                        {topics.map((topic) => <Tag key={topic}>{topic}</Tag>)}
                      </div>
                    </section>
                  ) : null}
                </details>
              </div>
            ) : null}

            {tab === 'install' ? (
              <InstallPanel
                detail={detail}
                readme={readme}
                steps={steps}
                howFallback={how}
                hasDownload={downloadHint}
                scenarioName={scenarioList[0]?.nameZh ?? null}
                onCopyText={props.onCopyHow}
                onCopyPrompt={copyPrompt}
              />
            ) : null}
            {tab === 'preview' ? <PreviewPanel detail={detail} readme={readme} images={images} /> : null}
            {tab === 'readme' ? <>
              {images.length > 0 ? (
                <div className="mb-3 flex flex-wrap items-center gap-1.5 rounded-lg bg-accent px-3 py-1 text-xs">
                  <span>这篇项目说明包含图片</span>
                  <ReadLink name={detail.fullName} id={detail.id} label="站内阅读图文" />
                </div>
              ) : null}
              <ReadmePanel detail={detail} readme={readme} />
            </> : null}
            {tab === 'community' ? <CommunityPanel detail={detail} scenarioName={scenarioList[0]?.nameZh ?? null} onCopyPrompt={copyPrompt} /> : null}
          </div>
        </div>
      </div>

      <div className="flex shrink-0 flex-wrap items-center gap-1.5 border-t border-border bg-card px-4 py-2.5 shadow-[0_-1px_0_var(--color-border),0_-10px_18px_-14px_rgba(0,0,0,0.16)]">
        {detail.htmlUrl ? (
          <a
            className="inline-flex h-8 shrink-0 items-center gap-1 rounded-md border border-input bg-card px-2.5 text-[13px] whitespace-nowrap text-foreground hover:bg-surface-container-low"
            href={detail.htmlUrl}
            target="_blank"
            rel="noopener noreferrer"
          >
            打开 GitHub
            <Icon name="open_in_new" size={14} />
          </a>
        ) : null}
        {props.onAddToSolve ? (
          <Button size="sm" className="h-8 shrink-0 px-2.5 text-[13px] whitespace-nowrap" onClick={props.onAddToSolve}>
            <Icon name="playlist_add" size={15} />
            加入当前方案
          </Button>
        ) : null}
        <span className="min-w-1 flex-1" />
        {/* 页面主按钮：全页只此一个蓝色实底按钮 */}
        <Button variant="primary" size="sm" className="h-8 shrink-0 px-3 text-[13px] whitespace-nowrap" onClick={props.onCopyCodex}>
          <Icon name="content_copy" size={15} />
          {copyButtonLabel(detail.form)}
        </Button>
      </div>
    </div>
  );
}

function DetailSkeleton() {
  return (
    <div className="flex flex-1 flex-col" aria-hidden="true">
      <div className="h-[3px] w-full animate-pulse bg-muted" />
      <div className="flex flex-col gap-3 p-5">
        <div className="h-7 w-2/3 animate-pulse rounded-md bg-muted" />
        <div className="h-4 w-1/2 animate-pulse rounded-md bg-muted" />
        <div className="mt-2 h-20 animate-pulse rounded-lg bg-muted" />
        <div className="h-4 w-full animate-pulse rounded-md bg-muted" />
        <div className="h-4 w-5/6 animate-pulse rounded-md bg-muted" />
      </div>
    </div>
  );
}

/** 还没有中文说明：解释原因，按问题直达 AI 设置或自动整理，下面先显示 GitHub 原文。 */
export function PendingNote(props: { local?: boolean; fullName: string; description: string | null | undefined; onOpenToolbox?: () => void; onOpenAiSettings?: () => void }) {
  const { status } = useAiAutomation();
  const note = props.local ? {text: "", actionLabel: null} : itemPendingNote(status);
  const onAction = note.actionTarget === 'ai-settings' ? props.onOpenAiSettings : props.onOpenToolbox;
  const explainers = explainerLinks(props.fullName);
  return (
    <div className="mt-4 rounded-lg bg-accent px-4 py-3.5">
      <div className="flex items-center gap-1.5 text-xs font-medium text-accent-foreground">
        <Icon name="hourglass_top" size={14} fill />
        还没有中文说明
        {note.actionLabel && onAction ? (
          <Button variant="text" size="sm" className="ml-auto h-6 px-1 text-xs" onClick={onAction}>{note.actionLabel}</Button>
        ) : null}
      </div>
      {note.text ? <p className="mt-1.5 text-sm text-on-surface-variant">{note.text}</p> : null}
      <p className="mt-1.5 text-[0.9375rem] leading-[1.75] text-foreground">{cleanDescription(props.description) || '作者没写简介'}</p>
      {explainers.length > 0 ? (
        <div className="mt-2.5 flex flex-wrap items-center gap-x-3 gap-y-1 border-t border-border/60 pt-2.5 text-xs text-on-surface-variant">
          <span>想先了解它？看别人生成的解读：</span>
          {explainers.map((link) => (
            <a key={link.id} href={link.url} target="_blank" rel="noopener noreferrer" title={link.hint} className="inline-flex items-center gap-0.5 text-accent-foreground hover:underline hover:underline-offset-[3px]">
              {link.label}
              <Icon name="open_in_new" size={13} />
            </a>
          ))}
        </div>
      ) : null}
    </div>
  );
}
