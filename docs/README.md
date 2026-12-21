# Fox Stars Lab 项目入口

**本地优先的个人工具资料库。** 今天从 Stars 或帖子里存下工具，日后按问题找回，核实出处和限制，再挑出适合的项目自己试或交给 AI。先看[产品能力和缺口](PRODUCT.md)，再看[当前版本与排期](ROADMAP.md)。试用者直接看[安装和更新](release/mac-trial-checklist.md)。

## 按要解决的问题找资料

Windows 测试人员可查 [#41 的安装、升级与恢复演练](https://github.com/xiexiuyu-blip/GitHub-Stars-AI-Tools/blob/579a25b9d2fc0aef55a1dc966b93f2ff81cb9902/docs/release/windows-x64.md)。这是候选分支的验收资料。合入后按当前提交的 `docs/release/windows-x64.md` 执行。

| 要做的事 | 去这里 | 这里维护什么 |
|---|---|---|
| 查看下一步、提交建议 | [公开计划](ROADMAP.md#public-roadmap) · [GitHub 反馈](https://github.com/xiexiuyu-blip/GitHub-Stars-AI-Tools/issues) | 方向和讨论，正式版本看发布附件 |
| 评估改动、交给另一会话 | [工作方式和模板](specs/README.md) · [开工提示词](specs/prompts.md) | 按规模选择，重用已有设计和用例 |
| 判断一个需求值不值得做 | [产品定义](PRODUCT.md) | 用户、使用过程、已有能力与边界 |
| 存新想法、查反馈进度 | [需求池](backlog/README.md) → [接收规则](WORKFLOW.md#intake) | 查重、评估、单项状态、是否排期及交付证据 |
| 查看进度、选下一项 | [路线图](ROADMAP.md) → [下一轮计划](plans/next-cycle.md) | 路线图记录各批次目标、依赖和先后。计划写实施细节、文件分工与[本轮盘点](plans/next-cycle.md#governance) |
| 开发或换人接手 | [协作守则](../AGENTS.md) → [开发流程](WORKFLOW.md) → [环境与排错](HANDOFF.md) | 红线、需求与验收、当前分支和验证入口。其他 AI 入口引用同一套规则 |
| 定位代码与设计 | [技术架构](ARCHITECTURE.md) · [同步命令](SYNC_COMMANDS.md) · [视觉设计](../apps/desktop/DESIGN.md) · [统一用词](rebuild/文案审读.md) | 用户动作对应哪些组件、状态、命令、事务和权限 |
| 复现、测试、回退 | [测试计划](TEST_PLAN.md) → [专项用例](quality/cases.md) · [浏览器环境](../tools/dev-ui/README.md) · [升级演练](quality/upgrade-rehearsal.md) | 按同一任务编号查命令、样本、预期和额外验证。实测结果带提交，写在交付记录中 |
| 交付和发布 | [贡献指南](../CONTRIBUTING.md) · [CI 与脱敏](CI_GUIDE.md) · [安全反馈](../SECURITY.md) · [Mac 发布与提醒](release/macos-trial-notice.md) | 代码合入、候选构建、本机安装、GitHub 发布分别核验。下载看对应系统的 Release 附件 |

## 本机目录怎么读

| 位置 | 用途和维护边界 |
|---|---|
| [根目录](../) · [.github](../.github/) | 首页、规则、许可、包管理与构建配置。Issue、PR 模板和自动检查在 `.github/`。旧发布工作流的适用范围见发版方案 |
| [apps/desktop/src](../apps/desktop/src/) | `pages/v2` 五个工作台，`pages/settings` 设置，`components` 展示，`hooks` 和 `providers` 管状态，`lib` 放契约、逻辑和测试。`features` 有旧实现，先查调用和测试再动 |
| [apps/desktop/src-tauri](../apps/desktop/src-tauri/) | Rust 命令与业务规则、数据库、权限和应用构建。生成清单与命令权限配套校验。打包脚本见 [scripts](../apps/desktop/scripts/) |
| [packages](../packages/) | TypeScript 共享包与存储资源。桌面迁移只认 [storage/migrations/fox](../packages/storage/migrations/fox/) 和 [Rust 登记表](../apps/desktop/src-tauri/src/db/migrations.rs)。上层三份 SQL 和重建期 SQL 不参与桌面编号 |
| [tools/cards](../tools/cards/) · [tools/dev-ui](../tools/dev-ui/) | 自动验证从 [run.sh](../tools/cards/run.sh) 进入。浏览器替身与旅程在 `dev-ui`。同目录保留旧派工、集成脚本，日常不使用，见[维护规则](WORKFLOW.md#workspace) |
| [tools/mcp](../tools/mcp/) · [web-clipper](../tools/web-clipper/) · [fsl.mjs](../tools/fsl.mjs) | 只读桥接、剪贴板原型和独立数据库工具。数据库工具可显式写回，开发测试只给它合成库 |
| `node_modules/`、`.corepack/`、`src-tauri/runtime/`、`target/ui-deps/` | 本地依赖与运行库。缺失按[环境说明](HANDOFF.md)准备。`.codegraph/` 是可重建的检索索引 |
| `target/verification/`、构建目录与缓存 | 验收现场、本地构建与日志。不会随 Git 交接。有价值的结论脱敏写回原任务，仅保留仍需的证据。`.git/` 保存代码历史和分支，单独管理 |

## 资料怎么归类

- **构建和测试仍在读取**　[重建规格](rebuild/spec/) 的四份 JSON 与[检索评测集](quality/embedding-golden.json)保留原路径。[候选评测集](quality/embedding-golden-v3-candidate.json)另作比较。[运行库许可](licenses/embedding-runtime.md)与[仓库许可](../LICENSE)随分发核对。
- **现行流程与历史记录同处一处**　[rebuild 说明](rebuild/README.md)标明编译资源、用词、旧接口样例与历史任务的边界。[首批任务](plans/first-cycle.md)查原始反例与撤回方法。[历史升级记录](rebuild/切库清单.md)里的版本、路径和授权对应当次操作。
- **方案与版本记录**　[release](release/) 放现行发布方法和安装说明，[releases](releases/) 放过去的版本日志。[初始测试](quality/baseline.md)、[上游向量验收](quality/local-vector-search-acceptance.md)只代表当时样本。
- **设计来源**　[前端评审](reviews/2026-11-29-frontend-and-references.md)、[Starcat 对标](reviews/2026-12-18-starcat-engineering-benchmark.md)、[Gemini 评审](reviews/gemini/README.md)、[早期收集场景](plans/capture-to-use.md)、[旧分工](plans/v2.2-execution-split.md)及[上游归档](archive/README.md)供追溯。外部对话中的决定采纳后写回相应现行文档，不要求下一位开发者访问个人目录。

遇到资料冲突时，当前行为查同一提交的代码与可复现测试，产品取舍查已确认的使用场景，排期查路线图，单项状态和证据查需求池。修正产生错误的原文，并给保留的旧记录标注适用时间。
