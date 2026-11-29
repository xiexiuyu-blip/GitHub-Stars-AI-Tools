# 前端评审与同类工具参考

记录日期为 2026 年 11 月 29 日。前端基准为 `main@917d13e`，问题与改进建议供评估和排期。使用隔离 Chromium、生产构建及项目测试夹具，验证默认窗口 `1280×820` 和最小窗口 `720×560`。该基准构建成功，已有 25 条浏览器验收全部通过。下面使用独立操作步骤复现窄窗、键盘和首屏资源问题。 [基准提交](https://github.com/xiexiuyu-blip/GitHub-Stars-AI-Tools/commit/917d13e7d48a6abf20568ea8b6d3edff455fa5a2) · [窗口配置](../../apps/desktop/src-tauri/tauri.conf.json#L14-L22) · [隔离验收入口](../../tools/dev-ui/README.md)

## 前端实测问题与复验要点

建议先看「找方案」与「资料库」。这两项影响最小窗口里的查看、选择和交接。

### 1. 找方案的候选列表与交接单在窄窗下难以操作

- 将窗口设为 `720×560`，在「找方案」用测试夹具搜索「制作封面」。结果生成后先停留在页面顶部，随后滚动到交接单。
- 夹具返回 4 条候选并预选 2 条，列表内部滚动区只有 **19 px** 高。首屏无法看全一条候选，「复制交接单给 AI 助手」也在首屏下方。同组数据在 `1280×820` 下的列表区为 310 px。 [窄窗截图](assets/2026-11-29/solve-720x560.png) · [结果布局](../../apps/desktop/src/pages/v2/solve.tsx#L399-L443)
- 窄窗候选区可随内容展开，使用一个主滚动区域。底部可固定「已选 N 个 · 查看交接单」，费用提示首屏显示摘要并可展开。复验时确认能完整查看、勾选候选，并在交接单生成后找到复制操作。也要覆盖生成中、失败与切换格式时的复制状态。 [交接单操作](../../apps/desktop/src/pages/v2/solve.tsx#L446-L505)

### 2. 资料库的键盘打开、返回与焦点恢复

- 在 `720×560` 打开「资料库」。离开搜索输入后用 `↑` / `↓` 选中工具并按 Enter，再用鼠标打开一条工具，查看「返回」的位置及返回时的焦点。
- 方向键会移动选中项，Enter 未打开详情。用鼠标打开后，「返回」在首屏下方。点击返回列表后，焦点落在页面根节点。 [详情截图](assets/2026-11-29/library-detail-720x560.png) · [列表键盘逻辑](../../apps/desktop/src/hooks/use-list-keys.ts) · [打开详情逻辑](../../apps/desktop/src/pages/v2/library.tsx#L595-L598)
- 给列表条目可聚焦的打开操作，让 Enter 打开详情。窄窗的「返回」可放在详情顶部，返回时恢复原条目的焦点和滚动位置。复验时只用键盘完成选中、打开、返回并继续下一条。 [条目组件](../../apps/desktop/src/components/library/item-row.tsx) · [详情组件](../../apps/desktop/src/components/library/item-detail.tsx)

### 3. 收集页显示的来源和保存的来源不一致

- 在测试夹具中打开「收集」，粘贴 `https://x.com/fixture/status/42`，等预览出现后观察「来源」，再点「加入收集箱」。
- 界面显示「微信群」，发给保存命令的 `sourcePlatform` 为 `x`，`sourceContext` 为 `X`。用户看到的来源会与保存结果不一致。 [来源截图](assets/2026-11-29/capture-source-720x560.png) · [识别与保存逻辑](../../apps/desktop/src/pages/v2/capture.tsx#L222-L247)
- 识别出 X 原帖后可显示「已识别为 X」。普通正文和需要人工指定的平台继续提供选择，看到链接的群聊或论坛可写入备注。复验时对照 X 链接、含 X 链接的正文和普通文本，核对预览和保存两处来源。 [输入组件](../../apps/desktop/src/components/capture/paste-card.tsx)

### 4. 设置分类在窄窗下被截断，页内跳转落在中段

- 在 `720×560` 打开「设置」，查看分类名称。进入「AI 设置」，滚到「去设置自动整理」并点击。
- 「账号与同步」「备份与导出」「外观与关于」等标签被截断。跳转后滚动容器仍位于约 413 px 的位置，「自动整理」标题在视口上方。 [分类截图](assets/2026-11-29/settings-tabs-720x560.png) · [跳转截图](assets/2026-11-29/settings-jump-720x560.png)
- 窄窗分类可用三列两排。切换分类时定位到目标标题，键盘操作后将焦点移到相应位置。复验时在最小窗口读到完整分类名称，从已滚动页面跳转也能看清目标标题。 [设置导航与分区](../../apps/desktop/src/pages/settings/index.tsx#L24-L65) · [AI 设置中的入口](../../apps/desktop/src/pages/settings/ai-section.tsx#L464-L471)

### 5. 首页图标字体占用较多首屏资源

- 用生产构建新开隔离浏览器上下文，进入「今日」并等待字体就绪，查看资源记录。按 `PerformanceResourceTiming.encodedBodySize` 比较首屏字体文件和资源总量。
- 本次测得 Material Symbols WOFF2 为 **1,137,516 字节**，占首屏资源响应体 **2,092,139 字节**的约 **54%**。统计来自隔离测试服务器的响应，提供体积基线。 [首页字体加载](../../apps/desktop/src/main.tsx#L5-L16)
- 可按实际使用的图标做字体子集，覆盖导航、设置、收集与交接单中的动态图标。用同一测量条件复测体积和字体就绪时间，再检查断网时图标和界面是否正常。 [图标显示规则](../../apps/desktop/src/styles/design-system.css#L8-L33)

### 已提交的关联修复

直贴 `SKILL.md` 按文件路径收集以及 Unix 只读备份恢复权限两项已有修复提交，供本地确认。该修复分支的 GitHub CI 四项检查已通过。 [修复提交](https://github.com/xiexiuyu-blip/GitHub-Stars-AI-Tools/commit/88ec87e42413caf6ecc699ba6b41d3f6a8832a46) · [CI 结果](https://github.com/xiexiuyu-blip/GitHub-Stars-AI-Tools/actions/runs/46198967524)

## 同类工具与改进候选

调研核对了项目账号 `xiexiuyu-blip` 的 618 个公开 GitHub Stars，并通过 GitHub 搜索补充了同类项目。功能与界面判断依据项目公开 README、官方文档和截图。Fox Stars Lab 已有中文理解卡、任务匹配和三种格式的交接单，可以接在收集和对比后面。 [公开 Stars](https://github.com/xiexiuyu-blip?tab=stars) · [产品说明](../PRODUCT.md) · [开发路线图](../ROADMAP.md)

### 项目账号已收藏的同类工具

**Starcat 和 GithubStarsManager 是最直接的产品对照。** 同源上游 `xingranya/GitHub-Stars-AI-Tools` 适合做技术对照。

| 已收藏的项目 | 已有做法 | 值得借鉴的部分 | 项目资料 |
| --- | --- | --- | --- |
| **Starcat**（MIT，macOS） | 三栏组织分类、列表、详情。GitHub Stars 可以选入本机知识库，搜索结合 FTS5 与向量，问答引用能回到证据片段。官方安装渠道的部分能力采用 Pro 授权。 | 在资料库详情里保留可直接打开的证据。用过滤条件保存「待试」「来自 X」等常用视图。统一资料库时让用户看得出条目来自 GitHub Star、手动收集还是本机盘点。 | [项目](https://github.com/starcat-app/Starcat) · [主界面截图](https://github.com/starcat-app/Starcat/blob/main/main.webp) |
| **GithubStarsManager**（MIT） | 支持粘贴文本后预览并批量 Star，卡片有「Find similar」，支持发布订阅和当前系统安装包筛选。向量相似功能的文档采用 Cloudflare Vectorize。 | 详情页增加「找类似」。优先在本机库给候选，逐项给出命中理由。给「想试／在用」条目增加按需关注的更新提醒。 | [核心功能](https://github.com/AmintaCCCP/GithubStarsManager#key-capabilities) · [资料库截图](https://github.com/AmintaCCCP/GithubStarsManager/blob/main/assets/readme/screenshots/repo.png) |
| **GitHub-Stars-AI-Tools**（同源上游） | 上游 README 展示 SQLite 与 zvec 的本地向量召回、命中字段、README 片段及相似仓库发现。 | 优先评估上游的候选召回与证据展示。用 Fox 的现有检索样本对照迁入效果，再扩展到 Skill 和 MCP。 | [上游 README](https://github.com/xingranya/GitHub-Stars-AI-Tools) · [AI 搜索截图](https://github.com/xingranya/GitHub-Stars-AI-Tools/blob/main/docs/images/ai-search-filtering.png) |
| **Karakeep**（AGPL-3.0，可自托管） | 浏览器扩展、手机端、REST API 共用书签库，支持链接、笔记、图片、PDF，提供规则、批量操作、全文与语义搜索。 | 浏览器当前页、剪贴板和手机投递走同一个收件模型。先保存原始资料，再对候选执行批量确认，自动标签可做成建议。 | [功能说明](https://github.com/karakeep-app/karakeep#features) |
| **hermes-x-bookmarks**（MIT） | 通过用户授权的官方 X API 增量读取书签，文档覆盖长帖、Thread 和 Article，并导出带原文的看板与每周摘要。接入需要用户自己的 X 应用及 API 用量预算。 | 借鉴「增量收件 → 保留原文和原地址 → 按用途标记 → 回看」流程。现有 `/v1/capture` v2 可承接外部采集结果。 | [项目与接入条件](https://github.com/winchxyz/hermes-x-bookmarks) · [看板截图](https://github.com/winchxyz/hermes-x-bookmarks/blob/main/docs/media/board.png) |
| **Skills Manager**（MIT，Tauri／Rust／SQLite） | 中央 Skill 库、按客户端查看实际全局或项目目录、来源筛选、预览 `SKILL.md` 和上游差异。卡片底部用客户端图标呈现分布。 | 一个 Skill 可以关联多个本机安装实例。默认展示用途与来源，展开再看「Codex 全局已发现」「Claude Code 项目已发现」及检查时间。 | [项目](https://github.com/xingkongliang/skills-manager#features) · [资料库截图](https://github.com/xingkongliang/skills-manager/blob/main/assets/demo/library.png) |
| **Skills Hub**、**CC Switch**（MIT） | Skills Hub 按任务组织可挑选的技能集合。CC Switch 文档用矩阵标明各客户端对 MCP、Skill 和提示词的支持差异。 | 用「按任务挑选」承接发现页。对比卡里的「维护者声明支持」和「本机已发现」各有证据，用户可以一眼看出来。 | [Skills Hub 界面](https://github.com/qufei1993/skills-hub#preview) · [CC Switch 支持矩阵](https://github.com/farion1231/cc-switch#supported-features-by-tool) |
| **anbeime/skill**（公开目录） | 中文场景精选与 GitHub 自动索引并存，有在线检索及 JSON、CSV 导出。 | 中文场景词可作为扩展候选的入口。卡片显示来源目录与原仓库，能力与维护状态回到原仓库核对。 | [目录说明](https://github.com/anbeime/skill#核心特性) |

### 另外值得参考的产品与接口

| 参考 | 可复用的交互或数据设计 | 项目资料 |
| --- | --- | --- |
| **Linkit**（MIT，本机优先书签工具） | `⌘K` 支持关键词和语义切换，也能直接粘贴 URL 保存。Fox 已有 `⌘K`，可在检测到粘贴内容时给出明确的「收集这个链接」动作，省掉切页。 | [项目](https://github.com/blue-idea/linkit) · [快捷搜索截图](https://github.com/blue-idea/linkit/blob/main/ui/screenshot/spotlight.png) |
| **Linkwarden / SingleFile**（AGPL-3.0） | Linkwarden 把网页链接和保存的 HTML、PDF、截图关联，并支持阅读标注及导入 SingleFile 快照。Fox 可先给已收正文加保存时间、来源链接和本地导出，完整页面附件放到后续。 | [Linkwarden 功能](https://github.com/linkwarden/linkwarden#features) · [SingleFile](https://github.com/gildas-lormeau/SingleFile) |
| **Better GitHub Stars Manager**（MIT，浏览器扩展） | 在 GitHub Stars 页面就能搜索、加标签、记笔记。Watch 跟踪项目变化，Cubby 有整理结果预览。Fox 可参考「在浏览时先收」和「建议确认后批量落库」的界面。 | [项目](https://github.com/izumi0uu/better-github-stars-manager) |
| **Vercel Skills / Agent Skills 规范** | Vercel 的 CLI 提供发现与已装列表，Agent Skills 规范定义 `SKILL.md` 的 `name` 和 `description` 等元数据。适合用公开目录补候选，随后打开原仓库核对具体文件。 | [Vercel Skills](https://github.com/vercel-labs/skills#other-commands) · [Agent Skills 规范](https://agentskills.io/specification) |
| **MCP Registry / OpenAlternative** | MCP Registry 提供规范化的服务器名、版本和发布元数据及分页接口。OpenAlternative 的公开策展目录可作为按用途反查替代项的交互参考。 | [MCP Registry 接口](https://github.com/modelcontextprotocol/registry/blob/main/docs/modelcontextprotocol-io/registry-aggregators.mdx) · [OpenAlternative 目录](https://github.com/piotrkulpinski/open-source-alternatives) |

### 收集与选型怎么落到现有界面

#### 把「收原文」和「确认候选」串成一次操作

Fox 主分支已能保存纯文本、补贴 X 正文、全选当前未关联的可处理候选，并反馈新收与关联出处的数量。处理聚合帖时，可在现有「全选」旁加「只选新候选」，并让「已收」状态能直接打开对应的收集箱或资料库条目。下一步让 `⌘K` 的「收集」动作直接打开预览。宽窗左侧看原文、右侧挑候选，窄窗切换页签时保留勾选。 [现有候选弹窗](https://github.com/xiexiuyu-blip/GitHub-Stars-AI-Tools/blob/917d13e/apps/desktop/src/components/capture/source-dialog.tsx) · [Linkit 快捷入口](https://github.com/blue-idea/linkit/blob/main/ui/screenshot/spotlight.png)

外部投递沿用 v2 接口。提交原帖链接、正文、平台与投递编号，同一投递重试沿用编号，后续更新用新的事件编号。手机端先接路线图里的飞书收件处，桌面上线后拉取。同一个 Skill 出现在不同帖子时，把出处都关联到该条目。原帖取不到时继续提供「补贴正文」。 [投递接口契约](https://github.com/xiexiuyu-blip/GitHub-Stars-AI-Tools/blob/917d13e/docs/ARCHITECTURE.md) · [飞书收件路线图](https://github.com/xiexiuyu-blip/GitHub-Stars-AI-Tools/blob/917d13e/docs/ROADMAP.md#L34-L46)

#### 找类似先回答「我是不是已经有了」

把 Skill、MCP 和仓库工具放进资料库现有的类型筛选。Skill 的身份可用 GitHub 仓库稳定 ID 加仓库内目录，提交或标签作为版本证据。同名异源分别成条目，内容接近时提示用户核对。从当前 `local_scan.rs` 的只读盘点起步，先把 Codex 与 Claude Code 的客户端、全局／项目范围和检查时间显示清楚。公开目录建议放进「发现」或搜索结果的外部来源分组。 [当前本机盘点](https://github.com/xiexiuyu-blip/GitHub-Stars-AI-Tools/blob/917d13e/apps/desktop/src-tauri/src/local_scan.rs) · [Skills Manager 界面](https://github.com/xingkongliang/skills-manager/blob/main/assets/demo/library.png)

从详情页点「找类似」，用名称、用途、产物与 README 或 `SKILL.md` 摘录找同类。本机已有或已收的结果优先展示，可主动查公开目录。搜索顺序把任务的硬条件放在前面，例如交付格式、客户端、是否能离线。相关性相近时，再参照试用结论、维护时间与星数。首屏只露「对比」和「加入当前方案」，原文、依赖与其他操作放在详情。 [现有找方案](https://github.com/xiexiuyu-blip/GitHub-Stars-AI-Tools/blob/917d13e/docs/PRODUCT.md) · [GithubStarsManager 相似搜索](https://github.com/AmintaCCCP/GithubStarsManager#vector-semantic-search)

#### 用已收藏的两款 PPT Skill 对比

假设任务是**写一份中文汇报，交给同事在 PowerPoint 里继续编辑**。两款 Skill 都在该账号的公开 Stars 里。

| 要看的字段 | Dashi PPT Skill | 归藏 PPT Skill |
| --- | --- | --- |
| 主要交付 | 浏览器可编辑的 HTML，支持导出可编辑 PPTX 与 PDF | 单文件 HTML 横向演示，内置演讲者视图 |
| 更适合的任务 | 汇报材料交接给同事继续改 | 浏览器直接演示、排练和控制播放 |
| 需要提前核对 | README 说明 PPTX／PDF 导出依赖 Chrome、Chromium 或 Edge | 打开浏览器即可演示 HTML，PPTX 需另做转换 |
| 证据 | [项目导出说明](https://github.com/chuspeeism/dashi-ppt-skill#导出) | [项目演讲者模式及 FAQ](https://github.com/op7418/guizang-ppt-skill#演讲者模式) |

这个任务可以把 Dashi 排在前面，并明确展示「支持可编辑 PPTX」和导出依赖。换成「浏览器上台演示」，归藏的演讲者模式更贴题。Fox 可以把这条选择理由和用户自己的试用备注写进现有交接单。客户端是否已装由本机盘点给出，文档缺项显示「待核实」。 [大师 PPT README](https://github.com/chuspeeism/dashi-ppt-skill) · [归藏 PPT README](https://github.com/op7418/guizang-ppt-skill)

### 版本优先级

| 建议排期 | 交付范围 | 可以直接验收的结果 |
| --- | --- | --- |
| **v2.2 小步补齐收集** | `⌘K` 快速收件，统一「原文与候选」预览，新增／已收状态可操作。随后试通一个飞书收件处。 | 粘贴 X 聚合帖后能一键选中新的候选，点已收候选可看原记录。两帖引用同一 `SKILL.md` 时显示一条资料和两个出处。桌面重开后收到离线投递，重试能识别同一投递。 |
| **v2.3 先交付能力库与本机对比** | Skill、MCP 实体与安装实例，优先盘点 Codex 和 Claude Code。资料库详情加「找类似」，支持 2–3 个候选并排、试用备注和交接单。 | 同仓不同路径可分别查到，同一共享安装能识别为一个能力。用上面的 PPT 任务验证排序、引用和试用记录。离线时同样能查已有条目。 |
| **跑通后扩展发现与复盘** | 接入可核对出处的公开目录，给「想试／在用」条目加按需更新提醒，在「今日」展示新增待确认与已关注变更。优先支持保存常用筛选和导出原文快照。 | 外部候选点开可到原仓库，可按客户端与产物过滤。更新只在相应条目和「今日」显示，可打开版本说明。 |

如果在收集方向先做一个小功能，优先做**收集预览里的「只选新候选」和「查看已收条目」**。这能把翻找已有记录的操作留在当前预览里，也为后续能力库留下按文件路径整理的 Skill 与出处。 [现行收集路线图](https://github.com/xiexiuyu-blip/GitHub-Stars-AI-Tools/blob/917d13e/docs/ROADMAP.md#L34-L58)
