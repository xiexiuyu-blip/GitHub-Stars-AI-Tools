# Fox Stars Lab 测试计划

适用于[升级任务](ROADMAP.md)、每次缺陷修复和后续新需求。验收回答四个问题。用户能否完成任务，失败能否恢复，数据与花费是否正确，旧版本能否安全过渡。结果必须指向本次提交、环境、输入与实际输出。

本轮按[体验、发布、收集与性能分工](plans/next-cycle.md)测试。维护者验证[GitHub 发布](release/macos-trial-notice.md)和数据保留，使用者按[安装说明](release/mac-trial-checklist.md)自行下载。

## v2.3.1 双端维护验收

- 资料库、今日、找方案和阅读窗核对长按、焦点、撤销、通知与跨页草稿。阅读缓存分别压满来源和分段，复验归档恢复、链接和未核验的搜索结果。
- COST-02 复核写锁期间取消、两种协议部分及零回执、历史估算结转与清空。DATA-01 使用损坏副本、延迟导入、同结构 046 升级及配对回退。API-01 比对跨账号导出和仅公开字段的检索。
- `ui-test --reading-handoffs` 的 470–473 在临时库复现试用保存失败与下一份编辑先后取消、同页跳转到原帖的焦点、旧记录缺少稳定身份时的核对提示。440 继续验证已保存回执晚到。
- 保留 039–045、原浏览器用例编号及原生权限探针。分别记录 Windows 布局模拟、托管安装和实机验证范围。

## v2.3.0 双端候选

- 以同一提交生成两个正式标识候选。核对五处版本、应用标识、平台、签名实际状态、包内路径与摘要。用 2.2.2 客户端样例核验本平台文件名、同版本不再提醒，公开附件另做匿名下载复核。
- 完整浏览器集保留 446 的 README 相对链接和 447 的窄窗字号。原生验证单独记录窗口驻留与退出、授权、恢复重启和清空重进。Windows 布局模拟、托管安装与 Windows 11 真机操作分别记录。
- 先跑 039–045 升到 046 及对应旧程序回退，再按 [DATA-01.6](quality/cases.md) 核对跨系统传递。费用记录随整库恢复，旧设备的付费权限不能在新机继续生效。
- `release_readiness.py` 的恢复基线为 v2.2.2 对应的 043 提交。每个安装包分别提供实测 SHA-256 和同一份干净候选的 `verify all` 报告。离线通过后仍需单独授权才发布。

## 1　AI 从这里开始

**先核对需求。** 从[需求池](backlog/README.md)的 B 编号找到用户目标、依赖和失败恢复条件。按路线图任务到下表查测试，保留实际结果及未测项。`tools/cards/run.sh script-test` 离线检查编号、状态、所属主题、来源、双向链接和任务验收映射。评审时另核对真实场景与验收质量。

**先选验证范围。** 文档和治理调整先查相对链接、引用和 `tools/cards/run.sh script-test`，脚本行为变化另补隔离反例。应用改动先跑对应专项，再按下表核验组合。文档检查、浏览器、原生窗口、真机升级和发布下载分别报告结果。

先读 [AGENTS.md](../AGENTS.md)。按[接手指南](HANDOFF.md)准备依赖。使用仓库根目录、合成数据、临时 SQLite、模型和网络替身。浏览器需 Node 版 Playwright 与兼容浏览器，本机包不在 Node 搜索路径时设置 `FSL_PLAYWRIGHT_PATH` 指向该包目录，使用系统 Chrome 时设置 `FSL_BROWSER_CHANNEL=chrome`。详见[环境与夹具](../tools/dev-ui/README.md)。

```bash
git status --short --branch
git rev-parse HEAD
tools/cards/run.sh verify all
```

**每次选一种范围即可**。浏览器旅程按受测提交的 [验收编号](../tools/cards/verify.py) 逐项核对，五项升级用例只计一次。不带参数默认 all。过程保留独立步骤的结果。输出在命令打印的 `target/verification/<本次目录>/`，已从 Git 排除。记录 `summary.json`、失败步骤日志、`ui-test/results.json`、`ui-upgrade/results.json` 及失败截图。原始日志可能含本机路径，分享时只用脱敏摘要。

| 命令末尾 | 实际执行范围 | 怎么使用 |
|---|---|---|
| `verify baseline` | 共享包与前端构建、Vitest、Rust 格式/编译/库测试、Python 脚本、更新清单和 MCP 的 Node 测试、受测提交的全部日常浏览器旅程（含 UI-01 至 UI-05） | 核对既有行为。Rust 排除一条系统钥匙串测试，默认忽略项另列 |
| `verify upgrade` | 构建 + UI-01 至 UI-05 五条升级验收 | 单独复核升级问题，五项全部必过 |
| `verify all` | 执行 baseline，从同轮完整日常报告单列五项升级结果。构建和各旅程都只跑一次 | 建立基线、跨域改动、合入前和候选版使用。不会发布、启动正式应用或调用真实模型 |

返回 0 表示所选自动检查全部通过，1 表示至少一步失败，2 表示被阻塞或参数错误。两者并存时返回 1，逐步看 `status`。执行中断的报告停在 `INCOMPLETE`。环境缺失、零命中、过时构建、缺证据和未执行项都不能签为通过。原始进程失败要先区分编译、环境、测试自身或产品行为。[CI 的浏览器作业](CI_GUIDE.md)和 `verify` 共用编号校验。`all` 的 `ui-upgrade/results.json` 和汇总步骤用 `derivedFrom` 标明来源，保留五项原始结果，失败截图在 `ui-test/`。提取步骤没有单独的进程退出码。日常报告缺失或无效时提取标为 `BLOCKED`。独立 `upgrade` 仍有自己的进程、日志和截图。

