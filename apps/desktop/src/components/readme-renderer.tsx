import { CodeBlock,Word,textSlots } from '@/features/reading/markdown';
import { PublicImage } from '@/features/reading/media';
import { match,type ReadingDocument } from '@/features/reading/types';
import { cloneElement,memo,isValidElement, type ComponentPropsWithoutRef, type MouseEvent, type ReactNode } from 'react';
import ReactMarkdown, { type Components } from 'react-markdown';
import rehypeRaw from 'rehype-raw';
import rehypeSanitize from 'rehype-sanitize';
import remarkGfm from 'remark-gfm';

type ReadmeRendererProps = {
  markdown: string;
  document?: ReadingDocument;
  repositoryFullName: string;
  sourcePath: string;
  className?: string;
  /**
   * 单个 `~` 也算删除线（GitHub 的 README 就是这样）。参考包里到处是 `~/.agents/skills`、`~/.codex/config.toml`，
   * 一段话里有两个 `~` 就会被画成删除线并吞掉 `~`，所以参考包预览要关掉。
   */
  singleTilde?: boolean;
};

const ALERT_LABELS: Record<string, string> = {
  NOTE: '注意',
  TIP: '提示',
  IMPORTANT: '重要',
  WARNING: '警告',
  CAUTION: '当心',
};

const REPO_FULL_NAME_RE = /^[A-Za-z0-9._-]+\/[A-Za-z0-9._-]+$/;

export const ReadmeRenderer=memo(function ReadmeRenderer(props: ReadmeRendererProps) {
  const doc=props.document;
  // 原始 Markdown 位置在 HTML 标准化前才可靠。一次性标识仅用于在清洗后识别自建的纯文本节点。
  const marker=doc?crypto.randomUUID():undefined;
  const sourceDirectory = props.sourcePath.includes('/')
    ? props.sourcePath.split('/').slice(0, -1).join('/')
    : '';
  const className = props.className
    ?? 'readme-rendered min-w-0 rounded-lg border border-outline-variant/20 bg-surface-container-lowest/70 p-4 text-on-surface';
  const headingSlugCounts = new Map<string, number>();
  const components: Components = {
    span({children,node,...attrs}){
      const [nonce,segment,slot]=String(node?.properties?.title).split(':');
      return marker&&nonce===marker&&segment&&slot
        ?<Word segment={segment} slot={slot}>{children}</Word>:<span {...attrs}>{children}</span>
    },
    pre({children}){return <CodeBlock code={extractPlainText(children)}>{children}</CodeBlock>},
    blockquote({children}){
      const prefix=extractPlainText(children).match(/^\s*\[!(NOTE|TIP|IMPORTANT|WARNING|CAUTION)\]/);
      if(!prefix) return <blockquote>{children}</blockquote>;
      const mark=prefix[1];
      return <blockquote data-alert={mark}><span className="reader-alert-badge">{ALERT_LABELS[mark]}</span>{withoutPrefix(children,prefix[0].length)}</blockquote>
    },
    p({children,node}){
      const start=node?.position?.start.offset,end=node?.position?.end.offset;
      const raw=doc&&start!==undefined&&end!==undefined&&end-start<2048
        ?doc.originalMarkdown.slice(start,end).trim():'';
      if(doc&&raw.startsWith('![')&&raw.endsWith(')')&&!/[\n\r\x60]/.test(raw)){
        const i=raw.indexOf(']('),path=raw.slice(i+2,-1);
        if(i>0&&raw.indexOf(']')===i&&path.includes(' ')&&!path.includes('](')&&new TextEncoder().encode(raw).length<=2048)
          return <PublicImage target={match(doc,path)} alt={raw.slice(2,i)}/>;
      }
      return <p>{children}</p>
    },
    source(){return null},
    h1: createHeadingComponent('h1', headingSlugCounts,doc),
    h2: createHeadingComponent('h2', headingSlugCounts,doc),
    h3: createHeadingComponent('h3', headingSlugCounts,doc),
    h4: createHeadingComponent('h4', headingSlugCounts,doc),
    h5: createHeadingComponent('h5', headingSlugCounts,doc),
    h6: createHeadingComponent('h6', headingSlugCounts,doc),
    a({ href, children, node: _node, ...anchorProps }) {
      const resolvedHref = resolveReadmeAssetUrl(
        href,
        props.repositoryFullName,
        sourceDirectory,
        doc ? doc.ref : 'HEAD',
      );
      if (!resolvedHref) {
        return <span {...anchorProps}>{children}</span>;
      }
      if (resolvedHref.startsWith('#')) {
        return (
          <a
            href={resolvedHref}
            {...anchorProps}
            onClick={(event) => handleReadmeHashClick(event, resolvedHref)}
          >
            {children}
          </a>
        );
      }
      return (
        <a href={resolvedHref} target="_blank" rel="noreferrer" {...anchorProps}>
          {children}
        </a>
      );
    },
    img({src,alt}) {
      return <PublicImage target={doc&&src?match(doc,src):undefined} alt={alt??''}/>;
    },
  };

  return (
    <div className={className}>
      <ReactMarkdown
        remarkPlugins={[[remarkGfm, { singleTilde: props.singleTilde ?? false }]]}
        rehypePlugins={[...(doc&&marker?[textSlots(doc,marker) as never]:[]),rehypeRaw,rehypeSanitize]}
        components={components}
      >
        {props.markdown}
      </ReactMarkdown>
    </div>
  );
});

type HeadingTag = 'h1' | 'h2' | 'h3' | 'h4' | 'h5' | 'h6';

