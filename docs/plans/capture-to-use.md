# 从收集到使用的开发计划

> **历史参考**　保留原始场景与当时的分工。排期、迁移编号、清理范围和验收均以[现行路线图](../ROADMAP.md)、[首批任务](first-cycle.md)和[测试计划](../TEST_PLAN.md)为准。

2026 年 11 月 29 日。以 `main@917d13e` 和桌面端收集箱截图为基准。近期先让 X 聚合帖里的工具能直接进入资料库。文章、视频和教程通过「稍后读」收录，后续在「今日」回顾并整理成可以试用、复习或交接的资料。 [当前收集箱](../../apps/desktop/src/components/capture/inbox-card.tsx#L72-L79) · [开发路线图](../ROADMAP.md)

## 已核对的收集断点

1. 单贴 X 原帖链接时，当前「加入收集箱」先创建一个帖子来源条目。用户再通过原文入口查看或补贴内容，才能挑工具候选。这条路径把原帖放到了用户想收的工具前面。 [当前提交逻辑](../../apps/desktop/src/pages/v2/capture.tsx#L222-L256)
2. 收集箱列出的仓库只有备注、归档、打开等行操作。界面引导用户打开 GitHub 点 Star，再回 Fox 点击「同步」。源码已经有仓库 Star 请求，排行榜和推荐候选命令都复用了它。 [收集箱行操作](../../apps/desktop/src/components/capture/inbox-card.tsx#L321-L339) · [已有 Star 请求](../../apps/desktop/src-tauri/src/github.rs#L356-L364) · [现有命令](../../apps/desktop/src-tauri/src/lib.rs#L6824-L6841)
3. 目前 Stars 同步完成后，会给这次新增的仓库抓 README、做规则归类并提交理解卡任务。收集箱加入口时，可以将同一条后续处理链路接到单个新增仓库。 [新增 Stars 的后续工作](../../apps/desktop/src-tauri/src/lib.rs#L4352-L4409)

## 已有工具的做法

| 工具 | 能参考的现有能力 | 可以落在 Fox 的地方 |
| --- | --- | --- |
| **GithubStarsManager** | 从文本、Markdown、URL 或 JSON 抽仓库，先预览，再选仓库批量 Star。 | 把仓库候选和明确的 Star 操作放在同一条路径里。单条跑通后再评估批量操作。 [Star from Links](https://github.com/AmintaCCCP/GithubStarsManager#key-capabilities) |
| **Karakeep** | 浏览器和手机共用一个书签库，可收链接、笔记、图片、PDF。支持规则、自动标签、摘要、高亮和全文检索。 | 链接与全文用同一套收件模型，保留原文与人工摘录，提供「稍后读」。 [功能说明](https://github.com/karakeep-app/karakeep#features) |
| **Readwise Reader／Readwise** | Reader 的 Daily Digest 会重新带回稍后读条目，Readwise Daily Review 会定期回顾高亮。Reader 支持按文档导出笔记及高亮为 Markdown。 | 在「今日」固定一个小批量回顾入口，让用户选一条来读、留为待办或导出。 [稍后读回顾](https://docs.readwise.io/reader/docs/faqs/daily-digest) · [高亮复习](https://docs.readwise.io/highlights/docs/faqs/reviewing-highlights) · [导出](https://docs.readwise.io/reader/docs/faqs/exporting) |
| **hermes-x-bookmarks** | 用官方 X API 增量读书签，按阅读、想试、任务、参考等用途分类，可生成每周摘要，并按编号转成任务或 Skill 草稿。接入需要用户的 X 应用和 API 用量预算，线程按已书签的单帖保存。 | 按「这条看完可以做什么」整理，允许用户从回顾结果直接建待办或教程草稿。可以评估把它用作一个外部收件源。 [项目与限制](https://github.com/winchxyz/hermes-x-bookmarks) |
| **Obsidian Web Clipper** | 网页摘录和高亮可用模板保存成可离线查看的 Markdown。 | 用轻量模板生成可编辑的教程、读书笔记与操作清单，附可打开的原文。 [剪藏项目](https://github.com/obsidianmd/obsidian-clipper) · [模板](https://help.obsidian.md/web-clipper/templates) |
| **Linkwarden** | 保存网页快照并支持阅读、标注和全文查询。 | 把原链接、已保存正文和用户笔记关联起来，保证下次还能找到已留存的内容。 [功能说明](https://github.com/linkwarden/linkwarden#features) |

## v2.2 的收集与入库

### 粘贴后先看到想收的东西

粘贴 X 聚合帖后，主操作为「提取链接」，识别出的 GitHub 仓库、Skill 与普通链接直接进入可挑选的预览。能获取的原帖地址、标题和必要摘录作为出处随候选关联。想完整留下帖子时，点「稍后读」，将同一来源提升为一条本机阅读资料。原帖读取失败时，在当前预览提示「补贴正文」，补好后继续识别与勾选。已经收过的候选显示「查看已有」并允许追加出处。 [已存在的原文与候选](../../apps/desktop/src/components/capture/source-dialog.tsx) · [收集来源模型](../../apps/desktop/src-tauri/src/capture_source.rs)

| 用户想留的对象 | 建议主操作 | 保存结果 |
| --- | --- | --- |
| GitHub 仓库 | **在 GitHub 上 Star** | GitHub Star 与本机资料库同步入库，挂接出处和备注。 |
| 仓库中的 `SKILL.md` | **加入资料库** | 按仓库与文件路径保存本机 Skill，显示所属仓库的 Star 状态。仓库 Star 作为独立动作。 |
| X 长文、微信公众号文章、抖音视频或普通网页 | **稍后读** | 本机阅读条目，保存原链接及取得的正文、摘录或字幕，并能关联工具。 |

### 从收集箱直接 Star

1. 仓库行显式展示「在 GitHub 上 Star」，显示当前连接账号。已经在资料库时提供「查看资料库」，并展示来源关联结果。用户点击后按当前账号和仓库合并并发操作，复用现有的认证和 Star 请求。GitHub 对细粒度令牌要求 `Starring` 写权限和 `Metadata` 读权限。 [GitHub Star API](https://docs.github.com/en/rest/activity/starring?apiVersion=2022-11-28#star-a-repository-for-the-authenticated-user)
2. Star 成功后，获取该仓库的元数据，按真实仓库 ID 增量写入资料库，保留出处和备注。完成后条目退出「待处理」，可直接点开资料库详情。单仓更新用仓库 upsert，全量 Stars 扫描继续负责取消 Star 的对账。 [资料库写入](../../apps/desktop/src-tauri/src/storage.rs#L815) · [全量同步对账](../../apps/desktop/src-tauri/src/lib.rs#L4473-L4510)
3. GitHub 已成功而本机还待写入时，持续显示「已 Star，待同步」，重试核对远端后补本机入库。权限或网络失败时，将原因和重试入口留在原条目。应用重开后可恢复未完成的入库，笔记和出处按同一条记录维护。
4. 入库后复用新增仓库的 README 跟进、规则归类和 AI 任务队列。界面区分已入库、等待整理与整理完成。AI 执行沿用用户的开关和每日额度，零额度时可照常浏览资料。 [新增仓库任务](../../apps/desktop/src-tauri/src/card_handler.rs#L335) · [额度约定](../PRODUCT.md)

## 后续版本的阅读回顾与教程

优先支持手动分享、粘贴链接和补正文或字幕。沿用 `/v1/capture` v2 承接外部投递和幂等重试。手机端可接路线图里的飞书收件处，电脑下次启动时拉取。只有链接时显示「待补正文」或「待补字幕」，有了内容再生成带出处的建议。旧收藏可从平台提供的导出文件或已有链接清单分批预览、去重和导入。Fox 已保存的帖子来源可以直接选择「稍后读」。 [接口契约](../ARCHITECTURE.md) · [离线收件计划](../ROADMAP.md)

**回顾放在「今日」。** 用户可选每周回顾。应用打开时补做到期的一轮，每次推荐 3–5 条新收或待复习的资料，显示推荐理由和已有摘录。用户可延后、看原文、标记已用或为选中的内容生成草稿。开启「每周自动起草」时，可在用户设置的 AI 额度内生成待确认的草稿。基础回顾可以用已有标题、摘录和人工标记组成。用来源内容版本和产物类型防止重复生成，保留用户改过的版本。 [Reader 回顾](https://docs.readwise.io/reader/docs/faqs/daily-digest) · [Hermes 每周摘要](https://github.com/winchxyz/hermes-x-bookmarks#what-it-does)

**输出要能用在下一步。** 普通资料可以形成一条要点和一个练习。工具教程可生成包含适用版本、准备条件、操作步骤、验证方法与原文引用的草稿。由用户确认「这是哪个工具的教程」后，资料库在工具详情展示「相关教程」，文章详情可以回到工具。单纯提到某个项目的内容可以保留为出处。可确认的内容用具体原文或视频时间点作证据，缺项标为「待核实」。草稿可编辑，也可导出 Markdown 或加入现有交接单。 [资料库出处实现](../../apps/desktop/src-tauri/src/library_view.rs#L543-L587) · [交接单说明](../PRODUCT.md)

## 邻近逻辑需要一起核对的地方

| 问题 | 源码表现 | 建议 |
| --- | --- | --- |
| **失败数字容易误解** | 页签的「失败」统计收件处理状态 `status`。读取文章失败写的是 `fetch_status`，所以抓取报错可以出现在「待处理」里，失败页签仍显示 0。 | 内容读取状态单独显示「读取失败 · 可补正文」，支持筛选或重试。待处理和入库状态继续反映用户对该条材料的决定。 [页签统计](../../apps/desktop/src-tauri/src/inbox_view.rs#L251-L276) · [读取失败写入](../../apps/desktop/src-tauri/src/inbox_fetch.rs#L2621-L2634) |
| **已有的 `ready` 条目缺少可见入口** | 前端把 `ready` 显示成「待处理」，待处理查询仅包括 `pending`，可见页签为待处理、失败和已归档。 | 升级时明确历史条目的去向。需要继续处理的纳入待处理，已正式入库的进入已入库视图，计数按相同条件计算。 [现有页签](../../apps/desktop/src/lib/capture-view.ts#L119-L133) · [查询条件](../../apps/desktop/src-tauri/src/inbox_view.rs#L115-L135) |
| **教程子页面可能按仓库合并** | 普通 GitHub 链接的去重键会归一为仓库根地址。专门的来源地址和部分 Skill 文件已有保留子路径的处理。 | 仓库按仓库身份去重，教程按页面地址保存，Skill 按文件路径保存。预览分类应保留 Issue、README 和文档页的具体位置。 [仓库归一逻辑](../../apps/desktop/src-tauri/src/capture.rs#L362-L378) · [来源与 Skill 路径处理](../../apps/desktop/src-tauri/src/capture.rs#L123-L207) |
| **GitHub Star 状态与本机保留状态耦合** | Stars 同步会把取消 Star 的仓库标为已移除。资料库主要读取 `active` 仓库，这与截图上「已从资料库隐藏」的提示一致。 | 统一资料库后独立记录 GitHub Star 和本机保留。用户明确收录的资料、教程和试用记录可以继续从本机检索，归档动作整理的是收集箱。 [同步处理](../../apps/desktop/src-tauri/src/lib.rs#L4496-L4521) · [资料库筛选](../../apps/desktop/src-tauri/src/library_view.rs#L110-L118) |

## 交付顺序与验收

| 建议阶段 | 可复验的结果 |
| --- | --- |
| **近期完成收集与 Star 入库** | 粘贴包含两个仓库和一个 Skill 的 X 聚合帖，能挑选想收的候选。两篇原帖推荐同一候选时，资料库保存一条工具和两个出处。仅当用户点「稍后读」才生成阅读条目。点击 Star 后无需手动同步，故障重试可补完单条入库，重复操作产出一条工具和一份待整理任务。 |
| **统一资料库之后接稍后读和教程** | 一篇文章或视频可以用链接加正文、摘录或字幕保存。两篇同仓的教程可分别查到，且能回到关联工具。取消 GitHub Star 后，本机明确保留的教程和资料仍可查看。 |
| **再交付每周回顾和可用产物** | 模拟应用离线一周后启动，只呈现到期的一轮回顾。能从一篇教程保存一张有出处、可编辑的操作卡并导出 Markdown。零额度时可打开原文和人工摘录，用户编辑过的卡片可再次找到。 |

已有直贴 Skill 与 Unix 只读备份权限的修复可同时验收。近期相关界面问题记录了收集页显示来源与保存值不一致。 [Skill 修复提交](https://github.com/xiexiuyu-blip/GitHub-Stars-AI-Tools/commit/88ec87e42413caf6ecc699ba6b41d3f6a8832a46) · [前端评审记录](https://github.com/xiexiuyu-blip/GitHub-Stars-AI-Tools/blob/1ddf84622575b6da18004d38dcd6d465342e9ec5/docs/reviews/2026-11-29-frontend-and-references.md)
