# 同步命令索引 · ARCH-01

范围为 `3abc7ec` 的桌面同步域。入口、字段或权限变更时，用下面的函数名查源码，按[任务卡](plans/first-cycle.md#arch-01)复跑。表内数字为隔离浏览器用例编号，标注“静态”的路径只核对了源码。

| 要改什么 | 先查这里 | 主要回归 |
|---|---|---|
| 谁发起同步 | [界面入口](#entries) → `handleSyncStars` | UI-01、26、30、133、134 |
| 请求、进度和页面刷新 | [命令与事件](#wire) → `matchingRequest`、`publishCommit` | 27–32、38–43、131、132 |
| 收藏、README、队列和归类 | [提交顺序](#writes) → `sync_github_stars_worker`、`run_post_sync_steps` | Rust `authoritative_`、`sync_scenario`、`SyncHarness` |
| 旧页面、单仓操作和备份 | [相邻命令](#related) → `refreshRepositoryWorkspace`、`getFailedTaskRetry` | 78–83、133–136 |
| 命令在浏览器通过却在桌面失败 | [注册和授权](#access) → `run`、`main-window` | `script-test`、`sync-native`、API-01.3 |
| 想减掉旧列表预取 | [请求量对照](#reads) | `ui-test --sync-reads` |

<a id="entries"></a>

## 1　谁调用 `sync_github_stars`

当前前端仅[旧工作区 Hook](../apps/desktop/src/hooks/use-stars-workspace.ts)的 `handleSyncStars` 直接 `invoke`。调用从 [App](../apps/desktop/src/App.tsx) 和 [WorkspaceProvider](../apps/desktop/src/providers/workspace-provider.tsx) 汇合。`lib/api.ts` 中的页面读取和下面的同步写入分开查。

| 操作 | 路径与实际行为 | 核验 |
|---|---|---|
| 顶栏「同步」 | [AppLayout](../apps/desktop/src/components/app-layout.tsx) 的 `onSyncStars`。未登录跳设置，已在同步时按钮禁用 | UI-01、28 |
| ⌘K 输入 `>同步` 并回车 | [CommandPalette](../apps/desktop/src/components/command-palette.tsx) 的 `runCommand` → `onSync`。`>重试` 走 `retry_failed_ai_jobs`，可能重新排入耗费额度的整理任务 | 30，重试路径静态 |
| [欢迎页](../apps/desktop/src/components/welcome-flow.tsx) | 「验证并同步收藏」先 `save_github_token`。点「开始同步」才以 `throwOnError` 调同步，成功后另调 `fetch_repository_readmes` 补缺。后者失败保留同步结果并提示 | 134 观察到连接、同步、补缺依次各一次。关闭自动摘要 |
| 自动同步 | `App` 等设置、账号就绪并离开欢迎页。启用后按账号首次触发，之后按 5–1440 分钟间隔，非有限值用 30。忙时跳过。欢迎页手动同步与首次自动同步各自判断 | 26，定时与欢迎叠加仅静态 |
| [设置 → GitHub](../apps/desktop/src/pages/settings/github-section.tsx) | 「同步收藏」区和「运行检查」中的同步按钮分别直调和经 [`buildReadinessRows`](../apps/desktop/src/lib/automation-view.ts) 的 `rowActions[row.action]` 调用。单点「开始检查」只发 `check_runtime_readiness` 做自检，可能另存结果 | 133，检查命令注入失败以隔离外部调用 |
| 任务条「重试同步」 | `getFailedTaskRetry` 处理 `sync-stars` 失败，重新发起一次请求。「重试刷新」只重读当前页 | 133、27、104 |
| 单仓收藏后续 | `handleStarRecommendationCandidate` 成功且连接仍有效时更新候选状态，再调同步。旧入口可达性见[相邻命令](#related) | 静态，未发真实 Star |

<a id="wire"></a>

## 2　窗口、返回值和阶段通知

[前端类型](../apps/desktop/src/types.ts) · [Rust 命令与序列化](../apps/desktop/src-tauri/src/lib.rs) · [两端共用的样本](../tools/dev-ui/sync-wire.json)

- **请求**　前端在连接内保存 `requestId` 和字符串账号 ID，只传顶层 `{ requestId }`。已有在途请求时返回。Rust 注入 `AppHandle`，读取 `request_id: Option<u32>`，返回 `Result<StarSyncSummary, String>`。账号以实际验真结果为准。旧调用可传 `{}`，负数在进入处理器前拒绝。序号仅供本窗口关联，不能据此授权。
- **返回**　`accountId`、`accountLogin` 为字符串，`scenariosChanged` 为布尔值。`activeCount` 是库中该账号的活跃数。`scannedCount` 是去重后的本次 ID 数，`createdCount` 是旧快照完全没有的 ID 数，`updatedCount` 包含已存在和移除后重现的 ID，`removedCount` 是旧活跃 ID 在这次快照中缺失的数量。各计数在 Rust 是 `usize`，前端是 `number`。输入差集不能替代实际落库核对。
- **进度**　`task-progress` 结构含 `taskId/taskType/status/stage/current/total/message/repositoryName`，仓库名可空。`sync-stars/sync` 依次报告 `running` 的 `queue → auth → fetch`。分页中 `current` 累计读取的原始行数，满页时 `total` 先多估一页，末页才确定。写入和计数完成才发 `succeeded/done`。带序号时附 `syncCommit = {requestId, accountId, createdCount}`。失败走 `failed/error` 和命令错误。普通进度和失败没有逐请求标识。
- **归类**　只有新增或移除场景关系且事务已提交时，才通过 `sync-scenarios-changed` 直接发送同一个 `syncCommit` 对象。无序号时省略进度中的 `syncCommit`，也不发归类通知。旧调用仍有最终摘要。
- **迟到或丢失**　`matchingRequest` 同时核对账号与序号。`publishCommit` 让入库和归类各刷新至多一次，晚到的入库事件不能倒退。命令返回仍须是当前请求，优先比 `accountId`，旧摘要缺此字段才比登录名。`scenariosChanged` 可缺省。两阶段都漏收时直接读最终状态。断开或换号会作废旧请求。普通进度、单仓结果与真实多账号数据库隔离不能由此推定。
- **页面读取**　顶栏和[今日](../apps/desktop/src/pages/v2/today.tsx)共享 `get_today_view`。[资料库](../apps/desktop/src/pages/v2/library.tsx)重读 `list_library_view`、`get_library_detail`、`list_scenarios`。命令成功后还会刷新旧工作区。`handleSyncStars` 将这次读取和同步放在同一处捕获错误。如果先看到入库成功、随后又提示失败，先核对旧列表读取和实际库状态。[README 缓存](../apps/desktop/src/hooks/use-repo-readme.ts)在 Stars 成功、README 任务成功、部分完成或失败时失效。断线、错号、晚到通知、重复通知和补漏见 [31、38–43](../tools/dev-ui/sync.mjs) 与 [131–132](../tools/dev-ui/sync-contract.mjs)。

<a id="writes"></a>

## 3　写库顺序与恢复边界

[`lib.rs`](../apps/desktop/src-tauri/src/lib.rs) 的 `run_background_task_with_failure_progress` 经进程内共享队列依次调度。一个命令内有多次独立提交。页面先看到收藏，抓取和归类随后进行。

| 顺序 | 处理器和读写 | 失败与恢复 |
|---|---|---|
| 1. 校验账号 | [`auth.rs`](../apps/desktop/src-tauri/src/auth.rs) 读取凭据，经 GitHub `GET /user` 验真。`upsert_github_account` 先写 `github_accounts`。`list_repository_sync_states` 按账号取含已移除项的 ID 和状态 | 缺凭据时把连接中的账号标为断开。验真失败按可恢复性决定是否清凭据并断开。前端识别未连接、令牌失效或 401，其他错误可重试同步 |
| 2. 获取完整快照 | [`github.rs`](../apps/desktop/src-tauri/src/github.rs) 的 `GET /user/starred` 每页 100 条。`collect_authoritative_star_pages` 读到短页，恰好整页还要补读空页。ID 由账号和 GitHub 仓库数字 ID 组成 | 分页失败丢弃不完整结果，不按半份快照移除收藏。前一步账号写入可能已提交 |
| 3. 写入与移除 | [`storage.rs`](../apps/desktop/src-tauri/src/storage.rs) 的 `upsert_repositories` 在一笔事务写 `repositories` 并补缺失的 `annotations`。`compute_removed_repository_ids` 算差集，`mark_repositories_removed` 另一次 UPDATE 只隐藏此前活跃且本次缺少的 ID。再读实际活跃数，发入库事件 | 后一步失败不能撤销前一步提交。重试前核对 ID、账号、`sync_status`，同名异 ID 有下述例外 |
| 4. 处理新增 | `run_post_sync_steps` 先抓新仓 README，再由 [`enqueue_new_stars`](../apps/desktop/src-tauri/src/card_handler.rs) 写 `ai_jobs`。随后[规则归类](../apps/desktop/src-tauri/src/scenarios.rs)核对账号、分事务补 `scenarios` 与 `entity_scenarios`。关联变化时发第二阶段通知 | 普通抓取错误及新仓抓取阶段捕获的异常不阻止排队。入队或归类失败记日志。`created_ids` 仅在内存中，入库后进程退出可能漏排，重启续做归 SYNC-02 |
| 5. 处理其余 README | 两段都用 `GET /repos/{full_name}/readme`，各至多 150 个，并发上限 6，时间预算分别 30、120 秒。后段跳过前段试过的 ID。哈希相同更新检查时间，变化才保存 `repo_readmes` | `readme-follow` 独立报告。独立批量下载可手动补缺或按失败 ID 重试。抓取完成不保证生成中文卡片 |
| 6. 评估与返回 | [`readme_follow::enqueue_changed`](../apps/desktop/src-tauri/src/readme_follow.rs) 对已有未确认卡片按仓评估，更新 `repo_ai_documents` 的依据或给 `ai_jobs` 排队。`lastReadmeCheck` 写队列控制文件。返回摘要，成功路径通知本地向量维护 | 评估或记录失败不整体回滚。`candidate_sql` 遍历全库活跃候选，未限定同步账号。真实多账号范围归 DATA-01 |

**费用**　收藏同步不直接调用付费模型。新仓和变更跟进排队时没有给每行新增付费授权。[`jobs::claim_next`](../apps/desktop/src-tauri/src/jobs.rs) 另做暂停、预留、日额度与授权核对。现有全量窗口允许 `repo_card` 通过 `unlimited` 判断，新增仓库可能被领走，具体范围归 COST-01。设置自检在启用模型时可能走一次 `spend_guard::probe`，按现有实现记录用量。日常和本卡原生专项均不发真实请求。

**已复现的既有 P1**　同一账号 `1001` 原有 `1001:2`，新快照只包含同名 `owner/two` 的 `1001:9`。生产存储的 `ON CONFLICT(account_id, full_name)` 复用旧主键，差集按新 ID 计算，接着将旧 ID 标为 `removed`。临时库最后活跃 0，预期 1。此例与同 ID 改名不同。复现时在 `storage.rs` 的测试模块复用 `prepare_license_storage` 和 `starred_for_license`，依次写旧行、读状态、写新行、算差集、标移除、查活跃数。原有 `upsert_repositories_updates_license_on_both_conflicts` 只查许可证与行数。后续需一起验证 ID 归属和人工注释的保留，本卡不改冲突策略，也不将 0 固定为正确结果。

<a id="related"></a>

## 4　周边命令与去留依据

| 路径 | 输入、返回与副作用 | 为什么保留 |
|---|---|---|
| [设置](../apps/desktop/src/hooks/use-settings.ts)和连接 | `get_app_settings`、`save_app_settings`、`clear_app_settings` 读写本机设置。只有显式清库另调 `clear_local_database`。`get_github_auth_state` 取连接状态，`save_github_token` 验真保存并返回用户，`clear_github_token` 断开。`get_dashboard_stats` 依赖账号和旧列表计数。`check_runtime_readiness` 接收 `request.aiConfig`，可读 GitHub 第一页、README，检查本地读写和模型连接，返回分项结果 | 连接、设置和自检各有生命周期，不能统一替换成同步。133–134 只验证界面分发 |
| [旧工作区](../apps/desktop/src/hooks/use-stars-workspace.ts) | 账号变化、同步返回等触发 `refreshRepositoryWorkspace`。`list_repositories` 以 `request.accountId`、筛选、`offset/limit` 循环取页，返回 `items/totalCount/offset/limit`。并行取 `list_repository_languages`、`get_repository_filter_counts`、`list_tags` 和最多 12 条 `list_github_recommendation_candidates`。自动选中再取标签、`get_repository_annotation` 和 `get_repository_detail` | 尚有设置统计、单仓重试和导入后详情等消费者。拆之前按 135–136 核对账号、选中项和调用量 |
| [README 读取](../apps/desktop/src/lib/api.ts) | 详情、封面从本地 `get_repository_detail` 取数据。`fetch_repository_readmes` 是联网批量命令，`request.onlyMissing` 默认真，可给 `repositoryIds`，限验真账号的活跃仓库。返回总数、抓取、跳过、缺失、失败数和失败明细，完成后另做差异跟进 | 「重试没读到的项目说明」去重失败 ID，无 ID 则补全部缺失。快捷操作和设置普通补缺不主动生成摘要。欢迎页及失败重试按设置决定是否另调 `batch_generate_repository_ai_documents`。78–83、134、Rust `repository_retry_filter` |
| [单仓重试](../apps/desktop/src/App.tsx) | `fetch-repository-readme` 失败时按旧选中项调用 `fetch_repository_readme`，传 `{ request: { accountId, repositoryId } }`。查指定本地来源、联网保存 README 并返回详情。`readme-follow` 无此按钮。`generate_repository_ai_document` 是旧版中文说明操作，新版单张重做走 `regenerate_library_card`。两者有各自的计费边界 | 135 用合成失败事件验证旧项目 ID。目标来自重试当下的旧列表选择，不取事件名或新版详情。无旧选择则不提供单仓重试 |
| [本机备份与导出](../apps/desktop/src/pages/settings/backup-section.tsx) | `get_backup_status`、`list_backups` 查询，`create_backup_now` 生成文件并返回信息，`request_restore_backup` 按 `fileName` 登记重启恢复。[备份实现](../apps/desktop/src-tauri/src/backup.rs)与导出不同。动态分派 `export_library_markdown`、`export_library_csv` 按 `destination` 写文件并返回条数 | 133 只点本机备份替身。恢复、文件导出未实点。`create_dev_backup` 注册且返回本地备份路径，当前页面调用者待核实 |
| GitHub 备份 | `export_annotation_gist`、`export_repository_library_gist` 向外写 Gist 并返回摘要。`import_annotation_gist`、`import_repository_library_gist` 接收 `request.gistId`，联网读后写本地，刷新旧工作区和已有选择。对应重试在 `getFailedTaskRetry` | 导入不会发送 Stars 提交通知。仅旧授权回执等走隔离用例，真实 Gist、备份和恢复均未执行 |
| 旧推荐和[排行榜](../apps/desktop/src/features/rankings/rankings-workspace.tsx) | `star_github_recommendation_candidate` 和 `star_github_ranking_repository` 都校验 `request.accountId/fullName`，会对 GitHub 执行 PUT。前者还更新候选为 `starred`，同连接成功后前端调用同步。后者只改榜单行。`fetch_github_recommendation_readme`、`fetch_github_ranking_readme` 另读项目说明 | 静态核对。当前工作台未见旧推荐和榜单组件挂载。旧候选重试还依赖此前记录的项目名。`list_github_rankings`、`list_personal_rankings` 由组件参数选择，旧面板是否仍有外部挂载待核实 |
| 其他入口 | 当前发现和收集页前往 GitHub 的链接只打开外部页面。[旧侧栏](../apps/desktop/src/features/sidebar/sync-panel.tsx) 的回调、动态调用和旧版外部调用者待核实。[本地 API](../apps/desktop/src-tauri/src/local_api.rs)、[MCP](../tools/mcp/fox-stars-lab-mcp-server.mjs) 和剪藏工具未见直接调用 `sync_github_stars` | 现有浏览器夹具中 `get_repository_last_synced_at` 仅是替身，不在生产注册表。禁止仅凭搜不到字面量删接口 |

<a id="access"></a>

## 5　注册、授权和可复跑的检查

1. [`run` 的处理器表](../apps/desktop/src-tauri/src/lib.rs) → [权限 TOML](../apps/desktop/src-tauri/permissions/gsat-commands.toml) → [生成 ACL](../apps/desktop/src-tauri/gen/schemas/acl-manifests.json) 的 `__app-acl__.permissions.allow-gsat-commands`。当前三处各 141 个不同命令。[应用配置](../apps/desktop/src-tauri/tauri.conf.json) 的 `main` 由[能力源文件](../apps/desktop/src-tauri/capabilities/default.json)和[生成能力](../apps/desktop/src-tauri/gen/schemas/capabilities.json) 的 `main-window` 授权。
2. 先执行 `tools/cards/run.sh script-test`。构建可能重新生成 ACL，先看原文件才能发现漏提交。[接线检查](../tools/cards/sync_contract_test.py) 比对集合及重复、作用域、拒绝项和 41 个保留命令。反例仅改内存样本。Rust 注册宏和通知顺序按当前源代码结构检查，重构时需一起迁移断言。Python 3.11 起使用内置 TOML 解析器，3.10 仅接受当前权限表的单段格式。
3. `tools/cards/run.sh verify all` 包含 [Rust 序列化](../apps/desktop/src-tauri/src/sync_contract_tests.rs)、[TypeScript 类型](../apps/desktop/src/lib/sync-contract.test.ts)、[窗口事件与旧摘要](../tools/dev-ui/sync-contract.mjs)、[入口与独立重试](../tools/dev-ui/sync-entries.mjs) 和读量记录。Rust 单测使用本地代码与合成数据，浏览器使用实际前端构建和替身。
4. macOS 桌面单独运行 `tools/cards/run.sh sync-native`。先具备 Web 构建、缓存的 Rust 依赖和项目本机运行库。[启动脚本](../tools/cards/sync_native.py) 离线构建并从 Cargo 输出定位测试程序。构建、运行都禁止网络。运行时只传临时主目录等白名单变量。[测试进程](../apps/desktop/src-tauri/examples/sync_acl/probe.rs)先锁定安全存储初始化错误，验证专用 `.dev` 身份和全新目录，再创建临时数据库与无痕 `main` 窗口。只装配两个真实命令与无害探针，不运行应用的后台启动逻辑。
5. [窗口操作](../apps/desktop/src-tauri/examples/sync_acl/probe.js) 实测 `get_backend_status` 正常返回。已注册但未授权的 `arch_sync_forbidden_probe` 必须收到含命令名的 `not allowed` 且处理器计数为 0。负数请求被拒绝。有效序号和省略序号均进入真实同步处理器，收到两组 `queue → auth → error`，临时账号变为断开。此专项到认证失败为止，成功摘要的序列化和前端事件处理分别由 Rust 单测与浏览器替身覆盖。

<a id="reads"></a>

## 6　ARCH-02 对照与下一步

`tools/cards/run.sh ui-test --sync-reads` 用同一前端构建开五个全新浏览器上下文。每次 5,001 条合成数据，今日周列表按 Rust 上限取 60 条。按实际 `offset/limit` 分页，资料库同步后新增一条。[第 136 项](../tools/dev-ui/sync-reads.mjs)在日常运行一次，只断言数据变化、当前页可见和有界重查。旧请求量与耗时只做对照。输出目录用 `FSL_ACCEPTANCE_OUT` 指定。

| 阶段 | 应用命令次数，不含插件 | `list_repositories` 返回行 | `list_library_view` 返回行 | 五次首行可点击耗时（毫秒） | 中位数 |
|---|---:|---:|---:|---|---:|
| 加载今日 | 24 | 5,000 + 1 | 1 | 400、376、110、99、94 | 110 |
| 点开资料库 | 5 | 0 | 80 | 328、325、324、334、330 | 328 |
| 点击同步至新增项目可见 | 12 | 5,000 + 2 | 80 | 24、26、32、26、34 | 26 |

五次三阶段的命令分布、分页偏移和行数均与统筹 `a757225` 对照一致。每轮旧工作区共取 10,003 行。启动时的 1 行来自 `list_library_view`，未计入旧列表。时间从页面导航起点或按钮点击算到目标行在绘制帧中能命中指针。首次进入含资源加载，后两段在同页内测量。这里是本机 Chrome 和内存替身，不能推算原生冷启动、SQLite 或 GitHub 耗时，也未做 PERF-01 热路径压测。

**下一处可独立拆分的职责**　建议先隔离 `collect_authoritative_star_pages` 和纯 ID 差集计算，保留命令签名、事件时点、权限与唯一写入路径。用整页补空页、中途失败、旧项重新出现、同名异 ID 分别核对返回与落库。若提取引入新差异，撤回提取提交并复跑本页各项。ARCH-02 再逐一替换旧列表消费者，先保住设置计数、备份导入、README 缓存和单仓重试。本卡没有移除预取或实现 SYNC-02。
