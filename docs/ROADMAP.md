# Fox Stars Lab 升级计划与任务清单

<a id="public-roadmap"></a>

## 接下来，你能用它做什么

**已经可用**　[v2.3.0](https://github.com/xiexiuyu-blip/GitHub-Stars-AI-Tools/releases/tag/v2.3.0) 提供 [Mac](release/mac-trial-checklist.md) 和 [Windows 11 x64](release/windows-x64.md) 安装包及 [SHA256SUMS](https://github.com/xiexiuyu-blip/GitHub-Stars-AI-Tools/releases/download/v2.3.0/SHA256SUMS)。可以先在本机收集，连接 GitHub 后整理 Stars，按用途找方案。后续计划会根据试用反馈调整。

| 进度 | 想解决的事 | 怎么知道有用 |
|---|---|---|
| 继续验证 | [Windows 11 x64](backlog/release.md#b052) 的安装、联网、升级与保留资料 | 托管环境已通过安装、模拟升级和重装。干净的 Windows 11 真机首次安装、桌面缩放和连续收集体验仍待验证 |
| 已发布 · 控制花费 | [按需 AI 与后台整理分开](backlog/organize.md#b068)，同时支持[记下试用结论](backlog/review.md#b028) | 只想翻译或搜索时无需启动后台整理。试过的工具可以直接写下为什么选它 |
| 已发布 · 中文找工具 | [用一句话搜 GitHub](backlog/explore.md#b055)，可补充或撤销筛选条件 | 说清想用的系统和硬条件，查看原文、安装包线索和待核实项 |
| 已发布 · 连续阅读 | [中文与原文切换](backlog/explore.md#b056)，支持长文分段阅读 | 可切回原文核对，复制命令不变。已缓存的译文可离线查看 |
| 已发布 · 发现 | [图文卡](backlog/explore.md#b057)、[常用频道](backlog/library.md#b047) | 保持原来的阅读位置，编辑筛选条件后反复使用 |
| 后续 · 找回与比较 | [本机统一找回](backlog/library.md#b024)、[按证据筛选](backlog/library.md#b025)、合并收藏与在线结果、跨来源追问 | 不用重复输入全部要求，能对比两三个工具并核对推荐依据 |
| 评估中 | [本次会话最近看过](backlog/explore.md#b058)、[许可出处](backlog/daily.md#b062)、[应用内更新](backlog/release.md#b067) | 先验证实际需要和升级可靠性 |

[告诉我们你卡在哪一步](https://github.com/xiexiuyu-blip/GitHub-Stars-AI-Tools/issues/new?template=issue.yml) · [查已收录的建议](backlog/README.md) · [查看所有正式版本](https://github.com/xiexiuyu-blip/GitHub-Stars-AI-Tools/releases)

## 维护者的阶段与依赖

**目标**　看到好工具时随手存。过几个月只记得“能把图片拆成图层”，仍能找到原项目、辨明限制、选出两三个试用，并把选中的工具和出处准确交给 AI。个人本机使用优先，保留今日、资料库、找方案、发现、收集和设置。零额度也能完成核心流程。

这里统一维护排期。[需求池](backlog/README.md)记录状态与证据，[本轮计划](plans/next-cycle.md)划分交付范围，[测试计划](TEST_PLAN.md)按任务号查验收。

**版本沿革**　从 Mac v2.2.1 到 [v2.2.2](https://github.com/xiexiuyu-blip/GitHub-Stars-AI-Tools/releases/tag/v2.2.2)，主线合入参数化存储、命令装配拆分、进程内联网和 Windows 适配。v2.3.0 在 043 之后追加费用账本（044）、译文缓存（045）和发现频道（046）。升级前务必保留整库备份，旧版只能配对应的旧库。

## 双端维护版 v2.3.1

本轮先处理误操作、草稿、用量核对和恢复启动，再验阅读、收集、账号导出和只读搜索。沿用下表分工，两个平台复用原有 046 数据结构。

## 从哪里开始

| 首发前的历史核对点（截至 #32） | 已有能力 | 对开发的影响 |
|---|---|---|
| 历史标签 `v2.1.1-fox.1` · `50274e4` | 039，发现和分页等已有一轮加固 | 作为老库升级起点。记录版本还要带提交和迁移号 |
| 治理前 `befdb8c` · 截至 #26（含隐私整改） | 同步、交接、资料库、单仓收藏、数据回退、原生更新提醒及试用状态小修 | 基线版本 `2.1.1-fox.1`，迁移 041 为 `capture_reconcile_v2`。小修合入前隔离验收 199/199 |
| 本地自用 `2.2.0-fox.1` · `b6350c3` | Apple Silicon 临时签名，候选全量 10/10，浏览器 199/199，039 → 041 已完成本机手动升级及两次启动 | 配对回退在隔离副本通过。发布工具处理构建路径、最低系统声明和完整许可，记录实际测试范围 |
| #28 · `7a4fa97` | 规划合入，迁移 041 | Step 0 同机改前样本已留存 |
| #30、#31、#32 · `bfaec25` | 日常体验、Mac 更新、本机收集，迁移 043 | 239 项浏览器基线。Step 4 保留原用例并新增 235 |

先看[接手顺序与当前现场](plans/next-cycle.md#governance)及[项目资料入口](README.md)。安装与更新请看 [Mac 指南](release/mac-trial-checklist.md)或 [Windows 指南](release/windows-x64.md)。架构参考见[技术说明](ARCHITECTURE.md)。

## 任务表

### M1　已合入，历史证据按提交查阅

| ID | 现状与顺序 | 交付与完成标志 | 依赖和建议拆分 |
|---|---|---|---|
| INBOX-01 | **已合入 #18 · P1** · [跨页面撤销](plans/first-cycle.md#inbox-01) | 离开收集页再回来，旧提示撤销后当前列表、计数和存储一致，无失效的「恢复」操作 | 原 143–159 保留，已补页面卸载和换号 |
| LIB-02 | **已合入 #22 · P2** · [待整理翻页](plans/first-cycle.md#lib-02) | 生成说明后移出不再匹配的行，下一页不跳项，保留仍有效的选择 | 已补分页回归，关联 [#10 意见](https://github.com/xiexiuyu-blip/GitHub-Stars-AI-Tools/pull/10#discussion_r4905038839)、LIB-01 和 SYNC-02.3 |

**验收范围**　早期组合树 `fac45c1a` 的浏览器和追加组件用例覆盖不同。原反例、修复与[补测方法](TEST_PLAN.md#m1-check)保留在首批任务和测试计划。#19 的[合成回退](quality/upgrade-rehearsal.md)、#20 的[离线检查](HANDOFF.md#rel-01)与本机安装升级分别记录。历史备份路径不代表可用的恢复点。后续发布按[当前方案](release/macos-trial-notice.md)执行。

### M1 之后的阶段对照

本段保留阶段编号，新需求先后见[公开计划](#public-roadmap)。下方 A/B/C 表按能力归类。保留原阶段编号方便追溯。Mac 首发的 Step 0–4 只在阶段 2 内使用。

| 阶段 | 按顺序交付 | 可演示的结果 |
|---|---|---|
| **2 · Mac 首发（v2.2.0，已发布）** | [Step 0–4](plans/next-cycle.md#mac-steps) 依次留样、修日常体验、打通安装提醒、补本机收集、复测并发版 | 19 项按依赖验收，朋友可匿名下载使用。无账号也能存和查；已连接后只在明确选择时 Star。发布后即开始日常维护 |
| **首发后 · 架构专项** | 第 1 批分两项：4A 命令装配已合入；4B 按收集、榜单和网页抓取三域验收。存储段已先行合入，前端共享状态、AI 与其余同域测试另排 | 业务路径可独立复验，命令、权限、事件和写入语义不变。各批可单独撤回 |
| **第 1 批后 · Windows x64（已发布，真机待验）** | WIN-01 两项工程前置均已完成；存储、AI、前端重构均不阻塞。干净安装、升级与恢复须另作真机验证 | Windows 无开发环境也能启动，联网无黑框。Mac 与 Windows 可独立发补丁，分别找到适用包 |
| **3 · 改善找回和选型** | 日常功能按反馈一次选一项。FIND-01 对齐检索与命中理由，再接 FIND-02 按证据筛选并交接 | 中文印象能找回工具，精确名仍首位。私人词不影响外部结果。没有 Mac 离线或 PSD 证据时不自动勾选 |
| **4 · 发现、比较与回顾** | DISC-01 来源和涨幅，PICK-01 比较与试用回顾。DISC-02 图文与频道已随 v2.3.0 发布。跨设备收件和 OCR 暂缓 | 能说明更新时间和依据。带 2–3 个候选回原任务，记录试用结论，在「今日」找回 |

**阶段边界。** 单账号业务沿用原有模型。CAP-02 已在 041 后追加本机收集和身份迁移（042、043），v2.3.0 保留 001–043。多账号另排。扩展外部读取前补 API-01.4。零额度、无模型仍可完成本机保存和找回。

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
| ARCH-02 | 已合入 #33 · P2 | 核对旧 Hook 的实际调用方，再清理旧入口与无人使用的全库预取，按需查询，原来的设置计数、失败重试、Gist 和 README 仍有效 | ARCH-01、SYNC-01。[5,001 条对照](SYNC_COMMANDS.md#reads)旧列表从 10,003 行降至 0 行 · [B018](backlog/engineering.md#b018) |
| ARCH-03 | B022 分期推进 · 存储段 ARCH-03.3 已合入 | 保留 `storage.rs` 入口、排序分页和事务回滚契约。[ARCH-03.4A](TEST_PLAN.md#command-assembly) 验 `lib.rs` ≤ 800 行和 153 个命令契约；[4B 联网专项](TEST_PLAN.md#http-transport)验正文 GET、短链 HEAD、榜单和网页抓取。前端共享状态、AI 与其余同域测试另排 | ARCH-01、ARCH-02。[分批边界](plans/next-cycle.md#after-mac) · [存储验收](TEST_PLAN.md#storage-contract) · [B022](backlog/engineering.md#b022) [B023](backlog/engineering.md#b023) |
| API-01 | [已合入 #14](https://github.com/xiexiuyu-blip/GitHub-Stars-AI-Tools/pull/14) · P1 | 本机公开字段检索、轮换和剪藏分权、原生窗口验证 | .1–3、FIND-01.2 本地范围，.4 留后续 · [B021](backlog/engineering.md#b021) · v2.3.0 已提供只读自检 [B066](backlog/daily.md#b066) |
| FIND-01 | 阶段 3 · P2 | 统一资料库、全局搜索、找方案与只读接口的基础召回，说明命中哪段。本人可找笔记、出处、正文，外部看不到私有命中痕迹 | DATA-01、API-01，先关键词与别名，再评估可选本地向量（2–3） · [B024](backlog/library.md#b024) |
| FIND-02 | 阶段 3 · P1 | “能否导出 PSD、能否离线在 Mac 用”必须有依据。未知进入待核实，不自动勾选，交接单只含最终选择、引用与限制 | 可先补反例，结合 FIND-01、FLOW-01 接入（2） · [B025](backlog/library.md#b025) |
| UX-01 | B020 小修已随 v2.2.1 发布 | 设置分类与跳转、详情返回和提示条避让列表。两种窗口复验收集操作 | [B020](backlog/engineering.md#b020)；B044 本机冷、热两轮均未复现，保留未排期 P2 |
| UX-02 | 已合入 #30–32 · P1 | [11 项体验改进](plans/next-cycle.md)，先统一整理计数和暂停状态，再修连接测试、通用交接单及常用页面 | 按平台、偏好和窄窗验收，检查页移除批量入口 · [B001](backlog/organize.md#b001) [B002](backlog/organize.md#b002) [B003](backlog/organize.md#b003) [B004](backlog/organize.md#b004) [B005](backlog/organize.md#b005) [B006](backlog/release.md#b006) [B007](backlog/organize.md#b007) [B008](backlog/capture.md#b008) [B009](backlog/capture.md#b009) [B010](backlog/library.md#b010) [B011](backlog/release.md#b011) · v2.3.0 已提供 [B065](backlog/daily.md#b065) 空框填入示例 |
| PERF-01 | 首发同机复测与临时目录回收已合入 #33 · P2 | 同机比较启动、搜索、翻页和同步。回收本轮测试目录 | Step 0 留样，Step 4 在 ARCH-02 后复测 · [B017](backlog/engineering.md#b017) [B019](backlog/engineering.md#b019) |

**B 验收**　对同一组合成资料，用仓库名、中文印象、私人备注、严格格式条件分别找。能追溯命中，找不到时可更换条件，证据不足时不凑答案。只读助手看不到私人备注。前台无需预取整个旧工作区。

### C　收藏、发现、试用再回顾

| ID | 现状与顺序 | 交付与完成标志 | 依赖和建议拆分 |
|---|---|---|---|
| CAP-02 | 已合入 #32 · P1 · [本机归属](plans/next-cycle.md#ownership) | 无账号时粘贴纯文、帖子或链接先存本机，再选择候选。区分内容平台和看到它的渠道。保留原文、多条推荐、具体教程路径。手动选择 Star 才写远端 | CAP-01、DATA-01，先归属与去重，再接两个明确动作（2–3） · [B014](backlog/capture.md#b014) [B015](backlog/capture.md#b015) [B016](backlog/capture.md#b016) |
| DISC-01 | 阶段 4 · P2 | 分开新项目、热门、实际涨幅和“我缺什么”。每项说明来源、统计窗口、更新时间及是否已收藏，失败保留上次成功结果 | 先标明现有榜单口径，再积累快照算涨幅（2） · [B026](backlog/library.md#b026) |
| PICK-01 | 阶段 4 · P2 | 比较两三个工具，标明用途、平台、维护、限制与出处，沿用现有阅读状态 | FIND-02，试用笔记归 UX-03 · [B027](backlog/review.md#b027) |
| IN-01 | 浏览器轻量收集候选 · P2 | 当前只评估主动保存 GitHub 推荐链接和选段，手机离线收件暂缓 | [B029](backlog/capture.md#b029) [B030](backlog/capture.md#b030) |
| MEDIA-01 | 暂缓 · P2 | 通用截图识别交由独立工具评估，暂不纳入本产品交付 | [B031](backlog/capture.md#b031) |
| REL-02 | GitHub 来源已合入 #31 · 更新面板小修已随 v2.2.1 发布 | 在最近发布中按系统和架构选最高可用正式版，打开对应的本仓库版本页。保留跳过、稍后、关停和手动入口 | [GUI 系统代理、TUN、条件请求与网页验包](release/macos-trial-notice.md#network) · [B013](backlog/release.md#b013) |
| REL-01 | 双端 v2.3.0 已发布 · 真机覆盖另验 | Release 提供 Apple Silicon DMG、Windows x64 EXE 与 `SHA256SUMS`，下载后按安装说明核对摘要 | [维护者交接](HANDOFF.md) · [Mac](release/mac-trial-checklist.md) · [Windows](release/windows-x64.md) · [B012](backlog/release.md#b012) |
| WIN-01 | [#41](https://github.com/xiexiuyu-blip/GitHub-Stars-AI-Tools/pull/41) 已合入，v2.2.2 首发，v2.3.0 干净真机待验 · P2 | Windows x64 验证 VC++ 运行库、联网无黑框、凭据、资料恢复及按平台提醒 | 仅依赖 Mac 首发、`lib.rs` 拆分和外部 `curl` 退役。独立于存储与前端重构 · [B052](backlog/release.md#b052) |

**C 验收**　把同一工具经不同渠道收两次，只出现一个工具、两条可追溯出处。同仓两个 Skill 可独立选择。断网、无模型、零额度可保存、找回、比较、记试用结果并交接。未排入本批的候选能力单列，不计入已交付。

### v2.3.0 已发布范围与后续工作

| ID | 体验目标 | 拆分与依赖 | 需求 |
|---|---|---|---|
| DESK-01 | Mac 关窗驻留、唤回原窗口与显式退出 | Mac 用 ⌘W 隐藏窗口、⌘Q 退出。Windows 关窗退出 | [B069](backlog/daily.md#b069) |
| COST-02 | 按需 AI 费用与后台整理独立控制 | 044 费用账本，后台暂停不影响已授权的按需请求 | [B068](backlog/organize.md#b068) [B070](backlog/organize.md#b070) [B061](backlog/daily.md#b061) |
| UX-03 | 详情原地写试用结论 | 支持笔记和个人标签筛选，收集可只选新项目 | [B028](backlog/review.md#b028) [B032](backlog/capture.md#b032) |
| READ-01 | 全局中文阅读 | 支持五页阅读和长文分段，保留命令和原文链接 | [B056](backlog/explore.md#b056) |
| FIND-03 | 中文找项目与追问 | 已支持公开 GitHub 检索、同轮修改与追问。跨来源比较和追问留待后续 | [B055](backlog/explore.md#b055) |
| DISC-02 | 通过图片和可编辑频道找项目 | 支持图文卡、手动设置频道和缓存回看。也可选用 AI 起草筛选条件，按需计费 | [B057](backlog/explore.md#b057) [B047](backlog/library.md#b047) |

## 取舍与推进方式

- 独立分支只报告本提交的证据。合并后从新主线重建再验，候选检查按[交接指南](HANDOFF.md)执行。
- 每次只做一个可演示结果。优先添加可重复测试，保留已发布行为，再迁移调用方。每次合并后更新原需求和证据链接，阶段目标或后续顺序变化再更新本表。完成必须能从验收记录回到具体提交。
- 保留[收集场景细节](plans/capture-to-use.md)和[旧版评审](reviews/2026-11-29-frontend-and-references.md)供查证。问答、跨设备写入和云端识图另行评估。暂不做团队平台、登录态抓取、自动安装执行、强制填标签或默认付费处理。
