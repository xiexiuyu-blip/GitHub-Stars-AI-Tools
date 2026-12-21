# Fox Stars Lab 代码与技术架构

**一套桌面应用，按业务拆模块。** React 处理交互和页面状态，Tauri 按权限开放命令，Rust 执行业务规则和外部调用，SQLite 保存资料。一次开发可改其中一小块、单独测试，用户仍只安装一个应用。当前没有独立部署各模块的需求。

入口与权限的历史盘点基于 `92363bd`（迁移 041）；ARCH-03.3 的改前存储基线为 `f177503`（迁移 043）。按[路线图](ROADMAP.md)区分旧标签、开发主线和本机包。[测试计划](TEST_PLAN.md)定义验收，[交接指南](HANDOFF.md)说明环境与排错。无账号收集见[归属方案](plans/next-cycle.md#ownership)。

## 一、现有运行路径

应用用 Tauri 2 封装 React 19、TypeScript 6、Vite 8、Tailwind CSS 4 前端，后端是 Rust 和 SQLite。构建使用 Node.js 24 及以上版本、pnpm 11，具体版本见 [package.json](../package.json)。根构建会编译 [TS 工作区](../tsconfig.packages.json)，桌面应用的实际数据操作由 Rust 负责。正式 SQL 在 [packages/storage/migrations/fox](../packages/storage/migrations/fox/)，上层 [TS 迁移清单](../packages/storage/src/migrations.ts) 只列另一组旧文件。排查某条实际查询时，从页面调用追到 Rust 命令及其 SQL。

```mermaid
flowchart LR
  App["App 与 WorkspaceProvider"] --> Hook["useStarsWorkspace"]
  Hook -->|"sync_github_stars"| Sync["commands/sync 同步编排"]
  Sync --> GitHub["github.rs"]
  Sync --> Snapshot["repository_snapshot 仓库身份和快照"]
  Capture["收集箱单仓 Star 或补本机"] --> Inbox["commands/capture_inbox"]
  Inbox --> Snapshot
  Snapshot --> DB[(SQLite)]
  Snapshot -->|全量同步后| Follow["durable_followups 抓 README、排队、归类"]
  Follow --> DB
  DB --> Jobs["jobs.rs 认领整理"]
  Jobs --> Cards["card_handler 与 card_pipeline"]
  Cards --> DB
  Pages["今日、资料库"] -->|"get_today_view / list_library_view"| View["library_view.rs"]
  View --> DB
  Solve["找方案"] --> SolveRs["solve.rs"]
  SolveRs --> DB
  Cmd["命令面板"] --> V2["v2_ops.rs"]
  MCP["只读 MCP 原型"] --> HTTP["local_api.rs"]
  HTTP -->|"GET /v1/search"| Public["local_api/readonly 公开字段"]
  HTTP -->|"POST /v1/capture"| V2
  Public --> DB
  V2 --> DB
```

上图只列同步与查询主线。同步完成后，旧工作区刷新和当前页面重读是两条独立路径。这也是排查“同步成功但画面没变”的起点。

### 前端入口

路径相对 [apps/desktop/src](../apps/desktop/src)。页面按需加载，顶栏和工作区状态随应用存续。

| 用户动作 | 入口与状态归属 |
|---|---|
| 启动、连接、手动或自动同步 | `App.tsx`、`providers/workspace-provider.tsx`、`hooks/use-stars-workspace.ts`。欢迎页还会调用缺失 README 下载流程 |
| 查看今日、筛选资料库 | `pages/v2/{today,library}.tsx` 各自管理请求、列表及详情。`lib/{library-filters,library-session,library-range}.ts` 管筛选、会话恢复和分页。`hooks/use-library-reading.ts` 处理两页的阅读状态回执 |
| 快搜、找方案、生成交接单 | `components/command-palette.tsx`、`pages/v2/solve.tsx`、`lib/{solve-view,solve-draft,solve-result,solve-selection,solve-pack-state,codex-prompts}.ts` |
| 发现和收集 | `pages/v2/{discover,capture}.tsx` 与同名组件目录，展示规则在 `lib/{discover-view,capture-view}.ts` |
| 配置、整理和恢复 | `pages/settings/` 六个页签，`hooks/{use-settings,use-ai-automation,use-regenerate}.ts`、`lib/automation-view.ts` |
| 追踪命令 | 先查 `lib/{api,contracts}.ts`，再查页面、组件和 Hook 里直接使用的 `invoke`、`listen`，包括 `task-progress` 和 `ai-stream` |

### Rust 入口

路径相对 [apps/desktop/src-tauri/src](../apps/desktop/src-tauri/src)。从 `lib.rs` 的 `generate_handler!` 追到具体域，再进入原业务实现。IPC 请求与返回结构随命令存放；`events.rs` 管任务进度和 AI 流的序列化与发送，`background.rs` 管 FIFO 和失败回报。命令负责在原位置发通知，不由启动层统一补发。[ARCH-03.4A 命令装配](TEST_PLAN.md#command-assembly)已随 #39 合入 `e5781808`。

| 范围 | 当前代码 |
|---|---|
| 启动与权限 | `main.rs` → `lib.rs::run`。先执行 `dev_guard.rs` 的身份检查与待恢复处理，再安装额度保护、启动后台工作。凭据由 `auth.rs` 处理 |
| 存储与备份 | `storage.rs` 保留入口，查询与事务由 [`storage/` 分域实现](#storage-parameterized)。改前 `execute_sqlite` 在进程内解释 `.mode json/list`，并非系统 `sqlite3`。建库升级仍归 `db/migrations.rs`，整库备份与恢复仍归 `backup.rs` |
| 同步与资料库 | `commands/sync.rs::sync_github_stars_worker`、`github.rs`、[repository_snapshot](../apps/desktop/src-tauri/src/repository_snapshot/mod.rs)、[durable_followups](../apps/desktop/src-tauri/src/durable_followups/mod.rs)、`readme_follow.rs`、`scenarios.rs`、`library_view.rs`、`repo_facts.rs` |
| 收集与发现 | `capture.rs`、`capture_source.rs`、`inbox_fetch.rs`、`inbox_view.rs` 处理来源和候选。[单仓命令](../apps/desktop/src-tauri/src/commands/capture_inbox.rs)分开显式 Star 和只读核对。`discover*.rs`、`rankings_live.rs`、`ranking_query.rs`、`community.rs`、`web_fetch.rs` 处理榜单、搜索与联网 |
| 整理与计费 | `spend_contract.rs` 产生预览和收据，`jobs.rs` 认领和恢复任务，`card_handler.rs` 入队并调用 `card_pipeline.rs`，`card_view.rs` 处理展示。`ai.rs` 对接服务，`spend_guard.rs` 保护队列外请求 |
| 检索与交接 | `v2_ops.rs` 服务命令面板等入口，外部只读检索走 `local_api/readonly.rs`，`solve.rs` 本地匹配，`solve_rerank.rs` 可选 AI 精选，`local_scan.rs` 只读盘点，`packs.rs` 与 `pack_guard.rs` 生成并校验交接单。向量相关实现位于 `embedding*.rs` 和 `vector_index.rs`，未统一接入这些查询入口 |
| 版本提醒 | [前端状态](../apps/desktop/src/providers/trial-notice-provider.tsx) → [原生命令](../apps/desktop/src-tauri/src/macos_notice.rs) → [构建时来源](../apps/desktop/src-tauri/src/macos_notice/source.rs)。GitHub 发布来源、按平台选包与网络回退见[发布方案](release/macos-trial-notice.md#network) |

## 二、从一次故障理解拆分顺序

以“新收藏出现了，中文说明一直没有”为例。`sync_github_stars_worker` 拉完分页后，由 `repository_snapshot::finish` 提交收藏及待办，先发出入库事件。`run_post_sync_steps` 通过 `PostSyncFlow::resume_pending` 续做，随后刷新其余 README。前端按入库和归类事件刷新当前页，命令返回再补漏。旧工作区的全量读取是另一条路径。

| 观察到的现象 | 先查哪里 | 现有恢复能力与缺口 |
|---|---|---|
| 顶栏已更新，今日或资料库仍显示旧数 | 比对 `refreshRepositoryWorkspace` 与页面的 `reloadKey`、`queryKey`、`listReloadKey` | 核对 `publishCommit` 接受的账号与请求号、入库及归类事件、页面是否读取并应用最新结果 |
| 新收藏抓取过程中直接退出，重开后缺卡 | 查 `durable_followups::store::progress` 和对应 `ai_jobs` | 有待办时，启动或同步按未完成步骤续做。没有待办的旧仓不会因为缺卡自动补排。暂停、账号和额度也可能阻止认领 |
| 点击失败重试没有效果 | 对照 `jobs::recover_running_jobs`、`v2_ops::retry_failed_jobs` 与 `card_handler::organizing_counts` | 前两者只处理已有的运行中或失败任务。缺卡计数包含从未入队的仓库。确认全量整理能补缺，但另有计费授权，不能当作自动恢复 |
| 详情中的整理状态 | 资料库 `useItemProgress` → `get_item_progress`。其他抽屉的 `PendingNote` 仍用 `itemPendingNote` | 资料库以当前项目持久记录和队列为准。全局队列和 `lastReadmeCheck` 只有汇总信息 |

排查时分别核对页面刷新、持久化续做和费用授权。分域时每次迁移一条可验证的业务路径，文件行数仅帮助定位阅读成本。

## 三、目标模块与交付边界

### 大文件从哪里拆

`92363bd` 的 `src-tauri/src` 有 25 个 Rust 文件达到 1,000 行，`src` 中排除 `.test.ts(x)` 后有 1 个 TS/TSX 文件达到此规模。数字包含注释和内嵌测试。例如 `library_view.rs` 的首个测试模块从第 2,000 行开始，`lib.rs` 则到第 7,967 行才出现。拆分先看实际职责和调用，避免为缩短数字而挪走测试。以下为这次盘点的样本。

| 当前文件 | 难维护的原因 | 第一处分界与验证方法 |
|---|---|---|
| `src-tauri/src/lib.rs` · 10,383 行 | 注册命令、同步流程、任务事件和兼容接口放在一起 | 先提取同步用例，让原命令保留签名和权限。给同步注入替身时钟、仓库源和事件接收器，独立验证中断与恢复 |
| `src-tauri/src/storage.rs` · 8,302 行 | 账号、仓库、注解及多种查询写入共用实现 | 从同步写入所需的事务接口开始，分开读模型和有副作用的写入。用同一临时库核对每次提交的关联与数量 |
| `src-tauri/src/library_view.rs` · 6,470 行 | 列表查询、详情出处、阅读写入和今日统计同处一处 | 先隔离出处查询，用同仓多来源、直接收集与仓库改名验证，分页和阅读状态保持不变 |
| `src-tauri/src/ai.rs` · 6,535 行 | 多种模型请求、响应处理和用量相关测试集中 | 改连接测试时先隔离探测请求和结果解析，保留网络、超时、停止和计费断言 |
| `src/hooks/use-stars-workspace.ts` · 1,849 行 | 同步与旧列表、详情、设置、备份共享状态，定位刷新错误要跨页追踪 | 先抽账号与同步结果，当前页拥有查询和选中项。验启动调用次数、切账号、设置计数和单仓重试 |

**推荐照着已有模块改。** 以[收集箱命令](../apps/desktop/src-tauri/src/commands/capture_inbox.rs)为例，身份解析在 [identity](../apps/desktop/src-tauri/src/commands/capture_inbox/identity.rs)，实库与并发用例在[同域测试](../apps/desktop/src-tauri/src/commands/capture_inbox/tests/)。新增行为先固定现有输入输出，把一条业务路径交给有明确名字的模块，原命令只转交参数。接入同一权限和回归套件后再移除旧实现。机械搬动与行为变化分开提交。

每次改造后能否独立测试一个用例、能否从错误追到对应步骤、是否仍有并行的新旧查询，比文件缩短多少更能说明效果。业务计算不应依赖窗口对象。读取与写入各有入口，禁止通过另一个页面的状态间接触发操作。

### ARCH-01　先盘点命令与副作用

先查[同步命令索引](SYNC_COMMANDS.md)。从入口查 `handleSyncStars`、从事件查 `syncCommit`、从存储查实际提交与同名异 ID 风险。索引给出旧版调用、设置自检、README、单仓操作、备份、真实授权与替身测试的边界。

业务命令名单核对见[注册和授权](SYNC_COMMANDS.md#access)。[自动检查](../tools/cards/sync_contract_test.py)比较注册、权限和生成清单，实际窗口能否调用由 `sync-native` 等专项验证。

为每个准备迁移的命令记录调用页或外部调用方、输入输出及错误、读写表、网络与费用、事件、测试。区分当前页面可达、兼容入口、仅测试调用、待核实。先对照静态引用和隔离运行时实际调用，保留动态调用及旧版兼容所需入口。新命令同步更新权限、生成清单和断言，并在隔离原生窗口验证。浏览器替身只能验证前端行为。

### SYNC-01　让当前页知道数据何时变了

手动同步、命令面板和自动同步共用 `handleSyncStars`。窗口为命令提供可选 `requestId`。Rust 在收藏写入完成、开始抓 README 前，通过 `task-progress` 发出 `sync-stars/succeeded`，附上 `syncCommit`（`requestId`、实际写入的 `accountId`、`createdCount`）。前端立即展示新收藏。

新仓规则归类在抓取新 README 之后。补种子和归类各在事务里核对同步账号。只有场景关联新增或删除并提交，才用同一份 `syncCommit` 作为 `sync-scenarios-changed` 的载荷，不等其余 README。重复命中、只改置信度或事务回滚不通知。命令返回的 `scenariosChanged` 只用于补漏。页面按账号和在途请求接收通知，入库、归类两阶段各至多更新一次，迟到事件不能让画面倒退。两次都漏收时直接读取最终状态。提示按已显示的请求号去重。

顶栏和今日共用每个阶段的 `get_today_view`。资料库按原筛选和已展开范围分批重读，每次最多 160 条。场景数字取 `list_library_view` 的联动计数，「偏少」取 `list_scenarios` 按全场景返回的 `thin`，和列表、详情一起显示。读失败保留原内容，点「重试刷新」只重读本地。

`use-view-selection.ts` 在请求列表前记录选择和序号。原项目被挤到下一页时至多补读一页。等列表或详情期间发生改选，新项目若在页外，以原筛选、最新 `selectedId` 和 `limit: 1` 核实。匹配首行或返回 `retainedId` 才保留，移除或不符时改选相邻项或清空。每次等待读取后检查请求和选择是否仍有效。重试相同项目不清除页外标记，加载回原行即撤掉标记。

切换账号作废旧请求。现有查询仍按本地库活跃项目取数，跨账号隔离是 DATA-01 后续候选。请求序号仅在当前窗口有效，新收藏的归类按 SYNC-02 持久记录续做。今日最近 7 天列表仍限 60 条。验收与本地提交见[任务卡](plans/first-cycle.md#sync-01)。

### LIB-01　定位、返回和阅读状态

[命令面板](../apps/desktop/src/components/command-palette.tsx)只在明确点选或用方向键选中后提交项目 ID 和标题。普通回车按关键词查询。[导航](../apps/desktop/src/hooks/use-library-navigation.ts)按连接、账号与请求序号区分每次跳转。先保存[原列表](../apps/desktop/src/lib/library-session.ts)，临时解除筛选。按 `selectedId` 查活跃收藏，目标必须在本页或由 `retainedId` 证实。首次定位及后续同步都核对同一 ID，旧标题未命中时去掉关键词复查一次。项目消失时提示缺失，继续保留 ID，重新收藏后即使在页外也能打开。改选、改词或改筛选会取消原目标。

「返回原列表」恢复筛选、排序、搜索框文字、已展开范围和选择。首读完成前保留原快照，重读中继续记录改选和滚动。跳转前读取可见行 ID 和偏移。窄屏在展开详情、列表隐藏前[保存位置](../apps/desktop/src/hooks/use-library-position.ts)，到列表重新可见时才恢复。优先按可见行对齐，锚点消失时沿用滚动距离。快照只存窗口内存，同账号重新连接也会更换会话。

资料库、今日和找方案抽屉共用[阅读状态](../apps/desktop/src/hooks/use-library-reading.ts)，每个项目单独[排队](../apps/desktop/src/lib/library-reading-queue.ts)。同项依次提交。换页后只有新页面已读到上次发出的值，才可在回执到达前继续写。只认恰好写入一条的成功回执，按提交顺序排除迟到的旧结果。撤销须对应本连接该项最近一次成功操作，跨页再核对实际状态。保存期间点击上次操作的撤销，先等待保存结果。失败时重新显示原撤销，成功时只允许撤销新操作。两种情况都需用户再次点击。

当前抽屉跟随同一项目的确认结果。今日在统计实际显示后才记为刷新完成，切换筛选会补齐未完成的统计。列表收到回执后作废旧读取，使用[原范围查询](../apps/desktop/src/lib/library-range.ts)和 SYNC-01 的选择逻辑，一起更新结果、计数和详情。重读按 80 条一页计算，单次最多 160 条。失败后只重读本地，保留已确认的状态。首开场景仍在等待时若同步刷新失败，结束加载提示并提供重试。实测见[任务卡](plans/first-cycle.md#lib-01)。

### FLOW-01　交接单跟随当前任务

[找方案](../apps/desktop/src/pages/v2/solve.tsx) 分开保存输入和已提交题目。去掉首尾空白后内容不同时，立即收起结果、详情和交接单，作废旧搜索与精选。即使改回原文也需重新提交。搜索回包核对请求序号和整道题，交接单另按搜索轮次、重试次数、格式、日期和完整请求匹配。

[草稿](../apps/desktop/src/lib/solve-draft.ts) 只保存在窗口内存中。搜索中断或失败可以保留输入和人工选择，不能恢复旧稿。当前页同题「找」和失败重试按[选择规则](../apps/desktop/src/lib/solve-selection.ts)核对本次命中与后备候选。只沿用工具 ID 和主次顺序，旧名称仅用于解释缺项。人工选择为空也生效，直接模式单独记录。AI 精选可以调整列表顺序，只有用户还没选择时才能改勾选。命令面板带入或点击示例按新任务初始化。

[会话](../apps/desktop/src/hooks/use-solve-session.ts)持有一份草稿和待带入的问题。今日、资料库和找方案共享这份草稿。断开、账号变更或确认清库时换成新会话，三个页面和命令面板按新会话重新挂载，旧回调只能访问旧草稿。同账号普通刷新不切换会话。详情主动加入已默认勾选的工具也记作人工选择，顺序保持不变。

[工作区](../apps/desktop/src/hooks/use-stars-workspace.ts)在调用开始时记录连接代次。断开后即使连回同一 ID 也会换代。旧连接的 401、断开回执、README 下载后的自动整理和收藏后的同步都要先核对归属。当前连接确实失效时仍断开并清除草稿。已交付的 DATA-01 只验单账号升级与恢复。

今日、资料库和抽屉共用[单工具复制](../apps/desktop/src/hooks/use-item-copy.ts)，与交接单共用[复制顺序](../apps/desktop/src/hooks/use-copy.ts)。仅记录请求顺序，不缓存剪贴板文字。新复制会作废先前的等待，页面卸载、工具变更、问题变更或窄屏收起详情时也会作废。成功、出错和备用文本都在写入或提示前核对。已经交给系统的写入无法撤回。

三种交接单沿用原有 Rust 渲染器和快照。完整要求见 Markdown「这次要做的事」或 JSON `task.problem`。AGENTS.md 的作用是保留文件夹工作规则，其标题用 `problem_title` 摘要。见[任务卡](plans/first-cycle.md#flow-01)和[测试方法](TEST_PLAN.md)。

### SYNC-02　把后续工作与收藏一起记住

**首段已合入 #9**　完整分页交给 [`repository_snapshot::finish`](../apps/desktop/src-tauri/src/repository_snapshot/mod.rs) 校验身份。[`store::commit`](../apps/desktop/src-tauri/src/repository_snapshot/store.rs) 在一次写事务内读旧状态、保留改名前的来源、处理名称冲突、按 ID 写仓库和注释、标记移除并核对结果。实际让出原名的批次将[改名记录](../apps/desktop/src-tauri/src/repository_snapshot/changes.rs)写入同一事务，供[备份恢复](../apps/desktop/src-tauri/src/repository_snapshot/restore.rs)核对。只有提交成功才发收藏通知并交出新增 ID。账号验真写入仍在快照事务之外。[写库顺序和恢复限制](SYNC_COMMANDS.md#writes) 列出旧备份的处理方式。

**第二段后端已合入 #9，单步恢复界面已合入 #10**　[任务卡](plans/first-cycle.md#sync-02-followups)记录改前反例与复跑。IPC 仍使用原命令、请求序号和摘要。提交成功就通知收藏结果，命令在后处理结束后返回。

1. **提交**　[存储](../apps/desktop/src-tauri/src/durable_followups/store.rs)复用 `jobs.type=sync_stars`。`stars-batch:v1:` 每账号记录最近提交和计数。`stars-follow:v1:` 按账号和仓库数字 ID 记录首次新增时的批次与三步进度。[041](../packages/storage/migrations/fox/041_capture_inbox_star.sql) 将旧 `stars-rename:v1:` 回执核对后迁入 `repository_renames` 表，新改名记录随快照写在该表。不可把历史回执当待办执行或清理。
2. **续做**　[启动](../apps/desktop/src-tauri/src/durable_followups/startup.rs)在待恢复备份处理与迁移成功后运行，只有需抓取 README 时才取凭据并验证账号。正常同步由 `PostSyncFlow` 调用同一[逐仓流程](../apps/desktop/src-tauri/src/durable_followups/mod.rs)，即使本次新增为零也能重试。[跨进程按库互斥](../apps/desktop/src-tauri/src/durable_followups/locks.rs)，同一进程只开一轮自动恢复，手动和自动对同一项目互斥，不同项目可并行。文件锁随进程释放，完成状态只以数据库为准。外部等待不占写事务。
3. **进度**　[每一步](../apps/desktop/src-tauri/src/durable_followups/steps.rs)单独复核身份和当前批次，业务写入与进度同事务。`store::progress` 可按账号和 ID 读取 `pending`、`done`、`retry`、`skipped`，后两者附原因。超时可先排队，规则归类等待说明成功或明确缺失。未发出请求的条目不增加失败次数，下轮按实际失败次数优先处理，取消收藏停止未完成项。已有卡片或活跃任务不重复加入。
4. **费用**　新排任务不附单行授权。新仓和 README 补读后的自动排队共用 `stars-card:v1:`。旧同步和导入记录依据仓库身份复核。[授权模块](../apps/desktop/src-tauri/src/durable_followups/authorization.rs)在认领、请求及重试预留前核对账号、活跃状态、暂停和额度。旧全量窗口不覆盖后来入队的自动任务。其预留及实际花费计入日用量，不拖延该轮收尾。全量确认时补排的行用 `scan-card:v1:` 绑定本次开始时间，保留已有单张重做授权。更广的范围冻结和预算规则见 COST-01。
5. **资料库详情**　[第三段](plans/first-cycle.md#sync-02-item)由 `useViewSelection` 保留选择，[进度订阅](../apps/desktop/src/hooks/use-item-progress.ts)只读取可见的一个项目。收到变更时按 ID 合并提示，重开、回前台、同步收尾或手动刷新重新读取。只有进入详情后仍在处理时才在 1.5 秒和 7 秒补读。乱序回执按请求序号丢弃，切换后旧回执失效。说明正文按项目失效，卡片和场景变化只更新选中项。旧抽屉继续使用 `useLibraryDetail`。
6. **单步恢复**　[只读事务](../apps/desktop/src-tauri/src/durable_followups/item/mod.rs)核对当前账号、活跃项目、持久待办、说明、场景、卡片和真实队列。按[命令约定](SYNC_COMMANDS.md#item)复核步骤及版本，同一项不能并发重试。旧项目没有待办时不自动补排。SYNC-02.4 和 CAP-01 共用[双向并发测试](../apps/desktop/src-tauri/src/commands/capture_inbox/tests/concurrency.rs)，核对同一账号互斥及只读补同步。

### COST-01　先明确哪些请求获得了授权

`spend_contract.rs` 由账号、按 ID 排序的候选和现有任务、均值、上一次收据与签发时间生成预览。实际确认在写事务内重算，拒绝过期、重放或替换成员，补排与 `spend-batch:v1:`、`spend-member:v1:` 同事务。控制文件仍记录起止时间。新批次的停止线取原始预计量四倍，旧时段保留兼容口径。授权不覆盖精选和新项目。`spend_settlement.rs` 按任务保存补账数字，恢复失败阻止认领。确认弹窗随 #15 接入，须锁定打开时的预览并按原值显示停止线，不能自动换成后台刷新的值。

### ARCH-02　按实际调用消减旧工作区

`useStarsWorkspace` 同时处理认证、进度、旧仓库分页、标注、推荐和 Gist。账号变化或同步后会刷新旧工作区，其中 `loadRepositories` 循环拉取所有页。今日和资料库又有自己的查询。[ARCH-01 实测](SYNC_COMMANDS.md#reads)记录了三段请求、返回行数与首行可点击耗时。对照时保留相同的 5,001 条样本，允许旧读取减少到零。

完成 SYNC-01 后，将账号、同步、进度订阅从旧 Hook 分离，保留原 Provider 作为过渡接口。旧列表、标注、推荐改成仅由确有需要的界面发起。逐项核对欢迎页、设置、备份导入导出和失败重试。每迁移一组就比较相同操作下的结果及请求量，确认最后一个调用方已经迁移，再删除对应状态、订阅和无用导入。

### ARCH-03　按业务拆分命令和存储

| 目标职责 | 可以做什么 | 先迁移的边界 |
|---|---|---|
| Tauri 命令与本机 HTTP | 解析参数、核验权限、转换响应与事件 | 保留公开命令和路由，`lib.rs` 逐步只负责装配与注册 |
| 同步、收集、检索、整理、备份用例 | 决定事务范围、执行顺序、失败及重试策略 | 先围绕 SYNC-02 提取同步，再按调用清单迁移其他域 |
| 存储访问 | 负责参数化 SQL、行映射和约束 | 写操作接收调用方事务，禁止内部另开连接造成半提交。读操作先迁移简单查询，比较日期、空值、排序和分页 |
| 外部适配器 | GitHub 请求、网页抓取、模型调用、凭据和时钟 | 保留现有网络校验和凭据边界，测试可替换输入，网络等待放在事务外 |

<a id="storage-parameterized"></a>

#### ARCH-03.3　保留存储入口，替换查询与事务实现（已合入 `d5d2962`）

[storage.rs](../apps/desktop/src-tauri/src/storage.rs) 保留 `AppStorage`、库路径和初始化入口，从 `models.rs` 重新导出类型，不改变 `crate::storage` 下的类型路径或原方法签名。这个兼容入口（facade）背后的实现按 [storage/](../apps/desktop/src-tauri/src/storage/) 分工核对：

- 仓库列表、筛选和分页在 `library.rs`，单仓详情及归属核验在 `detail.rs`，标签与注解在 `annotations.rs`。`snapshots.rs` 导出注解和资料库快照；导入仍委派 `repository_snapshot::import`，不另建恢复写入路径。
- 推荐候选与缓存分属 `recommendations.rs`、`recommendation_cache.rs`；仓库搜索与评分分属 `search.rs`、`search_scoring.rs`；向量行与脏队列在 `embeddings.rs`。
- 账号连接状态、README 与 AI 文档的本地存取、统计查询分别归 `accounts`、`documents`、`stats`，不在存储层发网络或模型请求。`schema.rs` 委派既有迁移器，再核对版本标记和所需列，不维护第二份迁移。

**查询。** 数据值（含筛选、分页）用 `rusqlite` 参数绑定；可组合的只有固定谓词、白名单排序或占位符列表。`query_rows(db, sql, params, step, map)` 直接映射类型化行，`rows.rs` 中的内部行结构与公开模型分开，不经显示用的 JSON/list 文本中转。库内原有 JSON 字段仍按原格式读取。

**事务。** [connection.rs](../apps/desktop/src-tauri/src/storage/connection.rs) 的 `self.read` / `self.write` 闭包均接收 `&rusqlite::Transaction`。前者使用只读连接，后者启用外键并以 `IMMEDIATE` 开启写事务。分页的总数与条目、同一份导出快照的各次读取共用读事务；归属校验、批量写入及结果回读共用写事务，不在子步骤重开连接。首次读取注解会补默认行，不能误改成纯读。数据库错误用 `rusqlite::Result<T>.at("具体中文步骤")` 标明失败位置；失败整笔回滚，保留对外业务错误和原有副作用。

<a id="outbound-http"></a>

#### ARCH-03.4B　进程内 HTTP

4B 经 #40 合入 `8278ac7`，未合并冻结草案 #35。相对 `e5781808`，主线四条外部 `curl` 路径已改用进程内 `reqwest`；三域保留各自的请求边界。

| 路径 | 边界 |
|---|---|
| [收集正文 GET、短链 HEAD](../apps/desktop/src-tauri/src/inbox_fetch.rs) | 仅 HTTPS:443，禁代理，手动最多 3 跳。每跳核验全部 DNS 地址，含非公网地址即拒绝；实际连接固定到已验 IP，Host、SNI 和证书校验仍用原域名。 |
| [榜单，移除 curl 回退](../apps/desktop/src-tauri/src/rankings_live.rs) | 沿用基线 `reqwest` 默认跟随重定向；总时限 20 秒、正文最多 2 MB。最终非 2xx 或正文不是严格 UTF-8 时不替换旧快照。 |
| [网页抓取，退役旧 curl 适配器](../apps/desktop/src-tauri/src/web_fetch.rs) | 起点和跳转均须 HTTPS，最多 5 跳；连接 8 秒、全程 20 秒、正文最多 2 MB。授权头仅限 `api.github.com:443`，不跨 origin（含同主机换端口）。 |

[六项验收](TEST_PLAN.md#http-transport)分别核对请求行为、生产路径和公开契约；代码切换不代表 Windows 真机已测。

**Windows x64 的边界。** 平台差异只决定目录、系统凭据存储、原生打开方式、快捷键和发行附件；不改变 IPC、数据库结构或 AI 消费授权。候选安装与资料目录分开，验收身份不能借用正式凭据。构建和桌面验收分别见[安装演练](release/windows-x64.md)。

### FIND-01　统一可查范围与证据

| 现有入口 | 当前查询依据 |
|---|---|
| 命令面板 `palette_search` | 仓库全名、一句话，按星数排序 |
| 本机 API `local_api::readonly` | 当前账号的全名、简介、中文摘要，按收藏时间和稳定 ID 排序 |
| 资料库 `list_library_view` | 全名、简介、一句话、摘要、关键词、话题，多词组合筛选 |
| 找方案 `solve_query` | 加载活跃仓库和场景，按需扫描每份 README 前 60,000 字符，分词、同义词和证据打分，未读取个人试用状态 |

建议先统一账号与来源范围、稳定 ID、可检索字段、分词和命中证据，再分别做快速跳转、筛选分页和任务排序。采用 `search(scope, query, filters, limit) → [{ id, matchedFields, evidence, score }]` 作为内部边界。命令面板、资料库和找方案保留各自的展示规则。本机 API 和 MCP 按许可字段返回，私密笔记、原始正文和本机路径默认不进入外部查询、匹配解释或导出。

先给六条合成资料分别只在上述六个字段之一写入“日报”。现行 SQL 在命令面板、本机 API、资料库分别返回 2、3、6 条。统一后在相同可见范围下比较候选 ID 和命中字段，另测排序、条数上限与私密字段隔离。索引应能从原始资料重建，精确仓库名和离线查询通过后再接入可选向量召回。

## 四、兼容与恢复

- 正式包使用 `com.foxwork.fox-stars-lab` 与凭据服务 `fox-stars-lab`。开发包使用 `com.foxwork.fox-stars-lab.dev` 与 `fox-stars-lab-dev`。开发启动用 `COREPACK_HOME="$PWD/.corepack" pnpm dev:desktop`，自动测试使用临时库、测试替身和合成数据。不得读取正式库、真实钥匙串或令牌文件。
- [现存迁移 001–043](../packages/storage/migrations/fox) 的文件名、内容和 [Rust 登记顺序](../apps/desktop/src-tauri/src/db/migrations.rs)不变。040 记录原文、候选出处和投递去重，042 增加本机收集，043 记录按账号核对的项目身份。ARCH-03.3 不增迁移、不改表或视图；以后确需迁移时只按合并顺序追加并登记。现有迁移器检查版本及名称，在已有库升级前生成并核验备份，全部待执行迁移在同一事务内提交，最后检查完整性。
- 保留 `repositories`、`repo_ai_documents`、`repo_tags`、`annotations` 的公共列和 `v_public_*` 视图。场景种子现按账号查询却用全局 `scn-{slug}` 主键，新增账号会冲突。修复时保留旧 ID 对应关系，联查 `entity_scenarios` 和已保存的筛选。042 的本机收集不依赖已连接账号，不得在存储拆分时改变其归属。
- 保留 `include_str!` 引用的 `docs/rebuild/spec/{ai_card.schema,discover_queries,scenarios_seed,taxonomy_seed}.json` 和 `docs/quality/embedding-golden.json`。移动 Rust 模块时核对相对路径。
- 纯代码调整按业务路径撤回。涉及新表和在途任务时先暂停相关写入，保留账本和待办，优先向前修复。只有在隔离库验证旧程序兼容后才允许切回旧程序。确需恢复备份时，先核对备份后的新增资料、用户标注和费用差异，按[当前恢复说明](HANDOFF.md#rel-01)核对适用步骤，禁止直接删除新表或覆盖账本。

### 单账号恢复范围

039 和 040 升到 CAP-01 的 041 时先用 `VACUUM INTO` 备份，检查完整性和外键。全部待执行版本在同一事务中提交。未知版本、#7 的旧 041 或无法核对的改名回执都会中止。普通升级保留当前授权。用整库备份替换数据库时才撤销授权。

| 数据 | SQLite 整库 | 仓库 Gist v1 | 注解 Gist v1 |
|---|---|---|---|
| 仓库身份、仓库资料 | 恢复备份时状态 | 缺少的仓库建为本地留存，已有仓库保留本机详情 | 仅匹配已有仓库，空库跳过 |
| 笔记、阅读状态、标签 | 恢复 | 恢复匹配项 | 恢复匹配项 |
| 评分、人工编辑的中文卡、README | 恢复 | 无此字段，保留本机值 | 无此字段，保留本机值 |
| 推荐帖、Skill 原链接、收集备注、改名历史 | 恢复该版本已有的记录 | 无此字段 | 无此字段 |
| 已用额度、任务、授权回执 | 保留历史，撤销单张和全量授权，日额度归零 | 无此字段 | 无此字段 |

优先按稳定 ID 对账。旧仓库快照没有 ID 且名称曾换主时拒绝导入，无法确定归属的注解跳过。Gist 导入不触发远端收藏。039 本来没有 040 的原文和候选关联表。

回退先停任务队列、同步及本机写入。保留当前整库快照，核对新增仓库、人工编辑、原始出处、改名记录和已发生费用。用隔离副本确认迁移前备份版本、完整性、外键和关键记录，再恢复对应旧库与代码。用稳定 ID 对照新旧快照补回新增资料，旧结构放不下的关联保留在新快照里。核对用量后再授权。恢复中断保留阶段标记，已替换时只重试撤销授权，禁止再次覆盖当前库。

<a id="local-api"></a>

## 五、本机 HTTP 与外部工具

`local_api.rs` 默认关闭，开启后仅监听 `127.0.0.1:39217`。校验 Host，拒绝含 Origin 的请求，不返回 CORS 头。控制文件 `fox-stars-lab.local-api.json` 保存在应用数据目录，权限为 `0600`。令牌分开轮换。

| 路由 | 授权范围 |
|---|---|
| `GET /v1/health` | 通过来源检查后免令牌，返回能力信息 |
| `GET /v1/search` | 完整令牌或检索专用令牌 |
| `POST /v1/capture` | 完整令牌或收集专用令牌 |
| `POST /v1/usage` | 仅完整令牌 |

API-01 只读接口按当前已连接账号返回最多 20 条。最近更新时间相同无法确定账号，或当前账号已断开时，返回空集。`matchedFields` 只列 `fullName`、`description`、`summaryZh` 中实际命中的字段。先排除带本机路径特征的字段，再计数和分页。保留原有阅读分组和一句话映射。个人笔记、README、收集原文及出处不参与查询。MCP 的 `query` 是调用者输入的回显，结果仍按原字段白名单输出。

[只读 MCP 原型](../tools/mcp/fox-stars-lab-mcp-server.mjs) 通过 stdio 提供检索，先检查本机服务的 `search:read` 能力，使用显式配置的检索专用令牌。[网页剪藏原型](../tools/web-clipper/popup.js) 将当前页面链接、标题和选文复制到剪贴板，用户粘贴到收集页。

收集接口默认走 v1 链接投递。v2 可提供 `text`、`sourceUrl`、`urls` 中至少一项，支持 `sourcePlatform` 和 `sourceContext`。同账号用相同 `idempotencyKey` 重放同一请求应返回相同 `sourceId`，同键不同内容返回 409。响应包含 `created` 和 `duplicateSubmission`。

```json
{
  "schemaVersion": 2,
  "sourcePlatform": "x",
  "sourceUrl": "https://x.com/example/status/123",
  "text": "这一条收集了几个工作流。https://github.com/example/workflows",
  "idempotencyKey": "x-123"
}
```

## 六、诊断与验收

建议在已有任务进度和 SQLite 记录中增加批次、步骤、开始和结束时间、处理数量、错误类别、是否可重试及数据版本。按批次关联页面刷新和后续任务。面向用户只显示已完成的部分、受影响条数和可执行的恢复动作。诊断信息不含密钥、原始输入、私人笔记或绝对路径。

按[测试计划](TEST_PLAN.md)选择 `tools/cards/run.sh verify` 的验证范围。定位问题时可单独运行 `web-build`、`web-test`、`rust-fmt`、`rust-test`、`script-test`、`ui-test`。同步改造至少在提交前、提交后入队前、入队后、模型已返回但结算前模拟中断，重开临时库后核对资料、待办、费用和页面四项结果。浏览器替身、Rust 集成、原生开发版和真实服务分别记录证据。
