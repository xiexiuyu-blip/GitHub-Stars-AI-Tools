# Fox Stars Lab 文档总目录

> **准备接手**　先看[版本与开发环境](HANDOFF.md)，再打开[升级计划](ROADMAP.md)。[SYNC-01 同步后当前页更新](plans/first-cycle.md#sync-01) 已通过本地验收，待合入。[FLOW-01 交接单](plans/first-cycle.md#flow-01) 已通过本地验收，待合入。[LIB-01 资料库定位和分页](plans/first-cycle.md#lib-01) 已通过本地独立验收，待合入。[ARCH-01 同步域](plans/first-cycle.md#arch-01) 已通过本地独立验收，待合入。[SYNC-02 仓库身份和完整快照](plans/first-cycle.md#sync-02) 首段统筹本地验收通过，待合入。

| 现在想做什么 | 从哪里开始 | 应留下什么 |
|---|---|---|
| 提需求、报问题 | [需求接收与开发流程](WORKFLOW.md) | 原始场景、最小范围和可验证结果 |
| 规划下一批工作 | [任务清单](ROADMAP.md) · [首批任务卡](plans/first-cycle.md) | 一张可独立演示、测试和撤回的卡 |
| 拆大文件、接手维护 | [架构与分步迁移](ARCHITECTURE.md) · [交班和排错](HANDOFF.md) | 现有调用证据、行为保护、边界和恢复办法 |
| 交给 AI 测试 | [测试计划](TEST_PLAN.md) · [专项用例](quality/cases.md) · [初始实测](quality/baseline.md) | 执行 `tools/cards/run.sh verify all`，按卡补测并标明未测范围 |

路线图管优先级和状态，测试计划管通过条件，基线记录只代表该次实测。旧计划用于查原始需求。

---

## 一、产品与工程文档

| 文档 | 适合谁看 | 核心内容 |
|---|---|---|
| [../README.md](../README.md) | 所有人 | 项目首页定位、五个工作台与设置速览、快速启动与许可证说明 |
| [PRODUCT.md](PRODUCT.md) | 产品 / 研发 / 协作者 | 产品设计、用户旅程、功能细节、AI 额度闸门与边界 |
| [ARCHITECTURE.md](ARCHITECTURE.md) | 研发工程师 / AI 开发者 | Monorepo 结构、React ↔ Tauri IPC ↔ Rust ↔ SQLite 架构、命令契约与外部接口 |
| [同步命令索引](SYNC_COMMANDS.md) | 同步、资料库和设置维护者 | 按操作查命令、参数、权限、事务、失败恢复与旧列表读量 |
| [ROADMAP.md](ROADMAP.md) | 产品 / 研发负责人 | 版本核对、实施顺序、依赖与完成条件 |
| [HANDOFF.md](HANDOFF.md) | 新接手同事 | Day-1 上手清单、开发运行、验证命令、发版与正式版原地升级入口 |
| [CI_GUIDE.md](CI_GUIDE.md) | 团队协作 / CI | 草稿 PR 开发流程、4 项 GitHub Checks 解读、双远端同步与回归用例规范 |
| [../CONTRIBUTING.md](../CONTRIBUTING.md) | 团队同事 / 开源贡献者 | 分支协作规则、PR 核对项、迁移冲突解决与贡献授权说明 |
| [../SECURITY.md](../SECURITY.md) | 所有协作者 / 安全研究者 | 核心安全边界、私密漏洞报告流程与凭据脱敏要求 |
| [../apps/desktop/DESIGN.md](../apps/desktop/DESIGN.md) | 前端 / 设计 | 语义色板、排版、组件规格与设置页文案写法规范 |

---

## 二、现行工程规范与测试资产

| 路径 | 用途与重要约束 |
|---|---|
| [rebuild/spec/](rebuild/spec/) | 编译期内嵌规格文件（`ai_card.schema.json`、`discover_queries.json`、`scenarios_seed.json`、`taxonomy_seed.json`）。由 Rust `include_str!` 直接编译，**禁止移动路径** |
| [quality/embedding-golden.json](quality/embedding-golden.json) | `embedding.rs` 单测内嵌的检索黄金评测集，**禁止移动路径** |
| [quality/local-vector-search-acceptance.md](quality/local-vector-search-acceptance.md) | 上游历史参考，内含旧版真实库路径。当前自动测试只用合成库 |
| [前端评审与同类工具参考](reviews/2026-11-29-frontend-and-references.md) | 2026 年 11 月 29 日实测问题、截图、竞品对照与待评估的版本建议 |
| [Starcat 产品与工程对标](reviews/2026-12-18-starcat-engineering-benchmark.md) | Starcat 的选型与回归测试，以及 Zotero、SQLite、VS Code 可借鉴的资料管理和交付方法；不替代路线图 |
| [licenses/embedding-runtime.md](licenses/embedding-runtime.md) | 本地 Embedding 运行时依赖的许可证与来源说明 |
| [rebuild/切库清单.md](rebuild/切库清单.md) | 正式版 **D2 原地升级 SOP**（备份 → 迁移演练 → 构建 → 替换 → 只读核验 → 回滚）及历史升级实录 |
| [rebuild/文案审读.md](rebuild/文案审读.md) | 全应用统一中文用词表与多轮界面文案审读台账 |
| [rebuild/微信联动接入.md](rebuild/微信联动接入.md) | 外部工具通过本地 API `POST /v1/capture` 向收集箱投递链接的接口说明 |
| [Gemini 审核交付与本地验收](reviews/gemini/README.md) | 复核后修复、外部接入原型、语义评测候选、审查事项和验收命令 |

---

## 三、版本发布日志

- **[releases/v2.1.0-fox.1.md](releases/v2.1.0-fox.1.md)**：`2.0` 重建至 `2.1.0-fox.1` 的完整演进与验证记录
- 早期 1.x 发布日志保留在 [releases/](releases/)（`v0.1.0.md` 至 `v1.5.3.md`）

---

## 四、历史归档（仅作溯源，不再作为现行口径）

- [从收集到使用](plans/capture-to-use.md) 与 [旧分工清单](plans/v2.2-execution-split.md) 保留场景背景与先前设想。
- **[rebuild/README.md](rebuild/README.md)**：`docs/rebuild/` 目录索引，区分现行规格文件与 2.0 初期设计稿、任务卡（`任务卡/`）、原型与 MCP 草案。
- **[archive/README.md](archive/README.md)**：`docs/archive/v1/` 目录索引，集中保存上游 v0.1–v1.5.3 阶段的分析、规划、阶段报告与旧版截图。