## 2　按任务找验收

下表记录各任务立项时的基线。WIN-01 的工程前置已随 #39 和 #40 合入，当前进度见[路线图](ROADMAP.md#public-roadmap)。Windows 干净机与可见桌面分别留证。双端备份互导另验 DATA-01.6，原有老库回退记录保留。

### 新增双端场景 · 尚待开发验证

| ID | 验证方法 | 通过条件 |
|---|---|---|
| DESK-01 | 隔离原生窗口、定时器开关及备份专用重启，见 DESK-01.1 和 DATA-01.6 | Mac 隐藏、唤回且显式退出；Windows 不驻留 |
| COST-02 | 模型替身、旧偏好、费用账本和后台队列，见 COST-02.1–4 | 按需自定义接受 0 或 2 万至 200 万的整数；恢复全局权限不唤醒独立暂停，预留、待核对和实付可逐笔对账 |
| UX-03 | 原位笔记、空库和混合候选，见 UX-03.1–3 | 不重做五态，不丢手改，不串仓，两个入口不重复入库 |
| READ-01 | 固定翻译替身，见 READ-01.1–5 | 原文、锚点和代码保真，私密字段不发出，可续读、取消和复用缓存 |
| FIND-03 | A 段验 FIND-03.1、.3–4 与 .2 的公开范围，B 段补齐双源和追问 | 搜索平台与宿主独立，硬条件可核实，偏好不误删。限流时可降级 |
| DISC-02 | 固定图源和规则，见 DISC-02.1–2 | 看图不改变结果顺序，规则可人工编辑和离线复用 |

