# 接手、维护和发布

**先确定正在看哪份代码。** [路线图](ROADMAP.md) 区分历史标签、已发布的 GitHub Release、开发主线和 PR。查现状看[架构](ARCHITECTURE.md)，接需求先查[需求池](backlog/README.md)与[开发流程](WORKFLOW.md#intake)，新一轮从[开发与发布计划](plans/next-cycle.md)进入，回查历史看[首批任务](plans/first-cycle.md)，验收看[测试计划](TEST_PLAN.md)。工程边界见 [AGENTS.md](../AGENTS.md)。

Windows 11 x64 候选包与 Mac 正式发布分开。核验短期 Actions 产物时按[首次安装、覆盖与恢复](release/windows-x64.md)操作；Runner 不是干净桌面，不能据此签收 SmartScreen 或无黑框体验。

## 1　接手前十分钟

在主仓根目录先执行只读检查，核对已有分支、未提交工作、标签和迁移。版本号相同也可能有不同的数据结构。

```bash
git status --short --branch
git worktree list
git log --oneline main..HEAD
git log -1 --oneline
git describe --tags --always --dirty
git log -1 --oneline -- packages/storage/migrations/fox/
ls packages/storage/migrations/fox/ | tail -3
node --version
pnpm --version
rustc --version
python3 --version
```

- 对照[单仓协作规则](WORKFLOW.md#workspace)找到任务 ID、目标分支和在途改动。已有任务分支先接续，避免误从旧标签另起。新任务按[贡献指南](../CONTRIBUTING.md)从最新主线开短分支。只改分配范围，提交前逐个核对差异和新增文件。
- 首次准备 Node 24、pnpm 11.8.0、稳定版 Rust 与 rustfmt、Python 3.10+、SQLite 3。macOS 需要 Xcode Command Line Tools。用 `COREPACK_HOME="$PWD/.corepack" pnpm install --frozen-lockfile` 安装工作区依赖。若缺原生运行库，查看[原生运行库准备脚本](../apps/desktop/scripts/prepare-native-runtime.mjs)与[CI 构建配置](../.github/workflows/ci.yml)，按本机目标准备。依赖准备可能联网，测试不用真实业务账号。
- 浏览器验收需本地 Node 版 Playwright。已有环境优先复用。下列命令仅供缺依赖时装在本仓忽略的构建目录，使用自带 Chromium，不影响系统全局。也可复用已装 Chrome，省略浏览器安装并设置 `FSL_BROWSER_CHANNEL=chrome`。

```bash
npm install --prefix target/ui-deps --no-save playwright
target/ui-deps/node_modules/.bin/playwright install chromium
export FSL_PLAYWRIGHT_PATH="$PWD/target/ui-deps/node_modules/playwright"
```

**日常测试**　从 `tools/cards/run.sh verify all` 取得本次结果，参照[基线](quality/baseline.md)区分旧问题与新回归。运行单个检查可用 `tools/cards/run.sh web-test`、`rust-test` 等子命令。首次缺依赖先补环境，不删用例。只看浏览器时无需启动桌面程序。

**需要原生开发窗口时**才使用 `COREPACK_HOME="$PWD/.corepack" pnpm dev:desktop`。确认标题为 Fox Stars Lab Dev，身份为 `com.foxwork.fox-stars-lab.dev`。勿运行直接加载正式配置的 `pnpm tauri dev`。仅用隔离数据和替身，禁止读取正式库、真实钥匙串、个人配置或令牌文件。

## 2　定位常见故障

先收集提交、环境、最小复现、时间顺序、预期和实际差异。先在合成库定位。未查清前保留用户原始状态，禁止清库、重置账户或靠反复全量整理排错。

| 现象 | 最短排查路径 | 恢复与防复发 |
|---|---|---|
| 同步成功但看不到项目 | 核对 `syncCommit` 的账号和请求号。若场景后来才改变，查 `sync-scenarios-changed` 或返回的 `scenariosChanged`。跑 UI-01、26–43 | 同步完成但本地读取失败时点“重试刷新”。首次场景读取仍在等待时触发同步，失败提示与重试见 104 |
| 资料库打开错项、改状态后漏项 | 全局选项核对 `selectedId`、`retainedId` 和连接，返回查原列表范围和隐藏前锚点。资料库、今日、找方案按项目排队，每次应写一条。保存中点撤销，失败后应能再点。跑 UI-03、04 和 84–130 | 读失败点「重试刷新」，不要再次标记或同步。定位与撤回见 [LIB-01](plans/first-cycle.md#lib-01) |
| 同步中改选后跳走，或重试打开别的项目 | 看最新 `selectedId` 在原筛选下的 `retainedId`，对照 34–37、41 | 页外仍匹配时保留详情，重试只读同一项。移除或不匹配时看相邻项 |
| 场景数字和「偏少」不一致 | 数字来自 `list_library_view` 的联动计数，「偏少」来自 `list_scenarios` 的全场景判断，对照 38、43 | 先看场景总数是否跨过阈值。筛选只剩 1 条时也可能无需标记偏少。读取失败点「重试刷新」 |
| 收集箱里 Star 成功但本机未入库 | 查 [单仓命令](../apps/desktop/src-tauri/src/commands/capture_inbox.rs)、账号、仓库 ID 和 `capture_star_imports` 状态。不要按同名猜身份 | 按[单仓回归](SYNC_COMMANDS.md#related)核对远端模拟请求，补本机时写请求应为零 |
| 某项目一直没有中文说明 | 查该仓库 README、规则、任务和额度状态。已有队列总数不足以说明单仓状态 | 只恢复缺失步骤，保护已确认内容。无待办场景见 SYNC-02 |
| 手动测试连接有用量 | 核对是连接探测、精选、日常队列、单张还是批次。区分请求时的暂停与日额度 | 隔离模型记录请求次数，对照[花费规则](PRODUCT.md)、预留和实际账本 |
| 花费或账本不一致 | 先停止扩大请求。按授权批次、任务、预留、调用、结算核对 | 不清未结算记录。用固定时钟与模型替身复现，恢复前核对差额 |
| 出处串仓、二次 Star | 核对账号、GitHub ID、Skill 路径、原 URL 与写入次数 | 暂停该远端动作，按 CAP-01 验证本机恢复不发写请求 |
| 搜不到 | 复核可查字段、筛选与命中证据 | 查 FIND-01、02。隔离私密字段 |
| 交接内容或勾选不对 | 查[交接单任务卡](plans/first-cycle.md#flow-01)。先分清当前页同题「找」和命令面板重开。比对整道题、最终顺序及剪贴板，抽屉要等旧请求返回 | 跑 UI-02、05、44–59 及 `rust-test packs::tests::flow`。需要完整第二句时用文档或程序用。重查中断后重新点「找」 |
| 账号切换后看到旧题、重连后新题突然消失 | 查 60–67、74、78–83。分别检查未提交文字、先追加再打开、当前连接与上次连接的 401、旧断开回执。重连同一账号也要测 | 先对照发起和返回时的连接代次。只清本次应失效的内存草稿，不删库。数据范围另查 DATA-01 |
| 旧工具覆盖刚复制的内容 | 查 45、68–73、75–77。让旧请求最后返回，比较内存剪贴板文字和写入次数 | 复核页面是否卸载、窄屏是否收起、当前工具和最近一次复制是否一致。详情只带摘要，完整要求用文档或程序用 |
| 同步入口变多、返回值或权限有改动 | 先查[同步命令索引](SYNC_COMMANDS.md)，构建前跑 `tools/cards/run.sh script-test`，对照 `sync-wire.json` 和 131–136 | 全量后在 macOS 有桌面会话的环境执行 `tools/cards/run.sh sync-native`，确认禁止项触达 0 次。比较旧预取另跑 `tools/cards/run.sh ui-test --sync-reads` |
| 浏览器通过、桌面点击失败 | 核对命令注册、主窗口权限、生成清单、参数序列化、文件与原生依赖 | 通过允许与拒绝各一例验证，禁止整体开放权限 |
| 本地测试没启动 | 查对应步骤日志。浏览器查 Node 包与浏览器渠道。Rust 若报 `OrtGetApiBase`，核对 ONNX 运行库、架构和离线环境 | 严格离线时准备匹配的本地库并按依赖要求指定 `ORT_LIB_PATH`。确认实际运行测试，不能用编译检查代替 |
| 升级或恢复失败 | 在临时库比较迁移登记、外键、完整性、业务记录与关联 | 先保留失败现场。用配套旧包和升级前快照演练恢复，禁止旧包直接开不兼容的新库 |

**日常维护**　每次修复补一个防复发用例，更新对应工作流说明。依赖升级单独核对锁文件、原生库平台、许可、必要权限和目标平台启动。修改迁移、检索或费用算法时保留可比较的旧样本。文档标注状态、影响版本与验证日期，历史问题在原编号重开。

<a id="handover"></a>

## 3　交班时留下什么

在原任务或 PR 末尾填以下五行。下一个接手人不需要聊天记录即可继续。

```text
任务、分支、提交、未提交文件与写入人
当前状态、已完成范围、关键决定与未解决问题
已跑命令、结果、证据、未测范围与原因
兼容、迁移、额度和外部副作用，撤回办法
下一步第一条可执行动作、预期结果与阻塞条件
```

## 4　发布与回退单独执行

- **开发完成**　执行[测试计划](TEST_PLAN.md)和[CI 指南](CI_GUIDE.md)。候选版记录版本、提交、迁移号、依赖、目标系统、产物摘要、已知问题与恢复点。脚本演练、构建成功、安装成功、升级验收分别记录。
- **提交前演练**　从空库及适用的 039、040、041 合成快照迁移至候选版本，再次启动，核对业务 ID、关联、人工注解、队列授权、完整性和损坏输入。用旧版和升级前快照实际恢复一次。跨平台只报告已测系统。
- **新版发布**　按[GitHub 发版方式](release/macos-trial-notice.md)把验收通过的 DMG 附在对应版本的 GitHub Release 上。确认 Latest 指向正确版本，核对下载文件。使用者按[一分钟说明](release/mac-trial-checklist.md)自行安装。维护者真机演练按授权执行，安装恢复可参考[原地升级清单](rebuild/切库清单.md)的 D2 步骤。旧报告中的备份、安装包与授权属于当次操作，不能视为现在可用的恢复点。
- **停止条件**　出现完整性异常、账号或关联错乱、控制文件被覆盖、异常付费或无法启动时停止放量。隔离写入并保护升级后新增资料，确认回退不会覆盖新增数据，再按已验证恢复点恢复成对的应用与数据并核验。若需合并新写入，先在副本演练。不得修改已发布迁移或直接删表回退。

<a id="rel-01"></a>
### REL-01 离线核对与签收

先锁定候选完整提交。干净检出后执行 `tools/cards/run.sh verify all`，将当轮打印的 `summary.json` 路径填入 `report`。`candidate` 填审查指定的完整 SHA。以下示例以 039 历史标签为旧代码恢复基线。

```bash
python3 -B tools/cards/release_readiness.py --summary "$report" \
  --commit "$candidate" --version 2.2.0 --schema 043 \
  --recovery-commit "$(git rev-parse 'v2.1.1-fox.1^{commit}')"
```

报告和可选包都放在仓内 `target/verification/`。如另有隔离安装包，用 `--package "$package" --package-sha256 "$expected"` 对照独立提供的摘要。工具复核受测页面的相对文件名、字节数和 SHA-256，检查版本、迁移登记、全量结果、更新开关及旧提交。缺证或不匹配返回非零。`offline=PASS` 只代表本次离线核对通过，包为空时仅验了页面。`releaseReady` 始终为假。不要调用历史发布脚本做演练。

按每个目标平台单独留证，未执行的项目保持空白。

- [ ] 记录系统、架构、构建依赖、候选版本与 SHA、迁移号、包名、大小、摘要、签名及平台验证结果。应用内自动安装保持关闭。发布后匿名核对最新版页面、实际附件与摘要。
- [ ] 记录旧包和升级前整库快照的版本、迁移号、各自摘要与保存位置。在隔离环境核对完整性、外键与关键业务记录。确认旧代码能读配套旧库。
- [ ] 由维护者保留目标系统的安装、升级与重开记录。涉及迁移时核对标注、阅读、出处、队列及费用。首次跨机及其他系统未测范围单列，使用者无需承担验收任务。
- [ ] 触发停止条件时先停写和消费，保全升级后的整库与新增资料，再按上节恢复旧包与配套旧快照。旧版禁止打开新库。核对差量与账本、恢复授权规则和两次启动结果后再决定是否恢复使用。
