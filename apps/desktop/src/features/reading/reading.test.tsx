import { renderToStaticMarkup } from 'react-dom/server';
import { describe,it,expect } from 'vitest';
import { rawImages,previewPaths } from '@/lib/repo-assets';
import { noticeFor } from '@/hooks/use-reading-language';
import type { AiSpendSnapshot } from '@/lib/ai-spend';
import { ReadmeRenderer } from '@/components/readme-renderer';
import { Patches } from './markdown';
import { match,project,type ReadingDocument } from './types';

describe('公开阅读',()=>{
  it('停付、未配置、未开启、已用完和读取失败都不授权',()=>{
    const s={pauseAllPaidAi:false,onDemandLimit:30000,onDemandRemaining:42} as AiSpendSnapshot;
    expect(noticeFor(s,true)).toBeUndefined();
    expect(noticeFor({...s,pauseAllPaidAi:true},false)?.[1]).toBe('去设置查看');
    expect(noticeFor(s,false)?.[1]).toBe('去设置 AI');
    expect(noticeFor({...s,onDemandLimit:0},true)?.[1]).toBe('去开启按需额度');
    expect(noticeFor({...s,onDemandRemaining:0},true)?.[1]).toBe('调整按需额度');
    expect(noticeFor(null,true)?.[0]).toContain('无法核对');
  });
  it('代码、广告和不完整图链不能作为封面',()=>{
    const md=['~~~','![test](blocked.png)','~~~','`![blocked](no)`',
      '<pre><code><img src="secret.png"/></code></pre>',
      '![screen](./assets/screen(1).png)','## Sponsors','![x](promo.png)','!['.repeat(50000)].join('\n');
    expect(rawImages(md).map(i=>i.url)).toEqual(['./assets/screen(1).png','promo.png']);
    expect(previewPaths(md)).toEqual(['./assets/screen(1).png']);
  });
  it('只允许文档列出的引用，离线不取图',()=>{
    const doc={images:[{raw:'a b.png'}],revision:'r',documentId:'d'} as ReadingDocument;
    expect(match(doc,'a%20b.png')).toEqual({revision:'r',documentId:'d',index:0});
    expect(match(doc,'../b.png')).toBeUndefined();
    expect(match({...doc,offline:true},'a b.png')).toBeUndefined();
    expect(project('owner/repo','1:23').repoId).toBe('23');
  });
  it('先清洗再填纯文本槽，保留代码、代理对和原锚点',()=>{
    const originalMarkdown='# 👩🏽‍💻 Example\n\n`npm run dev`';
    const start=originalMarkdown.indexOf('Example');
    const doc={originalMarkdown,segments:[{id:'g',slots:[{id:'s',startUtf16:start,endUtf16:start+7}]}],
      headings:[{startUtf16:0,originalSlug:'example'}]} as ReadingDocument;
    const html=renderToStaticMarkup(<Patches.Provider value={{g:{s:'译文<script>'}}}>
      <ReadmeRenderer document={doc} repositoryFullName="owner/repo" sourcePath="README.md" markdown={originalMarkdown}/>
    </Patches.Provider>);
    expect(html).toContain('译文&lt;script&gt;');
    expect(html).toContain('<code>npm run dev</code>');
    expect(html).toContain('id="example"');
    expect(html).toContain('👩🏽‍💻');
  });
});