详见[双端样本](quality/cases.md#dual-platform)。双端共用底层样本，分别记录 macOS、Windows 上的可见交互、快捷键与剪贴板。只跑了自动化就注明覆盖层级。

<a id="release-pages"></a>

### 双端候选的更新列表验证

按 #41 的候选协议测试，区别于已发 Mac 版。每页 5 条，若满页且没有适用附件，只向固定仓库本地构造下一页 API 地址，最多 4 页。构造首页 304、后续页附件新增、移除、替换及错平台的样本。未遍历完即达上限时不能报“已是最新版”。这里只约束本软件更新，不限制搜索其他项目的证据来源。

### 原有任务

一行对应路线图一张卡。**“已有”指现成检查能保护部分行为**。后列是完成该卡还需证明的结果，不能靠运行 all 自动获得。原始 11 组 46 个专项场景及后续追加场景的夹具、动作、结果与定位见[专项用例库](quality/cases.md)。新增卡同步加一行，编号和关联由 `script-test` 检查。

| ID | 已有自动化入口 | 本卡通过条件及需补证据 |
|---|---|---|
| SYNC-01 | UI-01、原 10、23、[26–43](../tools/dev-ui/sync.mjs)、`use-view-selection.test.ts`、Rust `sync_commit`、`sync_scenario`、`sync_selection`、`list_summary_sorts_counts_thin` | 今日和资料库按本账号成功提交更新。保留筛选、滚动和有效详情。测零新增、同秒连续、漏事件、切账号、跨页改选与重试、归类迟到、全场景标签与局部计数。原生 IPC 与焦点单验 |
| COST-01 | Rust `cost_contract`、`jobs`、`spend_guard`、`card_handler` 与 `spend-contract.test.ts` | COST-01.1–5 共用估算样本，`sync-native` 验证旧调用、回传预览、停止和重放，模型只用替身 |
| CAP-01 | Rust `capture_inbox`、`repository_snapshot_tests`、`collision` 和原生 ACL | [已合入 #12](https://github.com/xiexiuyu-blip/GitHub-Stars-AI-Tools/pull/12)，CAP-01.1–4、SYNC-02.4。核对两次补同步零写入及换主后的出处。Draft #18 增验归档与撤销交叠分页、旧页迟到、切换和失败恢复，最终有序 ID 与 SQLite 一致 |
| CAP-01.5 / UX-01 | `rust-test capture_inbox`、`web-test`、`ui-test --inbox-star`（164–170、177–186） | 无绑定先核实稳定 ID；分别记录真实回环 PUT 和浏览器 IPC。复验已入库、归档、账号重连、215 条窗口与详情返回。真机另验，不对真实账号做 Star |
| CAP-01.5 试用小修 | `ui-test --trial-inbox`（188–192、194） | 从长列表第 18 条收藏，核对回执、结果分流和仓库定位。切换筛选后旧提示消失，仍可撤销归档和打开正确仓库。分别用窄窗和桌面验证撤销、导航及新版提示的真实点击与键盘操作。复验紧凑空预览和目标换主警示 |
| FLOW-01 | UI-02、05、原 06–08、14–18、[44–59](../tools/dev-ui/flow.mjs)、[60–83](../tools/dev-ui/flow-session.mjs)、[清空 275–287](../tools/dev-ui/clear-local.mjs)、`solve-{result,selection,draft,pack-state}.test.ts` 和 [Rust 渲染测试](../apps/desktop/src-tauri/src/packs/tests/flow.rs) | 改题即禁旧稿，抽屉晚到不覆盖。重查保留主次、全取消和明确的直接模式，失效说明原因。命令面板重开重置。换号或清库成功丢弃草稿，拒绝清空保留草稿和筛选，过期 401 不能断开新连接，单工具复制不能覆盖后来的操作。系统剪贴板和原生窗口另验 |
| ARCH-01 | Rust `allowed_by`、`api.test.ts`、[接线与反例](../tools/cards/sync_contract_test.py)、`sync_contract_desktop_wire`、`sync-contract.test.ts`、131–136 和独立 `sync-native` | [同步域](SYNC_COMMANDS.md#access)核对注册、授权、生成清单、主窗口、请求、事件与兼容。按 API-01.3 原生验证允许、拒绝、参数错误和零触达 |
| SYNC-02 | Rust `authoritative_star_scan`、[快照](../apps/desktop/src-tauri/src/repository_snapshot_tests.rs)、[通知与后处理](../apps/desktop/src-tauri/src/repository_snapshot_tests/effects.rs)、[历史资料](../apps/desktop/src-tauri/src/repository_snapshot_tests/history.rs)、`jobs`、`readme_follow` | [首段](plans/first-cycle.md#sync-02)跑 `tools/cards/run.sh rust-test repository_snapshot` 验 .1、.5–.7 的身份、双向改名、来源、备份、统计、回滚及重试。用 `tools/cards/run.sh rust-test repository_snapshot_tests::restore` [补验](../apps/desktop/src-tauri/src/repository_snapshot_tests/restore.rs)无原帖换主、跨次同步、重开、大小写和改名回导、互斥记录与整批回滚。另跑 `sync-native` 和 `verify all`。[第二段](plans/first-cycle.md#sync-02-followups)用 `tools/cards/run.sh rust-test durable_followups` 验 .2、.3 后端的退出恢复、争用、授权和逐项状态。`durable_followups::derived` 验补读后派生任务、重试预留与全量收尾。`durable_followups::fairness` 验连续熔断和零时间预算。[第三段](plans/first-cycle.md#sync-02-item)跑 `rust-test item_progress`、`web-test`、`web-build` 后 `ui-test --item-progress`、`sync-native` 和干净 `verify all`。覆盖分步恢复、过期操作、键盘和宽窄窗。.4 与 CAP-01 联验 |
| DATA-01 | 双端备份恢复新增 DATA-01.6 待验。Rust `data_upgrade`、`backup`、`repository_snapshot_tests` | [已合入 #13](https://github.com/xiexiuyu-blip/GitHub-Stars-AI-Tools/pull/13)，DATA-01.2–3。核对 [整库和两种 v1 恢复范围](ARCHITECTURE.md#单账号恢复范围)及撤销授权。按已合入的 #19 另跑 `python3 -B tools/cards/upgrade_rehearsal.py` 验配对回退与保全，仅在含该工具的提交执行 |
| LIB-01 | UI-03、UI-04、原 03、13、16、23、[84–92](../tools/dev-ui/library-navigation.mjs)、[93–113](../tools/dev-ui/library-reading.mjs)、[114–120、128](../tools/dev-ui/library-target.mjs)、[121–127、129–130](../tools/dev-ui/library-receipts.mjs)、`library-session.test.ts`、`library-reading-queue.test.ts`、Rust `library_view` | 明确选中按 ID 定位，普通回车搜词。同步后检查改名、非首项和页外重现、人工改选。返回时恢复原筛选和浏览位置。分别测试首页插入两条和 720×560 下详情隐藏列表，原行偏差不超过 1 像素。真实阅读筛选下修改与撤销后逐项核对顺序、计数和详情。先确认抽屉已保存新状态，再放行上一笔回执。新状态保存中点旧撤销，失败时可再撤销原操作，成功时只能撤销新状态。切换账号不能误报。同步打断场景首读后失败时结束加载，重试只读本地 |
| INBOX-01 | [143–159 内部页签](../tools/dev-ui/inbox-pagination.mjs)、[160–161 导航往返](../tools/dev-ui/inbox-navigation.mjs) | 复验 [INBOX-01.1–2](quality/cases.md#inbox-01)，经主导航离页再返回，核对两处撤销入口所在列表、计数、实际写入与换号失效 |
| LIB-02 | [162–163 进度与翻页](../tools/dev-ui/library-progress-pages.mjs)、[单项目进度](../tools/dev-ui/item-progress.mjs)和 UI-04 | 复验 [LIB-02.1–2](quality/cases.md#lib-02)，说明生成后核对 82 条样本的顺序、末页、有效选择和重读失败恢复 |
| ARCH-02 | `ui-test --sync-entries`、[用例 136](SYNC_COMMANDS.md#reads)、README 缓存单测 | 旧列表启动与同步各 0 次、0 行。校验当前页、设置计数、单仓重试目标、备份、Gist、断开与重连 |
| ARCH-03 | ARCH-01 命令清单、用例 136、[4A 命令装配](#command-assembly)、[4B 进程内联网](#http-transport)、[存储专项](#storage-contract) | [分批验收](plans/next-cycle.md#after-mac)：`lib.rs` 正文 ≤ 800 行，命令、权限、返回值、错误和事件顺序不变。四条路径不再启动 `curl`，收集、榜单与网页抓取分别按本域边界验收。存储分别验证查询、回滚、账本与恢复；AI 费用与停止、前端重连切页和迟到响应仍另验。拆出同域测试前后核对用例发现、运行及覆盖 |
| API-01 | Rust `local_api`、MCP stdio 和隔离 WKWebView | [已合入 #14](https://github.com/xiexiuyu-blip/GitHub-Stars-AI-Tools/pull/14)，API-01.1–3、FIND-01.2 合成数据，核对命中字段、账号、总数与拒绝零写入 |
| FIND-01 | Rust `library_view`、`v2_ops`、`solve` | 专项 FIND-01 和下文检索实验。分别验召回、排序、隐私、索引重建与离线回退 |
| FIND-02 | Rust `solve`、`packs`、`pack_guard`，原 09 | 专项 FIND-02。另做“图片转 PSD”反例，无 PSD 证据时自动勾选 0 项 |
| UX-01 | 原 04、05、11–13，`old-terms.test.ts`；`ui-test --daily` 236–243、`ui-test --trial-inbox` 190–191 | 在 720×560、1280×820 用真实按键和命中测试核对六个设置分类、跨页签备份入口与焦点、读取失败重试、详情返回、收集保存和回执不覆盖列表。B044 单独在新启动和已预热的同一浏览器运行原 01，保留首轮现场，不改 5 秒超时 |
| UX-02 | [日常操作与交接](quality/cases.md#ux-02-日常操作与交接)、[Step 1 现场](plans/next-cycle.md#governance) | 复验前端构建、`fullScanPanel` 断言和 Rust 状态序列化。欢迎页、诊断、顶栏重试触发旧批量生成 0 次。测断号、暂停、零额度、队列重叠、探测与生成计费分开。检查页跳转零写入。仅连 GitHub 时可读原始简介、筛选、收集、找方案，无配置 AI 弹窗。另验普通用户交接和 Mac 安装 |
| PERF-01 | [同机复测](#perf-results)、`rust-test test_scratch`、`script-test` | 分列浏览器与 SQLite，空库不翻页。独立目录覆盖并发、失败、子进程中断，邻近文件不受影响 |
| CAP-02 | 原 24、25 与收集组件测试 | [CAP-02.1–6](quality/cases.md#cap-02-无账号收集与本机留存) 覆盖无账号、候选和重放。按[本机归属](plans/next-cycle.md#ownership)补断开旧账号、保存失败、重开及恢复、外部读取零泄漏，复验 [CAP-01.5](quality/cases.md#cap-01-ui) |
| DISC-01 | 原 21、22，Rust `discover` | 专项 DISC-01。补同仓两次快照差值、缺基期、失败保留缓存与实际时间 |
| PICK-01 | 原 08、09、14 仅覆盖部分选中逻辑 | 两项、三项、第四项上限，未知项明确。模拟两个客户端共用一安装目录，去重且无写操作。试用一句话重开仍在 |
| IN-01 | Rust `local_api` 覆盖本机投递 | 收件替身按 1、2、2、3 投递，第二次写入中断再开，三条各一份，游标只前进到已提交处。失效授权可恢复 |
| MEDIA-01 | 待开发 | 固定中英截图含链接、坏图、超大图。无网络仍保存原图并标识 OCR 失败，删除与恢复一致。未授权外发 0 次 |
| REL-02 | `rust-test macos_notice`、`web-test`、`ui-test --macos-notice`、`ui-test --macos-notice-wire`、原生主窗口权限 | [REL-02.1–7](quality/cases.md#rel-02-试用新版提醒)。保留 24 小时、稍后、跳过、关停和手动入口。补[国内网络与选包](#update-network)，分别标注替身结果和真机实测 |
| REL-01 | [离线核验](HANDOFF.md#rel-01)、Python 发布替身、Node 更新清单测试 | Mac 单包挂载、脱敏、许可、随包资源与同路径不同 CDHash 覆盖。用隔离测试凭据分别验证 GitHub 和 AI 的读取、拒绝与恢复。记录真实弹窗和模拟分支。公开后匿名核对附件、摘要及版本 |
| WIN-01 | 两项工程前置均已合入（#39、#40）。按[Windows 安装演练](release/windows-x64.md)分别记录 Runner、无开发工具的干净系统、可见桌面三项结果 | 干净 Windows x64 无开发工具及预装目标 VC++ 运行库。检查 `zvec_c_api.dll` 与实际 ONNX 库对 `VCRUNTIME140.dll`、`MSVCP140.dll` 的依赖。缺失时 NSIS 安装或引导补齐，验证首次启动。连续收集 20 条链接、展开短链、刷新榜单无黑框。测中文路径、实际选包下载、覆盖重开与凭据、旧库恢复、卸载保留和回退 |

<a id="command-assembly"></a>

### ARCH-03.4A　主窗口命令与启动装配

4A 已随 #39 合入 `e5781808`；以下以 P2 收口提交 `8dc5e000` 为对照。原生专项只用断网的临时 HOME 和合成账号；网页旅程使用替身，不以它代替原生权限验证。

| 编号 | 验收条件 |
|---|---|
| ARCH-03-4A.IPC | 从实际启动路径解析唯一注册表，逐项对比[基线签名](../tools/cards/fixtures/main-window-ipc.txt)。153 个入口名称、参数及类型、返回与错误类型、命令属性、注册顺序不变；无重复。权限、生成 ACL 和主窗口能力相符。 |
| ARCH-03-4A.WIRE | `sync-native` 通过真实主窗口验证参数拒绝、字符串业务错误、资料读取、隔离授权与费用确认。本地检索不开模型，核对 `ai-stream` 的请求号、载荷和六次状态，以及 `task-progress` 的四步进度。同步失败先发排队、鉴权进度，最后发失败事件，不得伪报入库。 |
| ARCH-03-4A.FLOW | 同步提交后才发完成，归类变化再发通知；翻页中断不提交部分结果。切号不串库，收集与重放不重复，资料库分页、恢复前副本、队列重试和费用守恒沿用同域合成库回归。 |
| ARCH-03-4A.SIZE | `lib.rs` 只留启动、装配和注册，整文件 ≤ 800 行。迁移的测试仍能被发现；命令模块可按域单独验证。 |

<a id="http-transport"></a>

### ARCH-03.4B　四条进程内联网路径

以 `e5781808` 为对照，用本地 HTTPS 替身、合成 DNS 和临时库验证[三域边界](ARCHITECTURE.md#outbound-http)。下表是验收条件；执行命令、实际结果及未测项留在候选 PR，不代替 Windows 真机记录。

| 编号 | 验收条件 |
|---|---|
| ARCH-03-4B.INBOX | 正文 GET 手动最多 3 跳。逐跳禁代理、检查全部 DNS 地址并固定连接到已验公网 IP，保留原 Host/SNI；混入非公网地址不连接。单跳 10 秒，传输超过 6 MB 或解压超过 16 MB 即拒绝。 |
| ARCH-03-4B.HEAD | `t.co` 短链沿用同一逐跳校验，只发 HEAD；单跳 6 秒、响应头最多 64 KiB，最多 3 跳。末站只核验地址、不请求正文，失败不返回展开结果。 |
| ARCH-03-4B.RANK | 基线 `reqwest` 默认跟随重定向；总时限 20 秒、正文最多 2 MB。最终非 2xx、非法 UTF-8、超时或超限都保留旧快照，随后刷新可恢复。 |
| ARCH-03-4B.WEB | 仅 HTTPS，第 5 跳可达、第 6 跳不发送；连接 8 秒、全程 20 秒、正文最多 2 MB。`Authorization` 仅发往 `api.github.com:443`；换主机或端口时目标收不到授权头。 |
| ARCH-03-4B.PROC | 核对三域四条生产路径及其委派：不启动外部 `curl` 或替代子进程，不写临时响应头文件；离线传输用例须实际命中，静态扫描不代替请求实测。 |
| ARCH-03-4B.CONTRACT | 对照基线核对 153 个 IPC 签名与注册顺序、ACL、事件和前端调用；迁移 001–043 的文件、内容和登记不变，不增迁移。 |

<a id="storage-contract"></a>

### ARCH-03.3　参数化存储 · 已合入的合成专项

以 `f177503` 的 `storage.rs` 为行为对照。只用临时目录、合成账号和本地 SQLite，不启用网络、模型或系统钥匙串。下表是验收条件，不是运行结果。

| 专项编号 | 操作与判据 |
|---|---|
| ARCH-03-3.QUERY-01 | [查询夹具](../apps/desktop/src-tauri/src/storage/tests/contracts.rs)：放入两账号同名仓库、同收藏时间和空值。核对总数、先按收藏时间降序再按名称忽略大小写升序、跨页与空页的完整返回字段。账号、关键词、语言、标签、阅读状态取交集；引号、反斜杠、`%`、`_` 按字面匹配。多行 README 的点号开头行原样往返。 |
| ARCH-03-3.TX-01 | [批量写入夹具](../apps/desktop/src-tauri/src/storage/tests/contracts.rs)：在第一条标签关联写入后令第二条失败；从新连接核对标签、注解、关联、向量与脏队列均回到原值。解除故障后重试、再重放，ID 与关联不重复、邻号不变、无外键异常。 |
| ARCH-03-3.LEDGER-01 | [账本夹具](../apps/desktop/src-tauri/src/storage/tests/ledger_backup.rs)：重复使用反馈只留一条，不计作 token。拒绝确认或写批次成员失败，不留任务、收据或授权；成功确认后模拟已消费但结算中断。重开并恢复两次，700 输入 + 300 输出只记 1,000，不再认领或重复扣费。 |
| ARCH-03-3.BACKUP-01 | [备份夹具](../apps/desktop/src-tauri/src/storage/tests/ledger_backup.rs)：人工确认说明、改笔记、阅读状态、标签及仓库名后备份，再编辑并请求恢复。重开核对恢复库取备份时的值、恢复前副本保留后改值；原帖、推荐出处与仓库的关联、改名链和使用反馈分别与对应快照一致。核对单张和全量授权记录：恢复前副本保留当时的授权状态，恢复库保留已发生的用量，但旧授权不可重放，不能据此再次认领付费任务。备份、恢复前副本和恢复库的 `PRAGMA integrity_check` 均只返回 `ok`，`PRAGMA foreign_key_check` 均返回零行。 |

**复验入口。** 在整合后的同一候选上用 `tools/cards/run.sh rust-test storage::` 核对实际命中的同域用例；用 [离线存储检查](../tools/cards/storage_contract_test.py)（`python3 -B tools/cards/storage_contract_test.py`）检查生产模块无旧执行器、模式解析或 `sqlite3` 子进程，值不拼入 SQL，001–043 的文件名与原始字节、既有命令注册/ACL、返回类型及字段不变。升级另跑 `python3 -B tools/cards/upgrade_rehearsal.py`。静态检查不代替事务执行或恢复演练。

4B 已经合入后独立验收；Windows 真机安装与覆盖归 WIN-01。改前基线的退出码不作改后证据，不使用正式库或真实凭据补测。

<a id="update-network"></a>

### B013　国内网络与选包

按[更新协议](release/macos-trial-notice.md#network)逐条核对。Step 2 用 Mac 验证包及合成的 Windows 附件，WIN-01 再用实际安装包复测。

v2.2.1 的 `ui-test --mac-trial` 补两条已有旅程：206 在同一面板重试打开版本页，失败时显示可复制的本仓库标签地址，不透露底层错误；成功后错误消失，不重新检查更新。207 区分「本机不支持」「未配置」和「近期无可用安装包」：不支持时保留全部发布入口，不推荐安装包、不发起网络检查。原 171–176、187、193、235 继续覆盖自动与手动检查、稍后、跳过、关闭和跨重开设置。

| 场景 | 复验与预期 |
|---|---|
| 访达双击 | 确认 GUI 未继承终端代理变量，按 macOS 系统设置走 HTTPS 代理。用替身令本机目标 DNS 失败，API、网页、附件各跳仍能由代理按域名 CONNECT。对选中代理的目标，`lookup_host`、`resolve_to_addrs` 调用均为 0 |
| 直连与 TUN | 直连和 `198.18.0.0/15` Fake-IP 分别验证。[混合地址专项](../apps/desktop/src-tauri/src/macos_notice/github/network/dual_stack.rs) 在四个固定域名验证与 `2001:2::/48` 同时出现的正反序，只固定可用地址。无可用地址、非 443 端口或原始结果超过 32 条须失败。只有固定更新目标适用兼容规则，证书和主机名仍须有效，普通网页抓取限制不变 |
| 缓存与限流 | 匿名 `releases?per_page=5` 返回 200，重启后带 ETag 收到 304，按本机版本重新比较。缓存缺失或损坏时无条件重取一次。403、429 和接口不可达均回退至本仓库 `releases/latest`，只接受 302 指向本仓库有效标签页 |
| 附件有效 | 用预期文件名探测下载地址。分别验直接响应和 302 至 `objects.githubusercontent.com`、`release-assets.githubusercontent.com` 的 HTTPS 443。HEAD 正长度或 `Range: bytes=0-0` 返回有效 206 且总量为正才可提示 |
| 附件异常 | 错仓库、伪造子域、非 HTTPS 或异常端口、空包、HTML、无效范围和超时均不能触发更新。两路失败提示暂时无法检查，保留手动入口 |
| 两端各自发版 | 最新一条只有另一平台、当前平台在较早一条时，按 `(os, arch)` 选最近 5 条内最高的匹配正式版。排除错架构、预发布及无包，只有高于本机才提醒，只打开命中的本仓库版本页。全无匹配时可看全部发布，不报已是最新 |

<a id="m1-check"></a>

### M1 补测与候选复验

- **复现与回归。** [收集页重进](quality/cases.md#inbox-01)和[资料库分页](quality/cases.md#lib-02)已纳入日常用例。保留旧版失败作为对照。用实际导航和可控响应复测，核对顺序、写入次数和目标 ID。
- **开发自验。** 先跑 `tools/cards/run.sh web-test` 和 `tools/cards/run.sh web-build`，再按范围用 `tools/cards/run.sh ui-test --item-progress`、`tools/cards/run.sh ui-test --inbox` 定位。新旅程同时接入日常与对应专项。完整验收以该提交的 [verify.py](../tools/cards/verify.py) 为准，缺号、重号或失败均不通过。
- **独立复验。** 核对新组合及合入后的干净候选，各自重跑 `tools/cards/run.sh verify all` 和 macOS `tools/cards/run.sh sync-native`。按同一输入核对页面和真实 Rust 临时库读写，确认取消、过期不启动整理，有效确认只提交一次固定的 `previewId`。记录忽略、过滤和未执行项；权限清单数量不代表逐个功能都已实操。
- **PRIV-01 防复发。** 用 `script-test` 和[提交前隐私检查](CI_GUIDE.md#新增内容的隐私检查)覆盖暂存区、提交范围、首次推送、合并及先加后删。Bearer、Basic、token 和 X-API-Key 实值应拦截，变量和空示例应放行，报告只显示位置。
- **仅含相应工具的提交。** #19 另跑 `python3 -B tools/cards/upgrade_rehearsal.py`。#20 在干净候选按[交接指南](HANDOFF.md)用 `release_readiness.py` 复核本轮报告、完整 SHA、版本、迁移、旧版基线和产物摘要。离线核验不替代真实副本和安装版；设备结果按平台单列。

## 3　固定样本和执行方法

**浏览器。** 日常套件与单独升级共用生产前端构建及[隔离夹具](../tools/dev-ui/acceptance-fixture.js)。每条新建上下文，拦截外部请求，验证渲染结果、选中 ID 或实际复制文本。浏览器内的 Rust、系统剪贴板、网络写入由替身提供。另用 Rust 临时库、回环服务与原生窗口验证真实行为。

| 领域 | 在哪里查实际用例 |
|---|---|
| 试用、快捷收集与离线查找 | [288–304](../tools/dev-ui/batch-two.mjs) 使用临时 SQLite 迁移库。两套预览均验证手选返回，拒绝清空后检查正文、备注、筛选和账号。三入口按相同词典核对真实命中与解释 |
| 归档、出处复查与组合词 | 回环重投核对正文、回执和回滚。[305–321](../tools/dev-ui/batch-two-review.mjs) 核对两套选择、保存读回、16 组查找与交接 |
| 基本流程与升级 | [01–25](../tools/dev-ui/acceptance.mjs) · [UI-01 至 UI-05](../tools/dev-ui/upgrade.mjs) |
| 同步与交接 | [26–43](../tools/dev-ui/sync.mjs) · [44–59](../tools/dev-ui/flow.mjs) · [60–83](../tools/dev-ui/flow-session.mjs) |
| 资料库导航和阅读 | [84–92](../tools/dev-ui/library-navigation.mjs) · [93–113](../tools/dev-ui/library-reading.mjs) · [114–120、128](../tools/dev-ui/library-target.mjs) · [121–127、129–130](../tools/dev-ui/library-receipts.mjs) |
| 命令与进度 | [131–132](../tools/dev-ui/sync-contract.mjs) · [133–135](../tools/dev-ui/sync-entries.mjs) · [136](../tools/dev-ui/sync-reads.mjs) · [137–142](../tools/dev-ui/item-progress.mjs) |
| 翻页与状态恢复 | [143–159](../tools/dev-ui/inbox-pagination.mjs) · [160–161](../tools/dev-ui/inbox-navigation.mjs) · [162–163](../tools/dev-ui/library-progress-pages.mjs) |
| 单仓与操作提示 | [164–167](../tools/dev-ui/inbox-star.mjs) · [168–170](../tools/dev-ui/inbox-star-recovery.mjs) · [177–186](../tools/dev-ui/inbox-recheck.mjs) · [188–192、194](../tools/dev-ui/trial-inbox.mjs) |
| 日常体验 | [195–202](../tools/dev-ui/daily.mjs) 暂停与检查、短探测、偏好、交接模式、快捷操作、目录和空预览。出处与返回联验 164–170、177–186 |
| 本机收集 | [204–205、208–216](../tools/dev-ui/local-captures.mjs) 发现双动作、免登录、本机原文与候选、断开和重开、归档、重试及补本机同步。[217–228](../tools/dev-ui/local-rework.mjs) 在构建页面上直连临时 Rust/SQLite，验证跨页延迟回执、出处分页、恢复和替换正文。[229–234](../tools/dev-ui/collection-layout.mjs) 在两种窗口下检查保存入口顺序、补充时原关联保留与新增写入、找方案列表可见行和交接。039–042 到 043 的升级、恢复和回退另用合成库验证 |
| Mac 验证 | [203、206–207、235](../tools/dev-ui/mac-trial.mjs) 随包配置、匹配版本、关闭偏好与窄窗仅本次关闭后复制交接单，网络选路及附件边界另由 Rust 验证 |
| 版本提醒 | [171–176、187、193](../tools/dev-ui/macos-notice.mjs) |

| 用例 | 复现 | 唯一可接受的核心结果 |
|---|---|---|
| UI-01 | 4 条停在资料库，同步新收藏 | 不切页可见第 5 条，出现一次，总数 5，原详情更新。列表和详情各读取 1 次 |
| UI-02 | 已复制“制作封面”，输入“剪辑视频”，立即尝试复制 | 旧稿不可复制，完成后复制内容只有新任务 |
| UI-03 | 筛到待整理，⌘K 选已整理的 cover | 直接显示 cover 详情 |
| UI-04 | 81 条没看，首屏 80 条，第一条改想试 | 当前页恰为第 2 至 81 条，顺序正确 |
| UI-05 | 将 1、2 改为 1、3，在当前页按“找”重查 | JSON 仍交付 1、3。另由原 17 保护显式新建同题任务 |

**资料库定位。** 在今日和资料库分别用键盘和鼠标，先放一个名称相似的首项，再选目标。重复搜相同的词、改名后移至页外、从收藏中移除、切换账号、放行旧响应。核对实际详情 ID、720×560 详情可见、键盘焦点返回。展开 160 条，选第 120 条。切页、跳到筛选外项目再返回，逐项检查关键词、排序、阅读筛选、范围、所选 ID 和滚动位置。

**阅读状态。** 0、1、79、80、81、161 条均用按状态筛选和偏移取页的夹具。原 23 的头部插入继续单验。改状态和撤销后逐项比对已展开范围、顺序及所有剩余项的可达性。挂起第一页重读、追加页、详情、不同项目的写入回执，后发先回。验证同项连续写入、失败后撤销、跨页撤销与换号失效。返回 0 或拒绝写入时不得提示成功。读失败时保留可用内容，重试不得重写或再次同步。场景首读悬挂时同步，第二次读取失败后再放行首次响应，显示「重试刷新」且无「正在读取」，重试后同步调用仍为一次。

**交接内容。** 用「剪辑视频。不要上传原片，保留时间轴。」分别验证「用工具」和「直接交给 AI 助手」两种模式。第 48 项核对前端发出的完整问题、模式、顺序和实际复制文本。`tools/cards/run.sh rust-test packs::tests::flow` 在临时 SQLite 运行真实渲染器。Markdown 正文和 JSON 的 `task.problem` 必须含第二句，`task.mode` 区分 `use_tools` 和 `direct`。AGENTS.md 按原有常驻规则和首句摘要验。Markdown 和 AGENTS.md 按工具全名与序号核对，JSON 逐项对照 `repoId`、`rank` 和 `role`。直接模式不列工具。

**账号与复制。** 在合成账号 A 中分别只输入和提交后手选。断开、同 ID 重连、换 B、清空离线库并重新打开、清库后补清令牌并重新打开后，既要验证直接进入找方案，也要验证先从详情追加。B 只能复制本次的题目和工具。挂起旧请求，完成当前操作后再放行，逐字比较剪贴板并核对写入次数。旧 README 和 Gist 的 401 以及旧断开回执应保留新连接和题目。当前连接的 401 应断开并清稿，普通网络失败保留。见[各编号](../tools/dev-ui/README.md)。

**清空本机数据。** 先运行 `tools/cards/run.sh web-build`，再跑 `tools/cards/run.sh ui-test --clear` 和 `python3 -B tools/cards/clear_native.py`。前者验两个平台的提示、键盘焦点、拒绝和续清，后者用隔离 Mac 宿主、模拟凭据和真实合成库验拒绝、成功、中断、新进程收集和再次启动。逐项判定见 [DATA-01.7](quality/cases.md)。

**检索实验。** 从[现有样本](quality/embedding-golden.json)复制输入到临时库，另加精确名、同义表达、私有词、硬约束、无答案、已弃用六组对照。固定候选、模型版本及查询，先标正确项目和必须排除项，后跑排序。每次留存前 10 名 ID。每组报分子和分母，按查询计算前 5 命中比例、首个正确项倒数排名的均值、误自动勾选数。精确名首位全中，禁止项自动勾选与隐私命中均为零。语义方案在同一集合上对照关键词版，报告逐条退步原因。无改善先保留关键词路径。候选样本独立评估，禁止为提分改预期。缺模型时标未测，基础检索照验。

<a id="perf-results"></a>

**性能实验。** 用固定种子生成 0、100、1,000、10,000 条数据，包含中英混排、长 README、无说明和重复名。固定机器、构建模式和筛选条件。冷启动测 5 次，记录各次首个可操作列表耗时。热路径预热一次后测 30 次，比较输入至结果、翻页、同步提交至同屏可见、IPC 次数和峰值内存。建议同机 p95 退步超过 20% 时先查请求与 SQL，再决定是否阻断。未经测量不承诺绝对毫秒数。前台操作不得随全库页数循环请求。

从根目录运行 `python3 -B tools/cards/perf.py`。`7a4fa97` → `85f9ad0`，同一 Apple M3 Max、macOS 27.2.1、Chrome 159。下表为毫秒 p50/p95，浏览器冷页测到首条可点，SQLite 冷读在合成库建好后开始。热操作末列分别为同步提交至可见、数据更新后的列表查询。峰值分别为 JS 堆与进程 RSS，单位 MiB。空库跳过翻页。两套各 350 次有效测量，失败 0。

| 环境与条数 | 冷读 | 搜索 | 翻页 | 同步或刷新 | 峰值 |
|---|---|---|---|---|---|
| 浏览器 0 | 100.5/101.4 → 95.8/107.4 | 248.7/249.9 → 248.7/250.5 | — | 31.7/45.1 → 30.9/45.5 | 16 → 13 |
| 浏览器 100 | 382.4/384.9 → 386.9/390.6 | 249.2/250.1 → 265.3/267.5 | 66.0/67 → 66.3/82.6 | 31.0/46.3 → 38.6/47.7 | 34 → 35 |
| 浏览器 1000 | 386.4/388.1 → 400/406.1 | 265.8/266.7 → 266.0/267 | 81.9/82.9 → 81.3/83.7 | 47.0/47.8 → 46.6/48.7 | 37 → 37 |
| 浏览器 10000 | 395.5/399.6 → 401.7/408.2 | 249.6/266 → 266.3/281.7 | 81.5/82.3 → 81.5/98.9 | 47.1/47.6 → 47.0/48.1 | 44 → 40 |
| SQLite 0 | 3.6/4.3 → 3.0/3.7 | 5.4/6.9 → 4.5/4.7 | — | 5.5/8.2 → 4.4/4.7 | 34 → 32 |
| SQLite 100 | 4.8/5.1 → 3.9/4.5 | 5.6/5.9 → 4.9/5.1 | 5.7/6.6 → 5.0/5.2 | 6.1/6.7 → 5.2/5.4 | 35 → 33 |
| SQLite 1000 | 9.9/12.2 → 8.5/8.6 | 12.2/12.8 → 10.5/10.9 | 12.7/13.3 → 11.0/11.7 | 12.7/13.5 → 10.9/11.4 | 37 → 35 |
| SQLite 10000 | 68.1/70.0 → 57.5/57.6 | 85.0/87.8 → 71.8/75.5 | 83.8/86.3 → 71.1/74.3 | 83.8/86.8 → 71.2/74.8 | 42 → 40 |

浏览器四档启动 IPC 从 11、26、24–26、27 降至 6、16、16–18、18，同步从 12、12、12、13 降到各 7。136 五轮旧列表从每轮 10,003 行降为 0，当前页仍按需刷新。100 和 10,000 条翻页 p95 增加约 16 毫秒，已核对两组始终各 1 次 IPC，返回 20、80 行，列表 SQL 无改动，同规模 SQLite 耗时未增加。保留浏览器尾延迟差异待跟踪，不能据此推算安装版速度或声称全流程变快。

**窗口与原生验收。** 在 720×560、1280×820、常用大窗上验浅色、深色、键盘与鼠标。检查无裁切、按钮可达、列表可滚动、焦点可返回、操作成功与失败有反馈。空库、未登录、离线、无模型、额度为零和慢请求各完成一次保存至交接路径。使用隔离 dev 身份与合成账号验证 Tauri 权限、系统快捷键、剪贴板、关闭重开、备份导入。无隔离环境的项目记未测。若需真实第三方写入、支付或签名分发，另行安排授权与范围。

## 4　如何判断能否交付

1. **改前**保留同输入的失败证据。**改后**先跑目标测试，再按范围验证。定位可用 `tools/cards/run.sh rust-test full_scan` 或 `tools/cards/run.sh web-test library-session`。核对测试名和命中数。禁止循环重跑直到碰巧通过。
2. **合入**要原有校验无新增失败、本卡正反例全过、相关升级缺陷转绿、没有待处理的 P0/P1 回归。已有无关失败写明基线编号、影响和责任卡，不篡改总体失败状态。UI-01 至 UI-05 已全部纳入日常 CI 必过检查。新增回归时同步更新 `tools/cards/verify.py` 预期编号与对应测试，升级与日常共用断言。
3. **发布**由维护者核对平台、权限、升级和回退。GitHub Release 附件与测试通过的 DMG 应一致，固定入口应能下载。明示未测系统与真实服务边界，不要求朋友逐台签收。
4. **回报**每项列任务 ID、环境与提交、命令、预期、实际、证据、通过/失败/阻塞/未测、下一步。可用[交付模板](../.github/PULL_REQUEST_TEMPLATE.md)。初始实测见[基线记录](quality/baseline.md)，不以历史结果替代新执行。
