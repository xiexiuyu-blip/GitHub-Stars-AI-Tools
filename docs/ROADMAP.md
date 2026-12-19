# Fox Stars Lab 升级计划与任务清单

**目标**　看到好工具时随手存。过几个月只记得“能把图片拆成图层”，仍能找到原项目、辨明限制、选出两三个试用，并把选中的工具和出处准确交给 AI。个人本机使用优先，保留今日、资料库、找方案、发现、收集和设置。零额度也能完成核心流程。

这里统一维护排期。**大方向和 Mac 五步顺序已通过复审，Fox 已确认整段执行至 Step 3 后统一复核。** 版本与日期以实际交付为准。[需求池](backlog/README.md)维护每个想法的状态、评估、依赖和证据。下表只管任务范围、顺序与历史里程碑。点 B 编号看独立需求，按任务号查验收。下一轮从[GitHub 发布、体验与收集](plans/next-cycle.md)进入，历史验收见[首批任务卡](plans/first-cycle.md)，新想法走[需求与交付](WORKFLOW.md)，测试按[测试计划](TEST_PLAN.md)同号查找。

**2026-12-19 · 当前进度。** 本机自用 `2.2.0-fox.1` 已验收。公开正式版目标为 `v2.2.0`。首版从 [GitHub Releases](https://github.com/xiexiuyu-blip/GitHub-Stars-AI-Tools/releases/latest) 下载覆盖，后续由软件提醒下载。Mac 发布后即可持续收反馈、修问题，架构专项和 Windows 各自安排。

## 从哪里开始

| 2026-12-19 核对点 | 已有能力 | 对开发的影响 |
|---|---|---|
| 历史标签 `v2.1.1-fox.1` · `50274e4` | 039，发现和分页等已有一轮加固 | 作为老库升级起点。记录版本还要带提交和迁移号 |
| 治理前 `befdb8c` · 截至 #26（含隐私整改） | 同步、交接、资料库、单仓收藏、数据回退、原生更新提醒及试用状态小修 | 基线版本 `2.1.1-fox.1`，迁移 041 为 `capture_reconcile_v2`。小修合入前隔离验收 199/199 |
| 本地自用 `2.2.0-fox.1` · `b6350c3` | Apple Silicon 临时签名，候选全量 10/10，浏览器 199/199，039 → 041 已完成本机手动升级及两次启动 | 配对回退在隔离副本通过。发布工具处理构建路径、最低系统声明和完整许可，记录实际测试范围 |
| [#28](https://github.com/xiexiuyu-blip/GitHub-Stars-AI-Tools/pull/28) · `7a4fa97` | 规划及检查工具已合入，业务与 `84ee3ed` 一致，迁移 041 | Step 0 改前样本已保存。Step 1 有未验收的本地差异，尚未交付 |

先看[接手顺序与当前现场](plans/next-cycle.md#governance)及[项目资料入口](README.md)。发版时附 DMG，使用者按[一分钟说明](release/mac-trial-checklist.md)下载或替换。架构参考见[技术说明](ARCHITECTURE.md)。

## 任务表

### M1　已合入，历史证据按提交查阅

| ID | 现状与顺序 | 交付与完成标志 | 依赖和建议拆分 |
|---|---|---|---|
| INBOX-01 | **已合入 #18 · P1** · [跨页面撤销](plans/first-cycle.md#inbox-01) | 离开收集页再回来，旧提示撤销后当前列表、计数和存储一致，无失效的「恢复」操作 | 原 143–159 保留，已补页面卸载和换号 |
| LIB-02 | **已合入 #22 · P2** · [待整理翻页](plans/first-cycle.md#lib-02) | 生成说明后移出不再匹配的行，下一页不跳项，保留仍有效的选择 | 已补分页回归，关联 [#10 意见](https://github.com/xiexiuyu-blip/GitHub-Stars-AI-Tools/pull/10#discussion_r4905038839)、LIB-01 和 SYNC-02.3 |

**验收范围**　早期组合树 `fac45c1a` 的浏览器和追加组件用例覆盖不同。原反例、修复与[补测方法](TEST_PLAN.md#m1-check)保留在首批任务和测试计划。#19 的[合成回退](quality/upgrade-rehearsal.md)、#20 的[离线检查](HANDOFF.md#rel-01)与本机安装升级分别记录。历史备份路径不代表可用的恢复点。后续发布按[当前方案](release/macos-trial-notice.md)执行。

### M1 之后的开发顺序

下方 A/B/C 表按能力归类。保留原阶段编号方便追溯。Mac 首发的 Step 0–4 只在阶段 2 内使用。

| 阶段 | 按顺序交付 | 可演示的结果 |
|---|---|---|
| **2 · Mac 首发** | [Step 0–4](plans/next-cycle.md#mac-steps) 依次留样、修日常体验、打通安装提醒、补本机收集、复测并发版 | 19 项按依赖验收，朋友可匿名下载使用。无账号也能存和查；已连接后只在明确选择时 Star。发布后即开始日常维护 |
| **首发后 · 架构专项** | ARCH-03 第 1 批先拆薄 `lib.rs` 并清除外部 `curl` 调用。存储、共享状态、AI 与同域测试继续独立交付 | 业务路径可独立复验，命令、权限、事件和写入语义不变。各批可单独撤回 |
| **第 1 批后 · Windows** | WIN-01 只依赖首发后 `lib.rs` 与外部 `curl` 两项收口，后两批可随后推进。先验证干净安装，再验升级与恢复 | Windows 无开发环境也能启动，联网无黑框。Mac 与 Windows 可独立发补丁，分别找到适用包 |
| **3 · 改善找回和选型** | 日常功能按反馈一次选一项。FIND-01 对齐检索与命中理由，再接 FIND-02 按证据筛选并交接 | 中文印象能找回工具，精确名仍首位。私人词不影响外部结果。没有 Mac 离线或 PSD 证据时不自动勾选 |
| **4 · 发现、比较与回顾** | DISC-01 来源和涨幅，PICK-01 比较与试用回顾。IN-01 外部收件、MEDIA-01 本机 OCR 作为候选 | 能说明更新时间和依据。带 2–3 个候选回原任务，记录试用结论，在「今日」找回 |

**阶段边界。** 单账号业务继续使用原有模型。CAP-02 建议在 041 后追加独立本机存储，先核迁移占号，001–041 保持不动。多账号另排。扩展外部读取前补 API-01.4。零额度、无模型仍可完成本机保存和找回。

## 分领域任务表

任务描述以目标为主，具体范围按关联的 B 编号核对。“待前置”需先完成所列依赖或将其限定为可独立验证的替身。“候选”只在核心体验稳定后评估。括号中的数字为建议拆成的独立变更数，方便安排工作量，非时间承诺。P1 优先保障数据、费用、权限或核心结果，P2 为一般改进。风险等级与实施先后分开。

### A　先让同步、花费和交接结果可信

**CAP-01.5 / UX-01：单仓入口 #23 与提示小修 #26 均已合入，独立隔离复验通过。** #12 的命令与 041 不变；在[收集箱](../apps/desktop/src/components/capture/inbox-card.tsx)按当前账号明确 Star、只读核对并补本机同步，或从「已入库」按本机 ID 打开资料库。[卡片与撤回边界](plans/first-cycle.md#cap-01-ui)。

| ID | 现状与顺序 | 交付与完成标志 | 依赖和建议拆分 |
|---|---|---|---|
| SYNC-01 | 已合入 #8 · P1 · [本地结果](plans/first-cycle.md#sync-01) | 同步完成留在当前页，新增可见，计数与详情一致。慢响应不倒退，原筛选与仍有效的选择保留 | 本地 `11dc3c3`，两处 P1 与三处 P2 已修，统筹复验通过。首开失败提示已由 LIB-01 第 104 项验证并关闭 |
| COST-01 | [已合入 #11](https://github.com/xiexiuyu-blip/GitHub-Stars-AI-Tools/pull/11) · P1 | 按确认记录核对成员、预留与停止线，失败保留用量 | 确认弹窗随 #15 接入 |
| CAP-01 | [已合入 #12](https://github.com/xiexiuyu-blip/GitHub-Stars-AI-Tools/pull/12) · P1 | 按稳定 ID 绑定出处，补同步只读远端，统一 041 | #15、#17 已接入界面。归档与翻页重叠修复已合入 #18 |
| FLOW-01 | 已合入 #8 · P1 · [返工结果](plans/first-cycle.md#flow-01) | 改题禁止复制旧稿，同题保留手选。换账号不带入旧任务，旧请求不覆盖复制或断开新连接 | `fix/flow-01-handoff`，`e912658` 已通过统筹浏览器和原生隔离复验 |
| ARCH-01 | 同步域已合入 #9 · P2 · [任务卡](plans/first-cycle.md#arch-01) | 盘点调用者、权限、兼容与测试，保住读取 README、设置、备份和单仓重试。首个命令可独立验证 | [同步命令索引](SYNC_COMMANDS.md) 在 `e0dac2a` 通过统筹本地验收。仓库身份与部分提交的 P1 归 SYNC-02，见[复现步骤](SYNC_COMMANDS.md#writes) |
| SYNC-02 | [首段](plans/first-cycle.md#sync-02)和[第二段](plans/first-cycle.md#sync-02-followups)已合入 · P1 | 按账号和仓库 ID 提交完整快照，隔离同名仓库。按项目记录进度并恢复单步任务 | [.3 项目进度与单步恢复](plans/first-cycle.md#sync-02-item) 已合入 #10，详情页调整见 #17。.4 单仓并发随 #12 合入。见[写入与恢复](SYNC_COMMANDS.md#writes) |
| DATA-01 | [已合入 #13](https://github.com/xiexiuyu-blip/GitHub-Stars-AI-Tools/pull/13) · P1 | 单账号 039、040 升级和恢复，迁移 041 | .2–3 已合入。#19 已合入，补旧代码配对回退。.4 本机 039 → 041 手动升级已验，跨机、自动更新另验。多账号 .1、.5 留 P2 · [B048](backlog/engineering.md#b048) |

**A 验收**　在隔离库收进一批新项目，提交后中断再开，当前页能看见且每项都有去向。静默花费、错账号、错出处、重复 Star、旧交接单均为零。

### B　不用记项目名，也能找回并判断能否用

| ID | 现状与顺序 | 交付与完成标志 | 依赖和建议拆分 |
|---|---|---|---|
| LIB-01 | 已合入 #8 · P1 · [本地结果](plans/first-cycle.md#lib-01) | 全局搜索选中具体项目必能落到详情，允许返回旧筛选。修改状态后补齐下一页，换页回来定位原项目 | `28d47e8` 已补齐同步定位、宽窄屏返回、跨页写入和保存中撤销。日常 135/135，统筹浏览器 15/15 和原生临时库复验通过 |
| ARCH-02 | Step 4 · P2 | 核对旧 Hook 的实际调用方，再清理旧入口与无人使用的全库预取，按需查询，原来的设置计数、失败重试、Gist 和 README 仍有效 | ARCH-01、SYNC-01。[5,001 条对照](SYNC_COMMANDS.md#reads)显示启动与同步共读取 10,003 行旧列表，迁消费者后再撤预取（2） · [B018](backlog/engineering.md#b018) |
| ARCH-03 | Mac 首发后专项 · P2 | `lib.rs` 正文 ≤ 800 行，三模块退役外部 `curl`。随后按职责拆 `storage.rs`、`use-stars-workspace.ts` 和 `ai.rs`，同域外置测试 | ARCH-01、ARCH-02。见[分批验收](plans/next-cycle.md#after-mac) · [B022](backlog/engineering.md#b022) [B023](backlog/engineering.md#b023) |
| API-01 | [已合入 #14](https://github.com/xiexiuyu-blip/GitHub-Stars-AI-Tools/pull/14) · P1 | 本机公开字段检索、轮换和剪藏分权、原生窗口验证 | .1–3、FIND-01.2 本地范围，.4 留后续 · [B021](backlog/engineering.md#b021) |
| FIND-01 | 阶段 3 · P2 | 统一资料库、全局搜索、找方案与只读接口的基础召回，说明命中哪段。本人可找笔记、出处、正文，外部看不到私有命中痕迹 | DATA-01、API-01，先关键词与别名，再评估可选本地向量（2–3） · [B024](backlog/library.md#b024) |
| FIND-02 | 阶段 3 · P1 | “能否导出 PSD、能否离线在 Mac 用”必须有依据。未知进入待核实，不自动勾选，交接单只含最终选择、引用与限制 | 可先补反例，结合 FIND-01、FLOW-01 接入（2） · [B025](backlog/library.md#b025) |
| UX-01 | 阶段 2 · P2 | 窄窗滚动、键盘焦点和设置跳转基础能力 | 随页面迭代回归 · [B020](backlog/engineering.md#b020) |
| UX-02 | 本轮 · P1 | [11 项体验改进](plans/next-cycle.md)，先统一整理计数和暂停状态，再修连接测试、通用交接单及常用页面 | 按平台、偏好和窄窗验收，检查页移除批量入口 · [B001](backlog/organize.md#b001) [B002](backlog/organize.md#b002) [B003](backlog/organize.md#b003) [B004](backlog/organize.md#b004) [B005](backlog/organize.md#b005) [B006](backlog/release.md#b006) [B007](backlog/organize.md#b007) [B008](backlog/capture.md#b008) [B009](backlog/capture.md#b009) [B010](backlog/library.md#b010) [B011](backlog/release.md#b011) |
| PERF-01 | 本轮 · 改前已测，改后待测 · P2 | 同机比较启动、搜索、翻页和同步。回收本轮测试目录 | Step 0 留样，Step 4 在 ARCH-02 后复测 · [B017](backlog/engineering.md#b017) [B019](backlog/engineering.md#b019) |

**B 验收**　对同一组合成资料，用仓库名、中文印象、私人备注、严格格式条件分别找。能追溯命中，找不到时可更换条件，证据不足时不凑答案。只读助手看不到私人备注。前台无需预取整个旧工作区。

### C　收藏、发现、试用再回顾

| ID | 现状与顺序 | 交付与完成标志 | 依赖和建议拆分 |
|---|---|---|---|
| CAP-02 | 阶段 2 · P1 · [本机归属](plans/next-cycle.md#ownership) | 无账号时粘贴纯文、帖子或链接先存本机，再选择候选。区分内容平台和看到它的渠道。保留原文、多条推荐、具体教程路径。手动选择 Star 才写远端 | CAP-01、DATA-01，先归属与去重，再接两个明确动作（2–3） · [B014](backlog/capture.md#b014) [B015](backlog/capture.md#b015) [B016](backlog/capture.md#b016) |
| DISC-01 | 阶段 4 · P2 | 分开新项目、热门、实际涨幅和“我缺什么”。每项说明来源、统计窗口、更新时间及是否已收藏，失败保留上次成功结果 | 先标明现有榜单口径，再积累快照算涨幅（2） · [B026](backlog/library.md#b026) |
| PICK-01 | 阶段 4 · P2 | 选 2–3 项，比较用途、是否已有、平台、维护、出处和未知项。想试、试过、在用、不要了加可选一句话即可。今日能回看想试与稍后读 | FIND-02、CAP-02，先对比再回顾，客户端只读盘点另拆（2–3） · [B027](backlog/review.md#b027) [B028](backlog/review.md#b028) |
| IN-01 | 候选 · P2 | 先接浏览器与手机分享。电脑关机时外部暂存，重开断点拉取、重复投递只存一次。可选飞书收件，OpenClaw 可替换 | CAP-02、API-01。先本地模拟断网和重放，再单独验证真实来源（2） · [B029](backlog/capture.md#b029) [B030](backlog/capture.md#b030) |
| MEDIA-01 | 候选 · P2 | 截图优先本机 OCR，原图可回看、可删除、可恢复。云端识图另评授权、费用和隐私 | CAP-02、DATA-01，本地附件、识别（2） · [B031](backlog/capture.md#b031) |
| REL-02 | 原提醒已合入 #24、#26 · GitHub 来源待实现 | 在最近发布中按系统和架构选最高可用正式版，打开对应的本仓库版本页。保留跳过、稍后、关停和手动入口 | [GUI 系统代理、TUN、条件请求与网页验包](release/macos-trial-notice.md#network) · [B013](backlog/release.md#b013) |
| REL-01 | 离线检查已合入 #20 · Mac 单平台打包待实施 | 一次生成 Mac 安装包、摘要和说明。发版时作为 Release 附件发布并核对下载 | [维护者交接](HANDOFF.md) · [用户安装说明](release/mac-trial-checklist.md) · [B012](backlog/release.md#b012) |
| WIN-01 | ARCH-03 第 1 批后 · P2 | Windows x64 验证 VC++ 运行库、联网无黑框、凭据、资料恢复及按平台提醒 | 仅依赖 Mac 首发、`lib.rs` 拆分和外部 `curl` 退役。独立于存储与前端重构 · [B052](backlog/release.md#b052) |

**C 验收**　把同一工具经不同渠道收两次，只出现一个工具、两条可追溯出处。同仓两个 Skill 可独立选择。断网、无模型、零额度可保存、找回、比较、记试用结果并交接。未排入本批的候选能力单列，不计入已交付。

## 取舍与推进方式

- 独立分支只报告本提交的证据。合并后从新主线重建再验，候选检查按[交接指南](HANDOFF.md)执行。
- 每次只做一个可演示结果。优先添加可重复测试，保留已发布行为，再迁移调用方。每次合并后更新原需求和证据链接，阶段目标或后续顺序变化再更新本表。完成必须能从验收记录回到具体提交。
- 保留[收集场景细节](plans/capture-to-use.md)和[旧版评审](reviews/2026-11-29-frontend-and-references.md)供查证。问答、跨设备写入和云端识图另行评估。暂不做团队平台、登录态抓取、自动安装执行、强制填标签或默认付费处理。