function createHeadingComponent(tag: HeadingTag, slugCounts: Map<string, number>,doc?:ReadingDocument) {
  return function ReadmeHeading({
    children,
    node: _node,
    ...headingProps
  }: ComponentPropsWithoutRef<HeadingTag> & { node?: {position?:{start:{offset?:number}}} }) {
    const Tag = tag;
    const id = doc?.headings.find(h=>h.startUtf16===_node?.position?.start.offset)?.originalSlug ?? getUniqueHeadingId(children, slugCounts);
    return (
      <Tag {...headingProps} id={id}>
        {children}
      </Tag>
    );
  };
}

function getUniqueHeadingId(children: ReactNode, slugCounts: Map<string, number>) {
  const baseSlug = createGithubHeadingSlug(extractPlainText(children)) || 'section';
  const currentCount = slugCounts.get(baseSlug) ?? 0;
  slugCounts.set(baseSlug, currentCount + 1);
  return currentCount === 0 ? baseSlug : `${baseSlug}-${currentCount}`;
}

function createGithubHeadingSlug(text: string) {
  return text
    .trim()
    .toLowerCase()
    .normalize('NFKD')
    .replace(/[\u0300-\u036f]/g, '')
    .replace(/[^\p{L}\p{N}\s_-]/gu, '')
    .replace(/\s+/g, '-')
    .replace(/-+/g, '-')
    .replace(/^-|-$/g, '');
}

// 只移除提示标记的可见文字，保留格式、原文偏移和译文槽位。
function withoutPrefix(children: ReactNode, length: number): ReactNode {
  let left = length;
  function trim(node: ReactNode): ReactNode {
    if (!left) return node;
    if (typeof node === 'string') {
      const rest = node.slice(left);
      left = Math.max(0, left - node.length);
      return rest;
    }
    if (Array.isArray(node)) return node.map(trim);
    if (isValidElement<{children?: ReactNode}>(node) && node.props.children != null)
      return cloneElement(node, {}, trim(node.props.children));
    return node;
  }
  return trim(children);
}

function extractPlainText(node: ReactNode): string {
  if (typeof node === 'string' || typeof node === 'number') {
    return String(node);
  }
  if (Array.isArray(node)) {
    return node.map(extractPlainText).join('');
  }
  if (isValidElement<{ children?: ReactNode }>(node)) {
    return extractPlainText(node.props.children);
  }
  return '';
}

function handleReadmeHashClick(event: MouseEvent<HTMLAnchorElement>, href: string) {
  const targetId = safeDecodeUri(href.slice(1));
  if (!targetId) {
    return;
  }

  const readmeRoot = event.currentTarget.closest('.readme-rendered');
  const target = readmeRoot ? findElementById(readmeRoot, targetId) : null;
  if (!target) {
    return;
  }

  event.preventDefault();
  target.scrollIntoView({ behavior: 'instant', block: 'start' });
}

function findElementById(root: Element, id: string) {
  const key=id.replace(/^user-content-/, '');
  return Array.from(root.querySelectorAll<HTMLElement>('[id],[name]')).find(el=>
    [el.id,el.getAttribute('name')].some(s=>s===id||s?.replace(/^(?:user-content-){1,2}/,'')===key))??null;
}

export function resolveReadmeAssetUrl(
  url: string | undefined,
  repositoryFullName: string,
  sourceDirectory: string,
  gitRef?: string,
) {
  const trimmedUrl = url?.trim();
  if (!trimmedUrl) {
    return undefined;
  }

  if (trimmedUrl.startsWith('#')) {
    return trimmedUrl;
  }

  if (trimmedUrl.startsWith('//')) {
    return `https:${trimmedUrl}`;
  }

  const scheme = trimmedUrl.match(/^([a-z][a-z0-9+.-]*):/i)?.[1]?.toLowerCase();
  if (scheme) {
    if (scheme === 'http' || scheme === 'https') {
      return trimmedUrl;
    }
    if (scheme === 'mailto') {
      return trimmedUrl;
    }
    return undefined;
  }

  const repo = repositoryFullName.trim();
  const ref = gitRef?.trim();
  if (!ref || !repo || !REPO_FULL_NAME_RE.test(repo)) return undefined;
  const normalizedPath = normalizeReadmePath(trimmedUrl, sourceDirectory);
  if (!normalizedPath) return undefined;
  const encodedRef = ref.split('/').filter(Boolean).map(encodeURIComponent).join('/');
  if (!encodedRef) return undefined;
  return `https://github.com/${repo}/blob/${encodedRef}/${normalizedPath}`;
}

function normalizeReadmePath(path: string, sourceDirectory: string) {
  const decodedPath = safeDecodeUri(path).trim();
  const suffixMatch = decodedPath.match(/[?#]/);
  const suffixIndex = suffixMatch?.index ?? decodedPath.length;
  const pathWithoutSuffix = decodedPath.slice(0, suffixIndex);
  const suffix = decodedPath.slice(suffixIndex);
  const cleanPath = pathWithoutSuffix.replace(/^\.\//, '');
  const isRepositoryRootPath = cleanPath.startsWith('/');
  const segments = isRepositoryRootPath
    ? []
    : sourceDirectory.split('/').filter(Boolean);

  for (const segment of cleanPath.replace(/^\/+/, '').split('/')) {
    if (!segment || segment === '.') {
      continue;
    }
    if (segment === '..') {
      segments.pop();
      continue;
    }
    segments.push(segment);
  }

  return `${segments.map(encodeURIComponent).join('/')}${suffix}`;
}

function safeDecodeUri(path: string) {
  try {
    return decodeURI(path);
  } catch {
    return path;
  }
}
