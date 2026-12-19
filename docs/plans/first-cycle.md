# 首批开发任务卡
> **本轮入口**　[收集页重进后撤销](#inbox-01) · [待整理列表分页](#lib-02) · [阶段 2 单仓 Star](#cap-01-ui)。下文日期是各次开发或验收的记录日期，不是合入日；#8、#9 于 12 月 13 日合入，#10 于 12 月 14 日合入。

从 [路线图](../ROADMAP.md) 选一张，先复现再改。2026-12-15 主线 `fb9b90d` 已含 #8–17，CAP-01 以 #12 为准。以下历史编号与结果对应各自受测提交。执行结果写在对应卡内，排期和状态以路线图为准。界面任务在 [UI 升级套件](../../tools/dev-ui/upgrade.mjs) 按编号观察结果，专项编号查[用例库](../quality/cases.md)。路径从 `apps/desktop` 起算。

<a id="sync-01"></a>

## SYNC-01　同步回来，眼前的资料库就更新

**目标**　用户停在资料库点同步，看到新增、原本看的项目仍在，计数和详情一起变化。不要求切页，不重置筛选。本卡不改数据库结构、后台任务、付费逻辑或旧工作区加载策略。

1. 用 `tools/cards/run.sh verify upgrade` 重现 UI-01。确认替身收到新增、当前页未显示。看 `src/hooks/use-stars-workspace.ts` 的同步回调、`src/App.tsx` 到 `src/pages/v2/{library,today}.tsx` 的数据传递。先记录一次同步触发的列表和详情请求。
2. 增加测试，覆盖手动、自动、同秒两次成功、失败、切换账号和旧查询晚返回。以“本账号提交完成”推进版本。事件、命令返回同时出现时合并同一次失效。避免只按时间字符串或新增数判断。
3. 当前页面按原查询条件重读。新请求完成后一次更新计数、列表与详情，仍有效的选中项和滚动锚点保留。项目被移除时选相邻项或明确空态。筛选本来排除新增项时保留筛选，提示新增在筛选外。刷新失败保留已有内容并允许重试。
4. 提交证据为 UI-01 通过、今日可见同一新增、原 10 和 23 仍过。记录一次操作引发的重查次数、旧响应未覆盖的断言。原生 dev 验一次真实 IPC 与焦点。若引发请求循环，先撤回新的页面订阅和版本传递，保留回归用例。

### 首轮本地记录 · 2026-12-12

- `fix/sync-01-current-view` 从计划提交 `9470806` 切出。`e5868eb` 增加回归保护，`2232bc0` 实现[同步通知和页面重读](../ARCHITECTURE.md)。
- **改前**　干净的 `9470806` 执行 `verify upgrade` 返回 1，五项都失败。UI-01 替身 5 条，资料库仍 4 条。同步后 `list_library_view`、`get_library_detail` 均为 0 次。保留[原始基线](../quality/baseline.md)和本机 `target/verification/upgrade-8wv94rs_/`，其中 `before-calls/calls.json` 记录同一构建下的调用。
- **改后**　完整命令 `tools/cards/run.sh verify all` 在干净的 `2232bc0` 上运行。环境同基线。前 9 步均为 0。前端构建、Rust 格式与编译通过，Vitest 48 文件 955 通过，Rust 1,522 通过、5 忽略、1 过滤，Python 18 通过，更新清单 3 和 MCP 2 通过，日常浏览器 34/34 通过（含原 10、23）。升级套件 1/5 通过，UI-01 转绿，UI-02、05（FLOW-01）及 UI-03、04（LIB-01）的错误与改前逐条一致。该步和总命令都返回 1，综合状态 `FAIL`。 证据在本机 `target/verification/all-xs4qtlna/` 的 `summary.json`、逐步日志和两组 `results.json`，截图在 `ui-upgrade/`。本地原始证据不提交。
- **同屏实测**　UI-01 不切页从 4 条变 5 条，新增出现一次，保留原选择并更新详情。列表、详情各 1 次。26 在自动同步命令返回前已看到新增，重复事件和命令返回后，今日视图、阅读计数、详情仍各 1 次。27–33 覆盖筛选、编辑、失败重读、同秒零新增、命令面板、翻页、切账号和乱序。详见[隔离旅程](../../tools/dev-ui/README.md)。
- **独立复核**　BLOCKER(P0/P1) 初审发现同步等待详情时，切走再切回可能退回旧详情，修改阅读状态后旧计数也可能回写。按选择序号和列表代次修复，32 通过。随后统筹增加下列组合用例，重开本卡。BACKLOG(P2) 漏事件后仍显示同步中、重复点击丢确认框、跨页原行回到列表后提示未清，分别由 28、27、33 防回归。
- **首轮未测范围**　开发版启动仍读系统钥匙串，首轮未启原生应用。隔离 Tauri 复验见下方返工记录。浏览器切账号只验证前端丢弃旧通知、查询与会话，真实多账号数据范围归 DATA-01。今日最近 7 天列表仍限 60 条，移出今日结果的项目按相邻项处理。未连接真实 GitHub、调用付费 AI 或替换安装。

### 统筹复验后返工 · 2026-12-12

首轮交付 `8f27f8b` 的原 34 项通过，但未覆盖下列时序。统筹证据在本机 `target/verification/sync01-review-8f27f8b/README.md`。以下编号均进入[日常浏览器验收](../../tools/dev-ui/README.md)，升级套件的五项保留原断言。

| 级别与用例 | 改前 | 改后 |
|---|---|---|
| BLOCKER(P1) 34–37 | 等待列表或详情时改选第 80 条，新增把它挤到第 81 位，详情分别跳到第 79 或第 1 条 | `a0f05cc` 按原筛选和最新 ID 复查 1 条。有效则保留，加载更多后只出现一次。移除或不再匹配选第 79 条 |
| BLOCKER(P1) 38–40 | 收藏先入库，归类后「图文设计」仍为 4 条，切页才变 5 | `52be7a8` 先展示收藏，场景关联提交后同屏变 5，更新今日卡片和详情。错账号、旧请求、重复通知均丢弃。漏通知由命令结果补一次，早期快照不能覆盖新结果 |
| BACKLOG(P2) 41 | 第 80 条详情失败，重试却又读新增项 | `bca2a4b` 只重读第 80 条，保留页外提示，加载原行后无重复 |
| BACKLOG(P2) 42 | 首次读取被归类结果取代，筛选外新增提示消失 | `52be7a8` 按实际显示过的请求号去重，只提示一次 |
| BACKLOG(P2) 43 | 搜索优化从 14 条变成 15 条仍显示「偏少」 | `11dc3c3` 同步更新全场景标签和局部计数。筛选只剩 1 条也用后端判断。零新增并移除一条后恢复「偏少」，读取失败可重试 |

- **复现**　`04a3ec2`、`33b1fcc`、`e0d6bc9`、`18b1a7c` 记录回归用例。改前证据在 `target/verification/` 下的 `sync01-rework-before-8f27f8b/`（移除后仍能读详情的反例见 `removed/`）、`sync01-rework-before-a0f05cc-retry/`、`sync01-rework-before-filter-hint/` 和 `sync01-rework-before-52be7a8-thin/`。Rust 隔离 SQLite 验证真实归类事务、事件字段和命令返回，重复命中、只改分值或事务回滚均不额外刷新。
- **最终验收**　干净提交 `11dc3c3` 实跑 `tools/cards/run.sh verify all`。前 9 步通过，构建、Rust 格式和编译正常，Vitest 955 通过，Rust 1,524 通过、5 忽略、1 过滤，Python 18 通过，更新清单 3 和 MCP 2 通过。日常浏览器 44/44 通过，含原 34 项与新增 34–43。UI-01 在两组均通过，列表和详情各读 1 次，另读场景摘要。升级 1/5，UI-02、05（FLOW-01）和 UI-03、04（LIB-01）的失败记录与改前逐项一致。升级及总命令返回 1，综合 `FAIL`。证据在本机 `target/verification/all-0087wf91/` 的 `summary.json`、`ui-test/results.json` 和 `ui-upgrade/results.json`。补第 43 项前的 `all-mniebkl6/` 仅作过程记录。
- **原生与边界**　统筹用独立 macOS Tauri 验收程序载入实际构建页面、权限清单和 Rust 事件结构，登录、查询与后台用合成数据。入库、归类、返回时总数与场景数依次为 5/4、5/5、5/5，选择、窗口及页面元素焦点保留。浏览器独立复验 6/6，见本机 `target/verification/sync01-review-rework/README.md` 和 `native/native.log`。正式安装应用、真实登录和外部服务未测。归类时账号已变则跳过，续做归 SYNC-02。真实多账号数据隔离归 DATA-01。本轮未改数据库结构、权限、后台队列和费用逻辑。
- **P2 已关闭 · LIB-01**　统筹另验首次打开场景仍在读取时同步，第二次读取失败会同时显示「正在读取」和「重试刷新」。点一次重试恢复，未再次同步。跟进条件已记入[测试计划](../TEST_PLAN.md)，证据在独立复验目录的 `cold-start/results.json`。[LIB-01](#lib-01) 第 104 项已在 `28d47e8` 全量通过，首读迟到时只显示重试，重试后实际同步仍为 1 次。
- **撤回**　仅撤本轮产品改动，按顺序 `git revert 11dc3c3 52be7a8 bca2a4b a0f05cc`。若要继续撤首轮实现，再执行 `git revert 2232bc0`。保留浏览器回归用例，撤回后相关失败会重新出现。
- **交接**　统筹已确认 `11dc3c3` 通过本地验收，随 #8 合入。

<a id="flow-01"></a>

## FLOW-01　交接单只交当前任务

**随 #8 合入 · 2026-12-12**　开发分支 `fix/flow-01-handoff` 从 `7b3f24f` 切出。统筹复现记录在本机 `target/verification/flow01-review-before/README.md`。本卡由同一开发对话写入，按改题复制和同题重查两步交付。

- **复现**　UI-02 先复制再改题，UI-05 先手改工具再查同题。原 15 在改题后重新找，原 17 通过命令面板开新任务，两者都要保留。
- **边界**　从 `src/pages/v2/solve.tsx`、`src/lib/solve-draft.ts` 和交接单生成调用入手。当前任务 ID、已提交题目、正在编辑文本、选择和格式共同决定可复制版本。编辑使旧包立即失效，过期响应不能重新启用按钮。显式新任务才清空选择，同题重查优先保留人工勾选及取消，失效项目标明原因。
- **交付**　先修错题复制，再修同题重查。UI-02、05 和原 06–08、14–18 通过。比对 Markdown、AGENTS.md、JSON 中的题意、模式和最终工具顺序，按真实格式检查工具名称或 ID。撤回时保留旧包禁复制保护，避免静默发错任务。

### 本地实现与复核入口 · 2026-12-12

所有证据目录均在本机 `target/verification/` 下。原始报告和截图留在本地。改前干净提交 `e027982` 执行 `tools/cards/run.sh verify upgrade` 返回 1，`upgrade-2kyztgvf/` 仅 UI-01 通过。

| 步骤 | 改前证据 | 改动与结果 |
|---|---|---|
| UI-02 改题 | `5270325` 加用例。`flow01-before-edit/` 复现旧稿可复制、抽屉迟到覆盖新题、切页丢输入。48 首次被提示遮挡，改键盘触发后在同一旧构建通过，见 `flow01-before-edit/formats/` | `480e065` 改题即作废旧搜索、精选、生成和抽屉复制。清空、改回原文、生成失败或切页均不会恢复旧稿。`flow01-edit/` 专项 17/17 |
| UI-05 同题 | `54133ab` 加用例。`flow01-before-repeat/` 复现 7 项失败，包括取消全部后勾回 2 项、人工主次变默认。命令面板重开与初次推荐原本通过 | `2e17969` 按新候选保留有效选择，明确显示缺项，区分空选和直接模式。原 17、UI-05、50–57 在 `flow01-repeat/` 通过 |
| 跨页追加 | `flow01-before-append/` 复现重查中断时追加只剩新工具、直接模式加入原工具仍为空 | 同一实现提交含 58、59。中断重查时先记下追加选择，再按「找」核实。主动重新加入已有工具时退出直接模式、保留顺序并去重。见 `flow01-append/` |

**格式边界**　[浏览器](../../tools/dev-ui/flow.mjs)核对请求和复制文本，[真实 Rust 渲染器](../../apps/desktop/src-tauri/src/packs/tests/flow.rs)用临时 SQLite 分两种模式各验三种格式。题目「剪辑视频。不要上传原片，保留时间轴。」的第二句在 Markdown 正文和 JSON `task.problem` 中保留。JSON `task.mode` 分 `use_tools` 和 `direct`，工具按 `repoId`、`rank`、`role` 验，文本按名称和序号验。直接模式不列工具。AGENTS.md 沿用常驻规则和快照，标题取首句摘要（截取阈值 60 字符），后续限制可能省略。页面已提示需要全文时选「文档」或「程序用」。详情单工具复制也是首句摘要（截取阈值 120 字符）。

**完整自测**　干净提交 `2e17969`，环境同[初始基线](../quality/baseline.md)，运行 `tools/cards/run.sh verify all`。见 `all-d6s_oir5/summary.json`、逐步日志、`ui-test/results.json` 和 `ui-upgrade/results.json`。前 9 步成功。构建、Rust 格式与编译通过，编译仍有基线的 19 条警告。Vitest 50 个文件 963 通过，Rust 1,525 通过、5 忽略、1 过滤，Python 18 通过，更新清单 3 和 MCP 2 通过。日常浏览器 62/62，原 44 项全保留，含 06–08、14–18 和 SYNC-01。新增 UI-02、05 和 44–59。升级 3/5，UI-01、02、05 通过。UI-03 筛选挡住跳转、UI-04 第 81 条未补位，失败记录与 `upgrade-2kyztgvf/`、`all-0087wf91/` 一致，归 LIB-01。升级和总命令退出码均为 1，综合结果 `FAIL`。

**交接和撤回**　首轮复核 `7b3f24f..2e17969` 的代码和测试。浏览器使用合成数据、模拟 Tauri 和内存剪贴板，未验实际原生窗口、系统剪贴板、真实账号与付费服务。若同题策略需撤回，单独撤 `2e17969` 的产品逻辑并保留用例和 `480e065` 的旧稿保护，复查 UI-02 和抽屉迟到。

### 独立复核与返工 · 2026-12-12

`914aaa2` 独立复验 3/6 通过。两条跨账号草稿路径和资料库旧复制覆盖仍失败。改前证据见 `target/verification/flow01-review-914aaa2/README.md`、`cases.inc` 和 `browser/results.json`。本次只处理找方案内存草稿、追加及单工具复制的归属。

**复核补充**　统筹用隔离 Tauri、实际 Rust 渲染器和临时 SQLite 复现了原版的账号混入、旧单工具晚到覆盖，见 `flow01-review-914aaa2/native-before.log`。在 `8c071f1` 后又复现旧 README 报 401，换 B 和重新连接 A 都会断开新连接、清掉新输入，见 `flow01-review-8c071f1/browser/results.json`。以下目录仍相对本机 `target/verification/`。

| 问题 | 失败证据 | 本地改动与专项结果 |
|---|---|---|
| P1 跨账号草稿、P2 主动加入默认项 | `9d2bdd6` 加 60–77。`flow01-session-before/` 里 66 原本通过，另外 17 项复现问题或缺提示。其中 64、68、71 首轮分别遇到确认框、提示遮挡和标签页位置问题，修正操作后同一旧构建的失败见 `controls/` | `8c071f1` 让草稿和待带入问题随连接存活。清库开始即作废旧会话。用户明确加入默认项会记作手选。`flow01-session/` 15/15 |
| P1 旧页单工具复制 | 资料库和今日的旧请求都能覆盖新题。改选工具、同一文字再次复制、窄屏收起详情也复现 | `ed182f5` 三处共用 [use-item-copy](../../apps/desktop/src/hooks/use-item-copy.ts)，与整份交接单共用复制顺序。抽屉标明单工具只带题目摘要。`flow01-copy/` 11/11 |
| P1 旧连接错误和断开回执 | `77520c2`、`5496868` 加 78–83。`flow01-credential-before/` 及其 `disconnect/` 复现 README 两种重连、Gist 401 和迟到断开回执。当前连接 401、网络失败两项原本通过 | `e912658` 在 11 个共用错误处理的入口记录发起时的连接代次。断连、清库和账号变化后拒绝旧错误和旧断开回执。当前失效仍清除草稿。`flow01-credential/` 10/10 |

**原脚本复跑**　开发方用 `e912658` 的构建和当前隔离夹具，分别读取统筹两份原 `cases.inc`，另设输出目录。`flow01-replay-e912658-914aaa2/browser/results.json` 6/6、`flow01-replay-e912658-8c071f1/browser/results.json` 2/2。B 直接打开是空白，先加入工具再复制只有 B 的题目和 `second:1`。两种重连后新题和连接都保留。统筹的独立终验及原生复测另记。

**完整自测**　收到新的 401 路径后停止 `ed182f5` 的过程校验，`all-73u0_a8u/` 为 `INCOMPLETE`。最终在干净的 `e912658` 上重新运行 `tools/cards/run.sh verify all`，环境同[基线](../quality/baseline.md)。前 9 步通过。构建、Rust 格式和编译通过。Vitest 965 通过，Rust 1,525 通过、5 忽略、1 过滤，Python 18 通过，更新清单 3 和 MCP 2 通过。日常 86/86，保留原 62 项并新增 60–83。升级 3/5，UI-01、02、05 通过，UI-03、04 的失败记录与 `all-d6s_oir5/` 一致，归 LIB-01。升级和总命令退出码均为 1，综合状态 `FAIL`。报告在 `all-amfsp3ej/summary.json`、`ui-test/results.json`、`ui-upgrade/results.json` 和逐步日志中。

**交接**　复核 `914aaa2..e912658`。本次只改前端会话、复制和测试。浏览器使用合成账号、Tauri 调用替身和内存剪贴板。README 与 Gist 分别实测迟到错误，其余共用入口核对代码及现有回归。未用真实服务、正式库或系统剪贴板。数据库多账号隔离归 DATA-01。若有回归，保留新旧连接隔离与旧稿禁复制保护，按对应提交单独修正，回归 60–83 并复跑两份原脚本。

### 统筹独立复验 · 2026-12-12

`e912658` 本地验收通过，随 #8 合入。独立浏览器 10/10。实际构建通过 macOS Tauri 和真实 Rust 渲染器读取临时 SQLite，两种模式三种格式共 6 组通过。跨页单工具晚到后仍为 7 次写入，换账号后 B 主动复制才有第 8 次，内容只属于 B。登录和周边响应使用合成账号与替身，剪贴板在隔离窗口内存里。系统剪贴板权限和安装版未验。日常 86/86，升级 3/5，UI-03、04 的错误与前三次对照一致。详见本机 `target/verification/flow01-review-rework/README.md`、`browser/results.json` 和 `native/native.log`。分支保留在 `a7259a0`。

<a id="lib-01"></a>

## LIB-01　选中哪一项就打开哪一项，改完状态列表不漏项

**首次自测 · 2026-12-12**　分支 `fix/lib-01-navigation-pagination` 从 FLOW-01 实际验收头 `a7259a0` 切出。`baacb78` 只回填 FLOW-01 并登记本卡。首轮自测已通过。以下证据目录均相对本机 `target/verification/`。

**改前**　干净的 `baacb78` 执行 `tools/cards/run.sh verify upgrade` 返回 1。`upgrade-6ao5mz82/ui-upgrade/results.json` 与 `all-amfsp3ej/ui-upgrade/results.json` 的五条结果逐项相同。UI-03 被旧筛选挡住，UI-04 漏第 81 条。另核对 `lib01-review-before/README.md`、`cases.inc` 和 `browser/results.json` 的五组失败，以及 `sync01-review-rework/cold-start/results.json` 的同时显示加载和重试问题。

| 提交 | 复现与改动 | 改后实测 |
|---|---|---|
| `e9f9993` · [定位与返回](../../tools/dev-ui/library-navigation.mjs) | `lib01-before-nav/` 复现 UI-03、84–90。更名、切页丢返回入口、删除后同步误选、挂起刷新时切页丢改选分别见 `lib01-before-rename/`、`lib01-before-restore/`、`lib01-before-switch/`。按 ID 核实，保留普通回车搜词，账号与连接分开记录。 | 84–92 通过。近似名称、同词重选、鼠标键盘、720×560 详情、删除、更名、换号及迟到响应均复核。86 恢复关键词 `paged-`、相关度排序、没看筛选、160 条和 `paged:120`。第 120 条相对滚动容器的纵坐标从 293.5625 回到 293.5625 像素。 |
| `922bcb9` · [阅读状态与分页](../../tools/dev-ui/library-reading.mjs) | `lib01-before-pages/` 中 0、1、79、80 条原已通过，97–107 失败。81 与 161 条各漏一项。回执确认后作废旧页，按 SYNC-01 范围、选择与锚点刷新。保留 23 的插入用例，另按实际状态筛选和偏移取页。 | 93–107 通过。检查逐行顺序、计数、补位、撤销可达、两行回执反序、旧读取与分页迟到、写入 0 或失败、读取失败保留内容及本地重试。104 先扣除今日的 1 次场景读取，资料库首读、同步和重试共 3 次，实际同步 1 次。首读晚到时无残留加载提示。 |
| 同一提交 · 跨页撤销和恢复 | `lib01-before-undo/` 复现 108–110，111 同项串行已通过。112、113 改前见 `lib01-before-failed-write/`、`lib01-before-restore-error/`。资料库的撤销提示在今日仍可点击，两页共用当前连接的写入队列与回执。 | 108–113 通过。读取失败时旧详情不会改回原状态。今日能撤销资料库的标记，更晚的修改不会被旧撤销覆盖。窄屏最后一项移出后显示空列表。后一次保存失败仍能撤销上次成功操作。恢复读取失败不误报空列表。 |

**原脚本复跑**　使用 `922bcb9` 的构建，直接读取统筹原 `lib01-review-before/cases.inc`，输出到 `lib01-replay-922bcb9/browser/results.json`，开发侧 5/5 通过。详情打开 `cover`，切页后选中第 120 条，移出第 80 条后顺序为 1–79、81–161。两次标记后计数保持 79。写入 0 条时仍是没看，无成功提示。

**完整自测**　干净提交 `922bcb9`，macOS arm64，环境同[基线](../quality/baseline.md)。`tools/cards/run.sh verify all` 返回 0。见 `all-9ggt8mq1/summary.json`、逐步日志、`ui-test/results.json` 和 `ui-upgrade/results.json`。9 个进程退出码均为 0，另有 1 步提取升级结果。构建、Rust 格式和编译通过，Rust 仍有原有 19 条编译警告。Vitest 50 文件 967 通过，Rust 1,525 通过、5 忽略、1 过滤，Python 20 通过，更新清单 3 和 MCP 2 通过。Rust 临时库覆盖阅读筛选、统计、稳定翻页、页外选择与跳过已移除项目。

日常 118/118，逐名保留原 86 项，新增 84–113 及 UI-03、04。五项先在 `lib01-upgrade-current/` 独立跑通，随后整组并入日常和 CI。原 `upgrade.mjs` 与 `a7259a0` 相同。最终 5/5 从同轮日常报告原样提取并核对，`derivedFrom` 标记来源。单独 `verify upgrade` 仍可用。冷启动首轮校验曾把今日的一次读取算进资料库，见 `lib01-pages-check/`。修正计数起点后见 `lib01-cold/`，完整自测沿用同一断言。

**验收边界和撤回**　浏览器使用生产前端构建、合成账号、内存剪贴板、Tauri 与网络替身。排序恢复用例覆盖默认收藏时间和有关键词的相关度，非默认星数排序由单测核对。未跑本卡的原生 Tauri 窗口、系统剪贴板、安装版、远端 CI、真实外部读写和付费服务。系统钥匙串测试按仓库规则过滤。独立复核看 `a7259a0..922bcb9` 及原脚本结果。回退功能时先 `git revert 922bcb9`，需要同时撤回定位再 `git revert e9f9993`，保留 SYNC-01 和 FLOW-01 原分支与验收记录。没有迁移和数据回滚。回退后按当时版本重跑 `verify all` 并记录重新出现的 UI 编号。

### LIB-01 返工 · 2026-12-12

**复核起点**　`0c2fd8f` 首轮独立验收通过原五组，追加检查发现同步误选、撤销覆盖新状态等问题。见 `lib01-review-0c2fd8f/README.md`。以下各组先在旧构建复现问题，再纳入[日常验收](../../tools/dev-ui/README.md)。目录仍相对本机 `target/verification/`。

| 提交和用例 | 改前 `results.json` 所在目录 | 修复及验证 |
|---|---|---|
| `a757225` · [114–120](../../tools/dev-ui/library-target.mjs) | `lib01-target-before-0c2fd8f/`，114–117 失败，118–120 原已通过 | 保留目标 ID，改名、失效后在非首位或页外重现都能定位。改选和改词优先。跳转前保存可见行，首页插入两项后第 120 行偏差不超过 1 像素。 |
| `fd868fb` · [121–127](../../tools/dev-ui/library-receipts.mjs) | `lib01-receipts-before-a757225/`，7 项失败 | 三处共用[按项目排队的写入](../../apps/desktop/src/lib/library-reading-queue.ts)。抽屉读到上一次保存的值后即可提交新状态，无需等待旧回执。第二次保存失败或写入零条时仍可撤销第一次。撤销后抽屉显示没看，今日切筛选时想试计数从 1 到 0。 |
| `8553fe1` · 128 | `lib01-narrow-before-fd868fb/`，第 120 条从 179.5625 漂到 11309.5625 像素 | 720×560 下先保存位置再隐藏列表。跳到 160，返回 120 详情再退回列表，原脚本从 180 回到 180 像素。 |
| `28d47e8` · 129–130 | `lib01-pending-before-8553fe1/`，129 无可用撤销，130 原已通过 | 「想试」已显示成功，「在用」保存中点击旧撤销。若保存失败，重新提供「想试」的撤销，点后回到「没看」。若保存成功，只能撤销「在用」，点后回到「想试」。两种情况下第三次写入都须再次点击才发生。 |

**统筹阶段复核**　`8553fe1` 的原五组、追加八组和隔离 WKWebView + 临时 SQLite 实测见 `lib01-review-8553fe1/README.md`、`lib01-review-8553fe1/native/native.log`。放行旧回执后界面和库中都为在用，撤销本次操作后都为想试。该版开发自测 `all-cecl9kr3/summary.json` 日常 133/133。统筹另在 `lib01-review-pending-undo/` 复现 129，最终修复在其后。

**原脚本复跑**　开发方用 `28d47e8` 构建直接读取 `lib01-review-<组名>/cases.inc`，结果在 `lib01-replay-28d47e8-<组名>/browser/results.json`。`before` 5、`interactions` 4、`timing` 3、`narrow-a757225` 1、`pending-undo` 1，共 14/14。`undo-late-vs-solve` 只采用 `timing`，排除早版未实际点击的重复项。抽屉先提交在用，再放行想试回执，始终只有 `want → in_use` 两次写入。新增反例中在用失败后仍为 `want` 且可撤销 1 次，日常 129 继续实际点击并核对写入 `unseen`。

**完整自测**　干净代码提交 `28d47e8` 实跑 `tools/cards/run.sh verify all`，退出 0。`all-7e93fhca/summary.json` 记录 9 个进程成功及 1 步提取。构建、Rust 格式和编译通过，仍有 19 条既有警告。Vitest 51 文件 973 通过，Rust 1,525 通过、5 忽略、1 条钥匙串测试过滤，Python 20、更新清单 3、MCP 2 通过。同目录 `ui-test/results.json` 日常 135/135，逐名保留原 118 项并新增 114–130。`ui-upgrade/results.json` 5/5 与同轮日常逐条相同。CI 校验逻辑在本地核对通过。

**范围和撤回**　终版开发验证限隔离替身和临时数据。原生记录限上述统筹受测版本，未跑远端 CI。撤销恢复的是阅读分组，旧库 `later` 归入「没看」，撤销可能写回 `unread`。原值保留与真实多账号数据范围归 DATA-01。返工差异 `0c2fd8f..28d47e8`。如需整段撤回，依次执行 `git revert 28d47e8`、`git revert 8553fe1`、`git revert fd868fb`、`git revert a757225`，同步回填卡片和验收编号，再跑 `verify all`。无需数据库回滚。

### 统筹终验 · 2026-12-12 · 已合入 #8

统筹核对 `28d47e8` 的 `all-7e93fhca/` 全量通过。日常 135/135 含升级 5/5，原 118 项逐名保留。统筹独立浏览器 15/15，原五组和追加十组见 `lib01-review-rework/browser/results.json`、`lib01-review-combined/browser/results.json`。含第二笔成功与失败时点击旧撤销两种路径，和开发复跑 14/14 分开记录。

`lib01-review-rework/README.md` 与 `lib01-review-rework/native/native.log` 记录同版 WKWebView、隔离 Tauri 命令包装和项目 Rust 读写临时 SQLite。161 项相近名称查找、返回、补位、改名、移除与末页恢复均通过。跨页改成在用后才放行想试回执，界面和库都保持在用，只有撤销最新操作才回到想试。账号、GitHub 同步和找方案命中用替身。旧细分值及真实多账号范围仍归 DATA-01。

保留分支 `fix/lib-01-navigation-pagination`。`ad1c774` 和本次交接只改文档。按上文逆序撤回返工，需要撤回整卡再依次撤回 `922bcb9` 和 `e9f9993`，保留 FLOW-01 与 SYNC-01，复跑完整校验并复核第 104 项对应的首开提示。

## COST-01　按确认范围和原始估算限制开销

- **目标与范围**　040 记录已确认账号、成员与原始停止线。`get_ai_automation.spendPreview` 五分钟有效，确认须回传 `previewId`。不从展示值反算。
- **验收**　COST-01.1–5 覆盖成员变化、并发、停止、重启、取消及补账。确认时已在途的任务沿用认领时的额度，重试和迟到实账均归回原处。单张重做保留独立 30 分钟，精选仅用日额度。
- **未测与撤回**　确认弹窗已随 #15 接入。旧版仅传布尔值会要求重新确认。未接真实模型。撤回前暂停消费者并核对未结算，保留批次与账本，旧版禁续权。

**状态**　[已合入 #11](https://github.com/xiexiuyu-blip/GitHub-Stars-AI-Tools/pull/11)。

## CAP-01　补本机同步不改变远端收藏

**目标**　替代 #7。显式收藏和补同步分开，已入库和归档状态受保护。

**范围**　唯一 041，仓库 ID 由主键生成。全量与单仓共用写入事务和账号锁。旧改名回执转专表，旧 #7 异构库拒绝打开。

**验收**　CAP-01.1–4、SYNC-02.4。换主、Skill 路径、两种起跑顺序、重启和远端取消覆盖。两次补同步合计 0 次 PUT。#12 不含仓库行按钮，实际入口另验 [CAP-01.5](#cap-01-ui)。

**未测与撤回**　#15、#17 已调整收集计数、撤销和出处，尚未接入仓库行的单仓 Star 按钮。Draft #18 补验归档、撤销与分页重叠。未用真实 GitHub。停消费者，保全新增资料，恢复升级前 040 备份，不自动取消 Star。

**状态**　[已合入 #12](https://github.com/xiexiuyu-blip/GitHub-Stars-AI-Tools/pull/12)。

<a id="arch-01"></a>

## ARCH-01 → SYNC-02　保护现有入口，再解决重启漏项

**同步域已合入 #9 · 2026-12-12**　分支 `refactor/arch-01-sync-contract` 从 LIB-01 文档交接 `e7a72ac` 接续。第一份变更只盘点同步相关命令和防退化测试。从 `src-tauri/src/lib.rs` 的注册、权限清单、前端直接调用与封装、事件订阅、外部兼容入口逐个核对。记录命令、可见入口、输入输出、账号边界、副作用、权限、测试和去留依据。用 `sync_github_stars` 走通一次。未找到字符串引用的函数列“待核实”。保留原生权限与旧流程，不按行数删代码。

**交付**　[同步命令索引](../SYNC_COMMANDS.md) 按界面、调用、参数、事件、实际提交、收费和失败恢复定位。`681a96a` 登记范围，`870da5e` 核对注册与授权，`46d442f` 隔离原生主窗口，`e64345d` 共用协议样本，`9501859` 补入口及读量对照，`3abc7ec` 支持没有内置 TOML 解析器的 Python。以下本机证据相对 `target/verification/`。

**改前和反例**　`e7a72ac` 的原有授权抽查不能同时识别漏注册、能力错窗或三处一起删掉旧接口。先在内存删除同步注册、TOML、生成 ACL、能力源或生成能力中的授权，各自均被拒绝，见 `arch01-contract/negative.log`。日常另验显式拒绝与错误窗口。项目三处各 141 条，41 个相关命令另行保留。Python 3.15 和不带 `tomllib` 的 3.9 各跑通四组接线检查，未单跑 3.10。

**API-01.3**　macOS arm64 实跑 `tools/cards/run.sh sync-native`，见 `arch01-contract/native-3abc7ec.log`。隔离 HOME、独立 dev 身份、WKWebView、临时 SQLite、项目实际 ACL 和生产同步命令。建窗前已阻断安全存储和网络。正常状态命令成功，未授权的已注册探针被拒且执行 0 次，负数参数被拒。带序号和无序号分别进到真实认证失败，窗口均收到排队、认证、失败，库中测试账号变为断开。首次试跑未加载本机向量运行库，已在测试子进程指定项目运行库目录。真实成功联网流程未跑，成功序列化、窗口更新及后处理分别用 Rust 样本、浏览器替身和现有临时库测试覆盖。

**读量对照**　`tools/cards/run.sh ui-test --sync-reads` 在 `9501859` 上运行 5 次。`arch01-reads-9501859/results.json` 与 `lib01-review-reads-a757225/browser/results.json` 的三个阶段逐项比较，命令次数和分页行数均一致。首行可点击耗时和测量条件见[对照表](../SYNC_COMMANDS.md#reads)。旧列表全量读取仍在，削减归 ARCH-02。

**既有 P1 单列**　[同名异 ID 复现](../SYNC_COMMANDS.md#writes)见 `arch01-contract/same-name.inc` 和 `same-name.log`。将 `same-name.inc` 放入 `storage.rs` 的测试模块后运行 `tools/cards/run.sh rust-test arch01_same_name_new_id_reconcile`，调用现有存储及差集函数后实际活跃数 0，预期 1，单项退出 101。已移除临时插入的诊断，`storage.rs` 与起点相同。此反例未修复，也未计入通过项。后续处理仓库身份前应先保留这条失败用例。

**完整校验**　`9501859` 的过程检查 `all-00yr4c3j/` 在补 Python 兼容时停止，状态 `INCOMPLETE`。最终在干净 `3abc7ec` 实跑 `tools/cards/run.sh verify all`，退出 0。`all-6n9k2kbj/summary.json` 与同轮日志记录构建、Rust 格式和编译通过，Vitest 52 文件 974 通过，Rust 1,526 通过、5 忽略、1 条钥匙串测试过滤，Python 24、更新清单 3、MCP 2 通过。`ui-test/results.json` 141/141，逐名保留 135 项，新增 131–136。`ui-upgrade/results.json` 5/5 均来自同轮日常。未验远端 CI、安装包、真实登录、联网同步、付费服务及外部写入。

**撤回**　测试与工具差异 `e7a72ac..3abc7ec`。按依赖逆序撤回 `3abc7ec`、`9501859`、`e64345d`、`46d442f`、`870da5e`，保留 LIB-01 交接。同步修正文档状态和用例数，再跑 `tools/cards/run.sh verify all`。若整卡撤回，连同本次文档和 `681a96a` 一并撤回即可回到 `e7a72ac`。业务逻辑、迁移与生产授权没有变动，无需回滚数据库。下一步拆分候选见[索引末尾](../SYNC_COMMANDS.md#reads)。

**统筹独立验收通过**　`03c4a77` 后更新五项验收规范，统筹在干净 `e0dac2a` 实跑 `tools/cards/run.sh verify all`，退出 0。`all-x8fzn_10/summary.json` 记录 141/141 含升级 5/5，前端 974、Rust 1,526（另 5 忽略、1 过滤）、Python 24、更新清单 3、MCP 2 通过。`arch01-independent-e0dac2a/README.md`、`wiring.json` 和 `native.log` 记录 141 个主窗口命令、41 个兼容入口、178 个错误样本全部拒绝。隔离原生窗口允许状态命令、未授权探针执行 0 次，负数拒绝，新旧请求都抵达真实同步处理器并按预期认证失败。生产成功联网、真实账号、付费、安装版和远端 CI 未验。

**独立 P1**　同目录 `identity.json` 的 8 项临时库实验有 5 项失败。除了同名换 ID 首次被隐藏，重试和旧项已移除时还会混用资料，改名顺序影响结果，移除失败时可能留下部分提交。上述缺陷阻断相应同步修复的交付，单列到 SYNC-02。ARCH-01 只验收调用、兼容、权限与回归保护。撤回该卡时保留 `e0dac2a` 的通用验收规范。

<a id="sync-02"></a>

### SYNC-02　第一段 · 仓库身份与完整快照

**首段已合入 #9 · 2026-12-12**　`b6d54e8` 的原八组实验通过，统筹补测 `target/verification/sync02-independent-b6d54e8/restore/identity.json` 有 4/7 失败。无原帖且原仓仍活跃时，旧备份同批或隔次覆盖同名新仓。明确 ID 的混合大小写和改名回导报主键冲突。`79fe103` 在原专项登记返工，`a736bdc` 只加测试。以下证据相对 `target/verification/`，统筹本地复核 `2aba70c` 和交接 `1720a1f`，18/18 通过，实跑 35 项快照与 `sync-native`，核对干净提交 `all-0905he7f` 全量报告与原用例名称。见 `sync02-independent-rework/README.md`。整卡仍开放。

**返工决定**　原实现把旧行或原帖当作换主依据，原仓仍活跃且没有帖子时漏判。040 的 `jobs` 已允许记录已完成的 `sync_stars`。`683aa36` 在发生改名或名称转手的同步事务中保存该批旧名和原 ID，标为成功，无待运行任务。这样重开和整库恢复后仍能追溯，不伪造项目或帖子。#12 的 041 将旧改名回执转入专表。将来清理任务记录或迁移仓库身份时，先迁移这些记录并重跑无原帖回归。已混写且无依据的旧资料仍无法自动还原。

| 返工验收 | 结果与复核入口 |
|---|---|
| 功能 | 旧仓 2 改名，9 同批或下次接手原名。无原帖时，无 ID 旧仓库备份被拒，旧注解跳过，9 保留 `project-9`、`new-only`、`tried` 和新标签。原仓取回名字仍受保护。空库可导入旧版。数字 ID 回导 `Owner/ToolKit` 或改名仓更新 1、新建 0，保留当前名称、链接和简介。 |
| 体验 | 旧名有冲突时提示改用带 ID 的备份，当前资料保留。重复行只处理一次，互斥行正反序都拒绝。写第二仓失败时首仓、笔记和标签一起回滚。旧注解继续返回跳过数。 |
| 架构 | `683aa36` 共用[让名计算和记录](../../apps/desktop/src-tauri/src/repository_snapshot/changes.rs)。`2aba70c` 将[匹配](../../apps/desktop/src-tauri/src/repository_snapshot/restore.rs)和[事务写入](../../apps/desktop/src-tauri/src/repository_snapshot/import.rs)分开。`storage.rs` 保留原导入签名。两类导入在写锁内核对账号和身份，既有仓库只恢复笔记、阅读状态和标签。前端、权限、费用和迁移不变。 |
| 测试 | [返工回归](../../apps/desktop/src-tauri/src/repository_snapshot_tests/restore.rs)改前 3 通过、7 失败，退出 101，见 `sync02-rework/before.log`。含统筹四组、旧注解回退、权威字段被覆盖和互斥记录。补测让名记录原子性、跨账号重复、整库恢复后共 13 项。干净 `2aba70c` 的 `tools/cards/run.sh rust-test repository_snapshot` 35/35，见 `sync02-rework/snapshot-2aba70c.log`。`tools/cards/run.sh sync-native` 通过，见同目录 `native-2aba70c.log`。主窗口 141 条，未授权探针执行 0 次，新旧请求均到认证失败。 |
| 维护 | 从[备份身份](../SYNC_COMMANDS.md#related)定位。`tools/cards/run.sh rust-test repository_snapshot_tests::restore` 只跑返工专项。原独立诊断按旧函数名拼装源码，导入职责已移出 `storage.rs`。复验可沿用原始数据和预期，调用 `AppStorage::import_repository_library_snapshot` 和 `import_annotation_snapshot`。仓内测试不依赖一次性诊断。 |

**返工全量**　统筹 `all-d_h7blmx` 的 UI 结束后，干净 `2aba70c` 执行 `tools/cards/run.sh verify all` 退出 0，`all-0905he7f/summary.json` 10 步通过。前端 974、Rust 1,561（5 忽略、1 过滤）、Python 24、更新清单 3、MCP 2 通过。与统筹报告逐名核对，原有 1,548 项 Rust 和 141 项浏览器用例全部保留，UI-01–05 来自同轮报告。`rust-check` 相比上一轮多两条未使用警告。`list_repository_sync_states` 和 `RepositorySyncStateRow` 现仅用于回滚测试，生产导入已改为在写事务内读取目标。仅用临时 SQLite 和合成快照，未连接真实 Gist 或付费服务，原生联网成功、安装版、远端 CI、与 PR #7 联合运行仍未验。

**返工撤回**　先暂停同步和两类导入，保留含改名记录的整库备份。按逆序撤回本次交接、`2aba70c`、`683aa36`、`a736bdc`、`79fe103` 可回到 `b6d54e8`。无需降级数据库。旧版读不到改名记录且会重新触发上述缺陷，核清身份前保持导入暂停。整段撤回再按首轮记录执行。逐仓待办、断点恢复、并发和进度界面仍在原卡。

**首轮本地结果 · 2026-12-12**　从 ARCH-01 文档交接 `8350fc7` 切出 `fix/sync-02-repository-identity`。`cbc3d30` 登记首段范围，`f86f161` 只加失败回归，候选代码到 `af6a696`。仅处理完整分页后的仓库身份与快照提交。统筹复核前保留 P1 状态，整卡继续开放。以下路径相对 `target/verification/`。

**改前**　统筹 `arch01-independent-e0dac2a/identity.json` 有 5/8 失败。仓内[文件库回归](../../apps/desktop/src-tauri/src/repository_snapshot_tests.rs)在原写入器上有 2 项通过、7 项失败，退出 101，见 `sync02-identity/before.log`。同名换仓首次活跃 0，重跑又算新增，改名顺序影响结果，交换名称触发唯一约束，移除失败时新仓已写入。扩展检查又复现来源转移、旧备份覆盖新仓及漏写注释仍报成功，见同目录 `history-before.log`、`target-before.log`、`gist-before.log`、`guard-before.log` 和 `rename-gist-before.log`。

**身份决定**　040 的账号与仓库全名组合仍唯一。按全名覆盖会串资料，删除原行会连带丢失关联。仅在旧名被另一 ID 占用时调整原行的显示名，保留原主键、所有者、库名和关联。快照中缺席的旧行标为已移除并保留原仓标识，原 ID 返回时恢复。关联原帖时保留原链接，在 `kg_edges` 写入规则建议，不改成人工确认。[命令索引](../SYNC_COMMANDS.md#writes)记录事务、读取方和恢复方式。本地主线 `6eb40df` 到 040，PR #7 本地对象 `48ed988` 已用 `041_capture_inbox_star`。本段无迁移，整合 CAP-01 前须按当时主线复核身份绑定、导入行留存和来源读取。

**首轮备份决定（返工前）**　仓库 Gist v1 添加可选字符串 `githubRepositoryId`，有 ID 时按接收账号和数字 ID 对应。没有数字 ID 的旧 `imported:` 行在同步时保留原资料，遇到同名远端仓库时分开存放，旧行退出活跃列表。显式导入旧备份时，旧行或原帖显示名称转手便拦截。若既无数字 ID 也无冲突记录，仍兼容原先的按名导入。040 无完整改名历史，无法保证还原其归属，不自动修复过去已混写的资料。后续有可验证的身份记录时再评估绑定。

**首轮五项验收**

| 项目 | 本机结果与复核入口 |
|---|---|
| 功能 | [专项](../quality/cases.md) .1、.5–.7 覆盖完整分页、同名换仓、原 ID 恢复、跨账号、重排、交换、去重与失败重试。`1001:9` 首次接手旧名时新增 1、移除 1、活跃 1，重跑新增和移除均为 0。原仓改名时，两种输入顺序都保留两个活跃 ID。资料库选择全部卡片状态查列表，按 ID 查详情。临时库实际执行 README 保存、入队和规则归类，仅新增仓 9 入队一次，单行付费授权为空。 |
| 体验 | 完整空快照可将旧仓标为已移除，原 ID 返回会恢复资料。分页中断、矛盾身份、写入或提交失败时保留旧快照，既无成功通知也不启动后处理，解除故障后可重试。另一数据库连接在入库通知时可见新仓，归类变化再通知。无序号调用仍有最终摘要。前端和单仓入口不变。 |
| 架构 | `e415384` 将[身份和通知](../../apps/desktop/src-tauri/src/repository_snapshot/mod.rs)与[事务](../../apps/desktop/src-tauri/src/repository_snapshot/store.rs)分开。`3029f33`、`e8d7aca` 保留来源和注解。`1a6216a`、`af6a696` 防止旧备份覆盖新仓。`7158a5c` 移除按名称覆盖的旧写入器。`c14ac06` 核对注释、移除及提交结果。[接线检查](../../tools/cards/sync_contract_test.py)连查命令、分页、事务、两阶段出口，行为由[后处理测试](../../apps/desktop/src-tauri/src/repository_snapshot_tests/effects.rs)覆盖。 |
| 测试 | 干净 `af6a696` 执行 `tools/cards/run.sh rust-test repository_snapshot`，22/22。`tools/cards/run.sh sync-native` 通过，主窗口命令 141，未授权探针执行 0 次，负数拒绝，新旧调用均到认证失败。见 `sync02-identity/snapshot-af6a696.log` 和同目录 `native-af6a696.log`。完整结果见下文。 |
| 维护 | 改身份和事务从[同步命令索引](../SYNC_COMMANDS.md#writes)进入，改备份按[历史资料回归](../../apps/desktop/src-tauri/src/repository_snapshot_tests/history.rs)核对。依次跑本表专项、原生检查及 `tools/cards/run.sh verify all`。撤回方法和未测项见下文。 |

**完整校验**　`tools/cards/run.sh verify all` 退出 0，`all-f_j3wklu/summary.json` 记录 10 步通过。构建、格式与编译通过，前端 974、Rust 1,548（5 忽略、1 条钥匙串测试过滤）、Python 24、更新清单 3、MCP 2 通过。与 `all-x8fzn_10` 逐名比对，保留 1,526 项 Rust 和 141 项浏览器用例，`ui-test/results.json` 141/141，`ui-upgrade/results.json` 的 UI-01–05 逐项来自同一轮。原先三项许可证或归档测试中按名覆盖的断言改为分别查新旧 ID。导入后同步的旧测试改验相同数字 ID 合并，另测无 ID 行保留并隔离。在 `all-425i70vq` 的 Rust 测试结束后，又复现旧备份覆盖新仓的情况，触发条件是原仓改名后仍然活跃。修正后的结果以 `af6a696` 为准。

**撤回**　先暂停同步与导入，保留当前数据和可核验的备份。逆序撤回本段交接文档、`af6a696`、`c14ac06`、`7158a5c`、`1a6216a`、`e8d7aca`、`3029f33`、`e415384`。整段撤回再撤 `f86f161` 和 `cbc3d30`，保留 `8350fc7`。没有数据库降级步骤。旧实现无法读取新增的原帖绑定，重开同步或导入会重新暴露串仓风险。先在隔离库核对身份、笔记和来源，避免用旧备份覆盖新资料。

**限制与未验**　仅用合成数据与临时 SQLite 040。原生窗口验证到认证失败为止，成功路径使用替身响应、实际存储和事件测试。整库恢复替换凭据重置回调。未测生产登录和联网成功、实际 Gist 读写、付费、安装版、远端 CI 或与 PR #7 联合运行。账号验真写入独立于快照事务，提交成功后进程退出仍可能漏排。

<a id="sync-02-followups"></a>

### SYNC-02　第二段 · 提交时记下待办，中断后续做

**第二段后端已合入 #9 · 2026-12-12**　从 `114e5ed` 切出 `fix/sync-02-durable-followups`。统筹在 `2aba70c` 的提交通知中退出，重开后新增仓仍在，两张任务表都没有对应记录，再同步的新增列表为空。改前证据见 `target/verification/sync02-independent-rework/exit/full/results.json`。

**统筹复核与返工**　`25e9efc` 的快照 50、队列 99、原生与全量核对通过。统筹在 `target/verification/sync02-backend-independent-25e9efc/late/full/results.json` 复现两个 P1。新仓 README 超时，首张卡结算后再补回内容，派生的普通任务在零日额度旧全量窗口、切到其他账号时各触发 1 次模型替身，对照 0 次。先写仓内独立回归，再统一新仓、README 变化与旧队列的保护。验认领前后、重试、账本和全量收尾，保留显式授权与已确认卡片。复用现有结构，撤回前暂停队列并关闭旧授权窗口。暂不启动界面。统筹补测 `target/verification/sync02-backend-independent-25e9efc/fair/full/results.json` 还发现 8 仓中前 6 个持续失败，连续三轮未尝试后两仓，旧全量窗口也未正常收尾。补验熔断、时间、并发限制下的跨轮顺序。

**目标和边界**　完整快照、批次和逐新增仓库的 README、排队、规则归类进度一起提交。启动恢复和同步后仅续做未完成项，步骤可查原因。外部请求在事务外。复用 040 的 `jobs`、`ai_jobs` 和活跃目标约束，改名凭据 `stars-rename:v1:` 独立保留。当时主线到 040，现行 041 以 #12 为准。禁止对没有待办的历史仓库自动补排或沿用旧额外授权。

**验收和撤回**　先提交独立失败回归。按 SYNC-02.2、.3 后端在文件库验证四处退出、两次重开、再同步、慢请求、故障、账号与取消、双消费者、暂停、零额度。复跑首段、原生与全量。撤回前暂停同步及消费者，保留整库和待办，不清表。逐仓界面和 .4 与单仓 Star 的真实并发另验，整卡开放。

**改前与故障证据**　以下路径相对 `target/verification/`。`71c595b` 只增加[文件库子进程回归](../../apps/desktop/src-tauri/src/repository_snapshot_tests/durable_followups.rs)。在成功通知中直接退出，重复同步新增为 0。按活跃仓库、README、整理任务、规则关联顺序，`sync02-durable/before.log` 实测为 `(1,1,0,0)`，预期 `(1,1,1,1)`。`9359b9b` 的 `claim-before.log` 还复现旧全量窗口下零额度能领 1 条、切号仍能领旧任务。`local-before.log` 记录只有本地补排仍索要凭据，已确认无 README 的仓重复请求 2 次。以上失败均已加入回归。

| 检查项 | 后端自测与交接 |
|---|---|
| 功能 | `78bdcb0` 将最新批次摘要和首次新增 ID 的待办与快照一起提交。`9359b9b` 让启动与同步共用[续做入口](../../apps/desktop/src-tauri/src/durable_followups/mod.rs)。`bfcddfd` 扩到 C、D 两仓。分别在入库、README 保存、入队、归类提交后退出，重开两次再同步，两仓各有一份正确的 README、规则关联和一条无单行授权的任务。模拟已完结任务仍不重排。 |
| 体验 | [慢请求与回滚](../../apps/desktop/src-tauri/src/repository_snapshot_tests/durable_followups/recovery.rs)中 C 等待时两仓已可查，另一连接能提交，D 已完成三步。C 超时仍入队，归类等待说明，重试只抓 C。换号或改名时丢弃过期响应，同名新仓另记，取消后跳过未完成步骤并取消未开始的普通任务。`12ceff8` 让本地补排无需联网或凭据，确认无说明时等新推送再检查。界面仍只显示原信息。 |
| 架构 | [存储](../../apps/desktop/src-tauri/src/durable_followups/store.rs)按账号和仓库 ID 读 `progress`。批次摘要每账号只留最近一次，逐仓保留原批次。按库使用空文件 `.follow.lock` 互斥，退出由系统释放。[各步事务](../../apps/desktop/src-tauri/src/durable_followups/steps.rs)重新核对账号、ID、名称、批次与活跃状态。任何一步的进度写入出错，该步业务写入同时回滚。`62a938e` 在[认领和请求前](../../apps/desktop/src-tauri/src/durable_followups/authorization.rs)限制新任务的账号及授权。 |
| 测试 | 干净 `12ceff8` 执行 `tools/cards/run.sh rust-test durable_followups` 15 项通过（含子进程入口），`rust-test repository_snapshot` 50 项通过（含首段 35 项），`sync-native` 通过。见 `sync02-durable/` 的 `follow-12ceff8.log`、`snapshot-12ceff8.log`、`native-12ceff8.log`。主窗口命令 141，探针执行 0 次，负数拒绝，新旧调用均到认证失败。[模型替身](../../apps/desktop/src-tauri/src/repository_snapshot_tests/durable_followups/spending.rs)在零额度、暂停和换号时合计 0 次，恢复有效账号及日额度后 1 次。无待办旧仓缺卡不补排，改名记录保留。 |
| 维护 | [命令索引](../SYNC_COMMANDS.md#writes)和[接线检查](../../tools/cards/sync_contract_test.py)覆盖启动恢复、完整快照、提交后通知与原命令。重跑上述专项及 `tools/cards/run.sh verify all`。若未来清理 `jobs`，保留逐仓进度与独立的改名记录。计费时段的整体改造仍归 COST-01。 |

**全量校验**　`all-gipc2p8i/summary.json` 记录干净 `12ceff8` 的 `verify all` 退出 0，10 步通过。构建、格式、编译通过，前端 974、Rust 1,576（另 5 忽略、1 条钥匙串测试过滤）、Python 24、更新清单 3、MCP 2 通过。与 `all-0905he7f` 逐名核对保留原 Rust 1,561 和浏览器 141 项，新增 Rust 15 项。`ui-test/results.json` 141/141，`ui-upgrade/results.json` 的 UI-01–05 与同轮原始记录一致。首段旧状态行和查询改为仅测试编译，编译警告由 21 条降至 19 条。旧改名回归中「只有一条」限定为改名记录，保留零 AI 任务断言，新增批次与逐仓记录由独立用例核对。

**撤回**　先暂停同步与整理队列，停止全量整理，保留待办、账本和当前备份。逆序撤回本次交接文档、`12ceff8`、`bfcddfd`、`62a938e`、`9359b9b`、`78bdcb0`、`71c595b`、`39570ed`，保留 `114e5ed`。无需降级数据库。旧版不会续做这些待办，也缺少本段按账号及授权时间的限制。切回前用隔离库核对账号、待办、授权及费用，核清前保持队列暂停。

**当时范围**　仅测临时 SQLite、合成账号、替身和隔离原生认证失败。未验真实凭据、联网成功、付费、安装版、远端 CI。.3 见 #10，.4 见 #12。入库先发事件，命令仍在后处理结束时返回。抢锁失败者不等待，新待办若未被本轮覆盖，留到下次启动或同步。

#### 第二段后端返工 · 已合入 #9

**独立复验**　见 `target/verification/sync02-backend-independent-rework/README.md`。首轮 10/19，补读派生任务的认领、请求、用量、旧窗口收尾及连续熔断问题返工后 `9823801` 和交接 `522a505` 复验 19/19。统筹另跑首段 18 组、快照 64 项、队列 99 项和隔离原生检查，核对同一干净代码的 `all-ciqhs3hj` 全量与旧用例名称。上述范围有重叠。整卡开放，未验范围见下文。

**改前**　`342b688` 登记统筹 P1。`a29bb33` 的仓内失败回归使用隔离文件库、自建账号和模型替身。以下路径相对 `target/verification/`。`sync02-derived/before-all.log` 为 17 过、7 败。旧全量窗口下零日额度、切号后认领、认领后切号各到达模型 1 次，日用量漏算 12,000 的预留。仅剩无资格新仓时旧窗口未结束。连续三轮均只请求 91–96。补测 `scan-before2.log` 还复现非当前账号可补排，全量整理算入其他账号的仓库。

| 检查项 | 返工结果 |
|---|---|
| 功能 | [派生任务回归](../../apps/desktop/src-tauri/src/repository_snapshot_tests/durable_followups/derived.rs)从正常同步的 README 超时开始。用 `finish_job` 结算合成首卡 110 token，补入未确认卡片，再同步补回 README 两次。只多一条优先级 5 的普通任务。旧全量窗口加零额度、关窗加零额度、切号和暂停均无法认领。认领后切号、暂停、取消收藏、取消任务或关闭额度，模型调用均为 0，追加预留被拒，结算后仍为 110。已确认卡保持不变。 |
| 体验 | `9412a33` 将没发出请求的仓留在原状态。按[重开用例](../../apps/desktop/src-tauri/src/repository_snapshot_tests/durable_followups/fairness.rs)，8 仓首轮 6 个持续报 403 后熔断，第二轮 97、98 都拿到说明和归类，第三轮只重试另 6 仓。解除故障后每仓各 1 份说明、规则关联及任务。时间预算为零时连续两轮不发请求，重试后不重复入队。并发、熔断、时间和数量上限保持原值。 |
| 架构 | `e18de91` 统一[资格与用量](../../apps/desktop/src-tauri/src/durable_followups/authorization.rs)，按任务来源或仓库身份复核。`c2997d6`、`9823801` 补验并限制 README 变化评估、全量补排和旧版缺卡入口的账号范围。重试预留沿用原任务资格，旧窗口只剩不适用的新任务时正常结束，剩余和该轮用量均为 0。新任务仍在普通队列。 |
| 测试 | [授权与账本](../../apps/desktop/src-tauri/src/repository_snapshot_tests/durable_followups/derived/scan.rs)验证日额度足够时正常调用 1 次，含首卡共 220 token。修复 JSON 时共调用 2 次，含首卡共 330。首次返回后关闭额度只记已发生的 110，含首卡共 220。旧随机 ID 和新 ID 的预留都在收尾时结清。显式单张重做及本次全量确认可用。旧 README 写前换主用例明确第二账号的时间早于当前账号，并新增两次回调均实际进入的断言。 |
| 维护 | 在 `9823801` 依次执行 `tools/cards/run.sh rust-test` 加 `durable_followups`、`repository_snapshot`、`jobs::tests`、`card_handler::tests`、`readme_follow::tests`，分别通过 29、64、99、64、78 项。见 `sync02-derived/` 内带提交号的日志。`sync-native` 通过，主窗口命令 141，未授权探针执行 0 次，负数被拒，新旧调用均到隔离认证失败。 |

**完整校验**　干净 `9823801` 实跑 `tools/cards/run.sh verify all` 退出 0。`all-ciqhs3hj/summary.json` 记录 10 步通过。构建、格式和编译通过。前端 974、Rust 1,590（另 5 忽略、1 条钥匙串测试过滤）、Python 24、更新清单 3、MCP 2 通过。与 `all-gipc2p8i` 逐名核对，保留原 Rust 1,576 和浏览器 141 项，新增 Rust 14 项。`ui-upgrade/results.json` 的 UI-01–05 与同轮 `ui-test/results.json` 一致。

**兼容和边界**　无新增迁移。保留旧行的 ID、单行授权及原始用量。首段优先级 3 和旧 README 优先级 5 的无前缀任务，即使无待办也按仓库身份复核。不能只凭旧窗口仍有效就放行稍后新增的任务。按时段重算日用量时，这类任务的花费仍记入日额度。本轮明确确认的新补排绑定确认时间。跨功能冻结整轮名单、统一估算和停止阈值仍归 COST-01。本次仅用临时库和替身，未验真实服务、付费、安装包、远端 CI 或 PR #7 联合运行。.3 界面和 .4 单仓 Star 真实并发继续开放。

**仅撤回本轮**　暂停同步和队列，关闭全量窗口并核对在途费用，保留待办和账本。逆序撤回本次交接文档、`9823801`、`c2997d6`、`e18de91`、`9412a33`、`a29bb33`、`342b688`，回到 `25e9efc`。旧版仍有上述 P1，不能直接恢复自动消费。核清派生任务、账号与授权后再切换。整段撤回再按上文执行。

<a id="sync-02-item"></a>

### SYNC-02　第三段 · 在资料库查看这个项目，只重试没完成的一步

**已合入 #10，详情交互见 #17 · 2026-12-13**　从 `2a85e96` 切出 `feat/sync-02-item-progress`，已同步主线 `7e6576f`。资料库主详情走 `useViewSelection`，其他抽屉还用 `useLibraryDetail`。改前 `ItemDetail` 缺卡提示按全局队列推断，不能说明当前项目卡在哪里。现有 `retry_failed_ai_jobs` 面向整批，不能直接绑定到单仓按钮。

**验收**　仅在当前资料库详情读取账号与稳定 ID 对应的入库、项目说明、场景归类、排队和中文说明生成状态。正常收起，异常给出原因和可执行动作。缓存、持久步骤与真实任务交叉核对。只重试指定步骤，复核当前账号、活跃身份、步骤版本及已有卡片。旧项目没有待办时不自动补排。验证慢请求、重开、事件丢失及乱序、前后台、改选、双击、确认与取消、额度和暂停。保留筛选、焦点、滚动、旧命令和单仓入口，键盘实测宽窄窗。按 `sync-native`、专项和干净 `verify all` 交接。

**约束和撤回**　新增只读与单步重试命令，随主线使用 041，复用后续步骤事务、队列与额度保护。临时库和隔离替身，先留失败回归与截图。撤回先停重试，前端和命令注册、权限、生成清单配套撤回，保留第二段及待办和账本。.4 与 CAP-01 的并发回归和 COST-01 授权检查随主线联验。

**改前与返工**　证据路径相对 `target/verification/`。`51fbe9c` 登记范围，`b612912` 的 137 在原界面能选中待整理项目，找不到「重试项目说明」。见 `sync02-item/before/results.json` 和 `sync02-item/before/pending.png`。首轮实际操作还发现连续回车会收起面板，生成后列表仍提示缺一张。`sync02-item/manual-before.log` 另复现手动补读 C 时 D 排队被整库锁拒绝。修正后，键盘焦点留在当前步骤，计数随所选项更新，慢请求不再阻止同进程其他项目恢复。

| 检查项 | 第三段交付与证据 |
|---|---|
| 功能 | 资料库 → 当前项目 → 进度。成功读取即确认已入库，分列项目说明、场景归类、排队、中文说明。只恢复点击的那一步。后端按当前账号、稳定 ID、步骤和版本检查。确认没有 README 可继续归类，单步补读成功不连带手动执行其他步骤。已取消、已确认及没有相应任务的旧项目无生成重试。零额度重排仍不能认领，不新开费用授权。 |
| 体验 | [137–142](../../tools/dev-ui/item-progress.mjs)覆盖筛选、键盘连按、双击、延迟、重开、切号、改选、乱序、漏事件、回前台、取消和额度。第 140 项用 250 个项目，先后选择 1、60、61，收到 250 条通知后只补读 61 一次，搜索焦点及滚动位置不变。`sync02-item/after/results.json` 留有命令参数。同轮全量 `all-7x7t1mu1/ui-test/` 中 `pending.png`、`generated.png` 为 1400 × 900，`narrow.png` 为 720 × 560。 |
| 架构 | `ad7199c` [只读快照](../../apps/desktop/src-tauri/src/durable_followups/item/mod.rs)、[队列](../../apps/desktop/src-tauri/src/durable_followups/item/queue.rs)、[单步执行](../../apps/desktop/src-tauri/src/durable_followups/item/retry.rs)与主窗口授权。`bc2a261` 保留跨进程库锁，同进程按项目互斥。`dfe4391`、`9b48fc0` 将[订阅](../../apps/desktop/src/hooks/use-item-progress.ts)、[状态文案](../../apps/desktop/src/lib/item-progress.ts)和[面板](../../apps/desktop/src/components/library/item-progress.tsx)分开。只为可见详情查询，改选丢弃旧回执，保留原单仓与整批入口。 |
| 测试 | `41d78c8` 扩展浏览器验收，`9b48fc0` 增补计数和键盘断言。[临时库](../../apps/desktop/src-tauri/src/repository_snapshot_tests/durable_followups/item_progress.rs)覆盖同仓互斥、异仓排队、关闭重开、切号、改名、移除、确认卡、用量和后开启的整理时段。`sync02-item/native-9b48fc0.log` 核对 143 项注册与授权，隔离窗口实际执行读取和排队，过期版本、未知步骤、错误账号被拒绝，原有新旧同步和未授权探针仍通过。 |
| 维护 | 入口与字段见[命令索引](../SYNC_COMMANDS.md#item)，执行[测试计划](../TEST_PLAN.md)。所有专项用 `tools/cards/run.sh`。`rust-test item_progress` 7、`durable_followups` 35、`repository_snapshot` 70、`jobs::tests` 99、`card_handler::tests` 64、`readme_follow::tests` 78 通过，组间有重叠。`web-build` 后 `ui-test --item-progress` 6/6。原生另跑 `sync-native`。 |

**干净全量**　`9b48fc0` 的 `verify all` 见 `all-7x7t1mu1/summary.json`，十步通过。Rust 1,597 通过、5 忽略、1 条系统钥匙串过滤，编译警告 19 条，与上轮相同。Vitest 978、Python 24、更新清单 3、MCP 2 通过。浏览器 147 项含同轮提取的 UI-01 至 UI-05。逐名对照 `all-ciqhs3hj` 保留旧 Rust 1,590 项和浏览器 141 项，新增 7 与 6 项。交接提交只更新文档。

**限制**　使用临时库、合成账号和替身。浏览器验证生产构建的交互，原生隔离窗口只测指定命令和权限，未联调真实 GitHub、钥匙串、付费模型、安装包、远端 CI 或 PR #7。事件持续丢失且没有前台切换时，进入详情的两次补读结束后可用「刷新进度」。同屏保留当前选择，筛选结果集合下次正常查询时重算。其他抽屉仍沿用原提示。第三段已合入 #10，后续调整见 #17。

**撤回第三段**　先停止发起重试，等待在途响应与账本结算。逆序撤回本交接、`9b48fc0`、`bc2a261`、`41d78c8`、`dfe4391`、`ad7199c`、`b612912`、`51fbe9c`，前端与命令、ACL 和清单成套切回 `2a85e96`。无新增迁移，保留已提交步骤、任务及用量，不倒库或重新排队。复查原权限、同步、启动续做和额度保护。

## DATA-01　单账号升级和恢复

**目标**　039、040 可直接升级到 041。按稳定仓库 ID 对账人工资料、出处和用量，恢复后重新取得消费授权。

**范围**　DATA-01.2–3，复用 CAP 的 041。两种 Gist v1 只恢复各自携带的字段。仓库名被占用时，按稳定 ID 回导旧仓、新仓和无关仓，覆盖空库、原库、重复导入及损坏快照回滚，见[恢复范围](../ARCHITECTURE.md#单账号恢复范围)。

**验收**　旧库 WAL、重复迁移、中断、损坏备份、同号异构和高版本。替换后重试不再覆盖资料，撤销失败停止启动。

**未测与撤回**　.1、.5 多账号留 P2，.4 安装升级留 M1。停消费者，保全新增资料与账本，再用已验证的迁移前备份回退。

**状态**　Draft #19 另用 `50274e4` 与 `c4a2180` 两套旧代码打开配套合成快照，各重开两次。真实安装升级另验。基础改动[已合入 #13](https://github.com/xiexiuyu-blip/GitHub-Stars-AI-Tools/pull/13)。

## API-01　外部检索仅使用公开命中字段

**目标**　外部读取只看当前账号，私人笔记、收集原文、README 和本机路径不参与命中、总数和排序。

**范围**　API-01.1–3、FIND-01.2 本地合成样本。保留外部三字段范围，命中依据只给字段名。MCP 保持既有响应字段。

**验收**　检索和剪藏分权、轮换旧值失效、拒绝零业务写入、私密词等同空结果。隔离窗口实调权限，MCP 仅健康和检索 GET。

**未测与撤回**　.4 外部内容专项及真实账号、外部模型留后续。若回退，先关闭外部检索，避免旧版混入其他账号。

**状态**　[已合入 #14](https://github.com/xiexiuyu-blip/GitHub-Stars-AI-Tools/pull/14)。

<a id="inbox-01"></a>

## INBOX-01　回到收集箱后，撤销仍作用于当前列表

**先复现。** 从 #18 的 `875e636` 出发。全局提示在 [main.tsx](../../apps/desktop/src/main.tsx) 中持续存在，[App.tsx](../../apps/desktop/src/App.tsx) 切页却会卸载收集页。返回后点旧提示，旧实例写入成功就退出，新实例没有重读；此时再点残留的「恢复」才会误写第三次。12 月 17 日在主线及组合版组件替身上复现，非正式库事故。

**开发边界。** #18 实现人负责收集页及 `useInboxWindow`。区分当前账号、条目及操作是否仍有效；撤销成功后让活跃列表更新，别让旧操作覆盖较新的决定。只重试失败的步骤，不靠强制切页、整页重载或取消有效撤销解决。无需改 Star、迁移或全局提示时长。

**交付。** 把 [INBOX-01.1–2](../quality/cases.md#inbox-01) 加进收集箱专项并复跑原 17 项。交独立复核者看同一输入的行、计数和写入顺序。撤回时仅撤本卡增量，保留 #18 原返工；错误写入仍可复现就不放行。

<a id="lib-02"></a>

## LIB-02　项目完成整理后，筛选结果不跳项

**先复现。** [#10](https://github.com/xiexiuyu-blip/GitHub-Stars-AI-Tools/pull/10#discussion_r4905038839) 已合入，另开前端修复。主线 `fb9b90d` 的 [进度回调和加载更多](../../apps/desktop/src/pages/v2/library.tsx) 只更新行和部分计数，筛选集合缩短后仍从偏移 80 追加，留下 1、漏掉 81。普通阅读状态变化的 UI-04 不覆盖这条路径。

**开发边界。** 只在进度变化影响当前集合时重新核对分页。复用 [已展开范围读取](../../apps/desktop/src/lib/library-range.ts) 和[选择保留](../../apps/desktop/src/hooks/use-view-selection.ts)，让在途旧页失效，统一更新有序 ID、数量、下一页和详情。不要每次进度通知都全库重读，不改后台任务或消费授权。

**交付。** [LIB-02.1–2](../quality/cases.md#lib-02) 加入单项目进度专项，保留 137–142、阅读状态和返回定位回归。交出请求偏移与完整 ID 差异。撤回仅涉及本卡列表刷新逻辑，不撤 #10。

<a id="cap-01-ui"></a>

## CAP-01.5　从收集箱直接收藏一个仓库

**阶段 2 第一项。** 从[仓库行](../../apps/desktop/src/components/capture/inbox-card.tsx)展示当前账号；明确区分「在 GitHub 上 Star」「补本机同步」「查看资料库」。前端复用 [starInboxRepository 和 reconcileInboxRepository](../../apps/desktop/src/lib/api.ts)，后端复核既有契约、权限与重复操作。仅在明确点击 Star 后允许远端写入。

**回执与恢复。** 按 [InboxStarResult](../../apps/desktop/src/lib/contracts.ts) 区分结果：`imported` 按 `repositoryId` 进入详情；`starred_pending_sync` 提示远端已成功，重开后只补本机同步；再次收藏也必须在远端写前持久标记本条目待核对。同仓另一条已完成链接仍可回看；确认中断后，即使旧页面再次发 Star，也不能在核对前补发 PUT。`unstarred` 不覆盖同一稳定 ID 的最新全量状态；确已取消时按 `retainedLocally` 说明本机是否留存；`failed` 显示错误，允许重试原动作。补同步失败不得转成 Star，切换账号后旧回执不得更新新页面。

**交付。** 按[单仓用例](../quality/cases.md#cap-01-ui)验证入库、待同步、远端取消和失败恢复。重开可续做，已入库的项目可按 ID 找回，保留备注与推荐出处。无批量 Star、无新增付费途径；撤回入口不反向取消远端 Star。无账号本机留存另走 CAP-02。

**候选验证。** `ui-test --inbox-star` 与 `ui-test --inbox` 检查浏览器命令和回看路径，`rust-test capture_inbox` 用临时库及回环服务核实真实请求。先收集再全量同步的未绑定项不能仅凭同名进入资料库；稳定身份不能交叉核实时停止。旧链接本身不能证明过去属于谁；尚未绑定时显示当前候选的数字 ID，由用户确认关联，再按账号、让名记录和只读远端结果核实。详情临时定位不改原资料库筛选，返回时优先恢复原行控件。保留 01–163、UI-01–05 和 REL-01 核验；未操作真实 GitHub 或安装版。

**试用小修。** 单仓操作的行内回执不在视口时，用一条提示带出仓库名和可用的资料库入口。切换筛选后收起旧提示并保留归档撤销。撤销优先，暂避的新版提示仍有效时恢复。窄窗压缩空预览，目标换主使用警告样式。用 `ui-test --trial-inbox` 验证 188–192、194。

## 第一批交付演示

在隔离环境模拟一批新收藏。其中一个 README 超时、一个旧仓库被改名、一个条目已有人工说明。停在资料库同步，中途退出后重开。核对项目、来源、人工说明、逐仓待办和账本。再从全局搜索打开一项、编辑问题、重查并复制。把命令结果、恢复前后计数和交接内容摘要交给独立复核者。尚缺原生环境或某张前置卡时，逐项写明未验范围。

## REL-02　macOS 应用内新版提醒

本卡与收集箱独立。关于页复用原更新面板入口，提醒状态不传入安装器；原生仅接受本机配置查询和固定源只读检查。不动版本、迁移与分发端点。详见[清单字段、发版顺序与撤回](../release/macos-trial-notice.md)。单卡 171–176、187 与主线的 01–163、UI-01–05 一起强制验收。187 用同一存储验证手动升级不重开已关闭的自动检查；与 CAP-01.5 联验时同时保留其 164–170、177–186。 试用小修另跑 193，核对暂缓和跳过在重开、手查及切换版本、来源或架构后的面板操作。

## REL-01　候选与恢复点

**范围**　按[离线清单](../HANDOFF.md#rel-01)核对本提交全量报告、版本、041、构建摘要、平台和旧代码基线。验证错误提交、旧页面、报告缺项、更新开关和包摘要不一致时失败。撤回本组检查及报告字段即可，无迁移。

**待验**　真机安装、平台签名、配套数据备份与新增资料保全按目标版本单列。本卡不执行发布。
