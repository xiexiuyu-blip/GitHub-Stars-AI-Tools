# 从 Starcat 到 Fox Stars Lab：值得借鉴的产品与工程做法

**最值得借两件事：让一次工具选择有原文可查，让一次错误写入能被测试稳定抓住。** 前者能改善 Fox 的「找方案」，后者能直接用于当前收集箱撤销和资料库漏项。两件事都不需要换技术栈，也不需要先上向量模型。

2026-12-18 核对。本机 Starcat 为 Direct 1.9.1，安装包记录的源码提交为 `9d4cc2c`；Fox 代码基线为 `fb9b90d`。产品行为依据[发布说明][sc-release]、[已有实机截图对照](../rebuild/页面存档/Starcat对照-V4/index.html)和 Fox 源码；工程行为依据下文链接的测试。任务状态取自 12 月 17 日的[工作区路线图](../ROADMAP.md)，不是发布声明。本文是参考资料，不新增任务或改排期；其他同类工具见[前一轮评审](2026-11-29-frontend-and-references.md)。

## 一、从 Starcat 学产品：从哪儿看到，不等于凭什么选它

用一个任务贯穿对照：**“我以前收过能拆图层的工具，这次要在 Mac 上离线导出可编辑 PSD。”** 用户需要的不是更多卡片，而是依次回答四个问题：

1. **当时为什么收？** Starcat 1.9.1 从仓库详情的来源标识可回到 Linux.do 原讨论。Fox 也[已经能打开推荐出处，且与个人备注分开](../../apps/desktop/src/components/library/item-detail.tsx#L378-L425)，不必再做一个出处页。值得补的是：在挑候选的地方就能展开两条推荐，看见各自的原文和链接，不把推荐原话当成自己的试用结论。
2. **记不起名字，怎样找回？** Starcat 的[智能集合][sc-collections]提供重复使用的视图。Fox [已有场景、状态和多维筛选](../PRODUCT.md)，保留上次筛选也不等于拥有多个可命名的视图。可先试一个“想试的图像工具”：它是筛选条件，不是第二份收藏；把工具改成“在用”后，应从该视图消失，但仍在资料库。只有这种组合确实反复使用，才值得做通用集合编辑器。
3. **搜到它，是否就能用？** Starcat 的[问答引用][sc-citation]可以显示实际命中的片段，不要求先有向量。Fox 已有中文说明、匹配理由和交接单。对上面的任务，提到“图层”足以列为候选，不足以证明能导出 PSD。建议把“导出 PSD”“Mac 可用”“可离线”分别对照原句；没有依据就显示“待核实”，不自动勾选。最后交给助手的是用户选中的工具、依据与限制，不是整份搜索结果。这正是 FIND-01/02 的范围。
4. **在应用里问，还是交给助手做？** “这两个工具哪个支持离线？”适合圈选后在应用内答，并能点回证据；“用选中的工具处理这批图”才适合交接单。Starcat 的[助手接入对照](../rebuild/页面存档/Starcat对照-V4/index.html#agent)还展示了配对、复制配置和撤销授权。Fox 已有[只读 MCP 原型与字段范围](../ARCHITECTURE.md)，值得借的是接入与撤销都清楚，而非默认开放写入。外部检索不能用私人笔记暗中影响命中或计数。完整问答和跨设备写入仍是另行评估项。

## 二、从 Starcat 学工程：看测试里究竟断言了什么

**让测试决定哪个请求最后回来。** Starcat 的[分页测试][sc-pages]先扣住旧查询，切换分类并等新查询完成，再放行旧结果，断言界面仍是新分类的 ID；同一条件并发刷新，还断言数据库只查一次。Fox 已对交接单和换账号处理迟到回执，不需要再造一层全局框架。当前最有价值的是把同一技巧用在两条[已记录的失败路径](../quality/cases.md#inbox-01)：

- **收集箱撤销（INBOX-01）：** 从一条未绑定仓库的 `ready` 记录开始，归档后经主导航离页再回来；在「已归档」点旧提示撤销，再尝试点原行的「恢复」。正确结果是该行已移出，旧按钮不可操作；两次写入依次为 `archived`、`ready`，没有第三次误写 `pending`。若写成功但重读失败，重试只能读；换账号后旧动作不得写。这个预期取决于起始状态：原本是 `pending` 的记录，撤销回 `pending` 是对的。
- **资料库翻页（LIB-02）：** 82 条待整理，第一页 1–80；扣住下一页，让第 1 条先整理完成，再放行旧页。加载到底必须是 **2–82 各一次**。只断言总数为 81，漏一条又重复一条也能过。完整对照见[专项用例](../quality/cases.md#lib-02)。

**先数无用读取，再谈“快了多少”。** Starcat [分别断言][sc-reads]首屏只取一页、总数仍是全体、全选只读轻量身份字段；一次状态变化也不应清掉与它无关的查询缓存。Fox 的[5,001 条合成数据实验](../SYNC_COMMANDS.md#reads)已记录：一轮启动与同步中，旧列表共返回 10,003 行。这是浏览器替身的读取量，**不是原生耗时**。PERF-01 先留同机基线；ARCH-02 迁走最后一个使用旧列表的页面后，验“未打开时该列表全量读取为零”，再比较首行可操作耗时。不要用别人的毫秒数当我们的门槛。

**异步产物只对产生它的那版输入有效。** Starcat 的[索引测试][sc-index]把分片 ID、正文哈希和任务领取编号一起核对：内容没变就复用；旧正文送去计算、期间正文更新，即使旧请求成功也不得把新正文标为已就绪。Fox 可将这个反例用于中文说明或未来的向量索引：替身模型接到原文 A，改成 B 后才返回 A 的结果。验三件事：旧结果不能覆盖 B，人工确认的说明不能被重建覆盖，已发生的费用不能因丢弃结果而漏账。**用户留存的来源原文、人工记录和费用流水不能当作可随时重算的缓存。**

**按钮应表示现在还能做什么，而不只是“任务在跑”。** Starcat 的[批量范围测试][sc-scope]区分“我选中的几项”（固定快照）和“所有未分类项”（开始时再读）；[任务状态测试][sc-task]则区分暂停、待审核、正在写入和已结束，不让旧任务行继续执行动作。Fox [已有批次授权和分步进度](../ARCHITECTURE.md)，适合验证一个反例：用户确认处理 A、B，随后新增 C；即使界面计数已经刷新，本次付费授权也不能顺带处理 C。借状态和操作的对应关系，不必新建任务中心。

**给开发脚本也留下失败样本。** Starcat [在临时目录测构建缓存][sc-build]：工具链不变应复用，变化应失效，非指定目录不得清理。Fox 已有统一验证入口，应把这个思路用在候选报告：故意拿另一提交的报告来验当前包，结果必须拒绝，而不是再添一套构建脚本。脚本通过与安装包可发布是两种结论。

## 三、三个互补的成熟软件，各借一个办法

### Zotero：归属可以有多个，条目不必有多份

Zotero 的[集合模型][z-collections]明确说明，同一条目加入多个集合不会复制条目；[移出集合][z-remove]也不是从库中删除。[重复检测][z-merge]找到候选后由人确认合并，保留各方的集合和标签，冲突字段可以选择值。**这不等于它保留了每一个旧字段或来源 URL。**

对 Fox，值得借的是把“工具身份”“推荐出处”“我把它放在哪”分开。用 CAP-02 的一个小样本验：两篇不同帖子推荐同一个工具，应得 **1 个工具、2 条可回看的出处**；同一仓库的两个不同 `SKILL.md` 路径则仍可分别选择。移出某个视图不能替用户去 GitHub 取消 Star。这样既不会把出处去重掉，也不会为了保留出处而复制工具。

### SQLite：把失败放在指定位置，然后检查留下了什么

SQLite 官方的 [I/O 故障测试][sqlite-io]把第 N 次文件操作设为失败，逐次后移，并区分“只失败一次”和“此后持续失败”；[崩溃测试][sqlite-crash]重新打开数据库，既检查结构是否完整，也检查事务究竟全做了还是全没做。库能打开，并不能证明出处还在或费用只结算了一次。

Fox 已经有一个可直接学习的[迁移反例](../../apps/desktop/src-tauri/src/db/migrations/data_upgrade.rs#L102-L121)：从 039 升级，在登记 041 时注入错误；要求仍停在 039、未留下 `capture_source_links` 表，解除故障后两步均可重做。**本次实跑** `tools/cards/run.sh rust-test data_upgrade_failure_at_041_rolls_back_040`：首次离线构建未找到 ONNX Runtime，测试未启动；指定已缓存的 arm64 库后，**1 项运行、1 项通过**。这里模拟的是 SQL 写入中止，不是真机断电。

再往业务层走一步，可复用[收集投递的幂等契约](../ARCHITECTURE.md)：隔离调用 `POST /v1/capture`（`schemaVersion: 2`），让首次投递提交成功，但让调用方收不到回执；同账号用同一 `idempotencyKey` 和原请求重试，应取回同一个 `sourceId`，只有一份出处；同键换正文应拒绝（409）。数据库事务完整和“用户重试不会产生第二份资料”是两个问题，需要两种断言。

### VS Code：测试结果要说得出测的是哪个安装包

VS Code 1.100.0 的[冒烟测试说明][vscode-smoke]区分源码开发态和用 `--build` 指向打包产物；发布验收明确要求使用与待测发行版本配套的测试。这里借的是**让测试指向交付物**，不是照搬 Electron 或它的发布渠道。

Fox 可直接沿用 [M1 候选复验](../TEST_PLAN.md#m1-check)：把提交、迁移号、平台、包摘要和测试版本记在同一份结果上。浏览器替身验页面行为；隔离的原生测试验 Tauri 权限；目标安装包再验启动、升级及用配套旧快照回退。三层不能互相代签。没有目标包或未测某个平台，就保留“未测”，不要用源码测试补成绿灯。

## 四、怎么把对标变成自己的开发方法

| 放在哪里 | 采纳的最小动作 | 暂不做什么 |
|---|---|---|
| 当前 M1 | 固定撤销与翻页的事件顺序，核对实际写入和完整 ID 序列 | 不顺手重构整个收集箱或缓存系统 |
| 阶段 2 · 收集 | 区分同一工具的多条出处与同仓不同路径 | 不把移出视图变成远端写入 |
| 阶段 3 · 检索与选型 | 先数读取量，再比较关键词与候选方案；硬条件要有可点开的依据 | 不默认启用向量，不因相似度高就勾选 |
| 候选发布时 | 在隔离环境用指定产物和配套测试验升级、恢复 | 不把脚本演练、单平台通过当成发布授权 |

下次看成熟软件，沿用[现有开发流程](../WORKFLOW.md)，只在对应任务里补四句话：**用户在哪一步会受损？上游用哪条测试或说明来保证它？我们已有哪一半？什么反例能让这次改动判失败？** 用同一份合成输入比较改前与改后；若没有解决本地问题、没有可测收益，或必须放宽隐私与额度边界才能成立，就不移植。本文未运行上游测试、未做产品端到端或发布验收；上述反例除明确标注的迁移用例外，均不是本次通过记录。

[sc-release]: https://github.com/starcat-app/Starcat/releases/tag/v1.9.1
[sc-collections]: https://github.com/starcat-app/Starcat/blob/9d4cc2c2f2a47aa4c70cb674edbe8328bc572ff7/CHANGELOG-ZH.md#L149
[sc-citation]: https://github.com/starcat-app/Starcat/blob/9d4cc2c2f2a47aa4c70cb674edbe8328bc572ff7/CHANGELOG-ZH.md#L303
[sc-pages]: https://github.com/starcat-app/Starcat/blob/9d4cc2c2f2a47aa4c70cb674edbe8328bc572ff7/StarcatTests/HomeViewModelPaginationTests.swift#L205-L262
[sc-reads]: https://github.com/starcat-app/Starcat/blob/9d4cc2c2f2a47aa4c70cb674edbe8328bc572ff7/StarcatTests/HomeViewModelPaginationTests.swift#L295-L333
[sc-index]: https://github.com/starcat-app/Starcat/blob/9d4cc2c2f2a47aa4c70cb674edbe8328bc572ff7/StarcatTests/RAGChunkRepositoryTests.swift#L88-L159
[sc-scope]: https://github.com/starcat-app/Starcat/blob/9d4cc2c2f2a47aa4c70cb674edbe8328bc572ff7/StarcatTests/BatchAIRepositoryScopeTests.swift#L15-L57
[sc-task]: https://github.com/starcat-app/Starcat/blob/9d4cc2c2f2a47aa4c70cb674edbe8328bc572ff7/StarcatTests/AppBackgroundTaskTests.swift#L27-L76
[sc-build]: https://github.com/starcat-app/Starcat/blob/9d4cc2c2f2a47aa4c70cb674edbe8328bc572ff7/scripts/tests/test-debug-build-environment.sh#L30-L74
[z-collections]: https://www.zotero.org/support/collections_and_tags#the_zotero_collections_model
[z-remove]: https://www.zotero.org/support/collections_and_tags#removing_items_from_a_collection
[z-merge]: https://www.zotero.org/support/duplicate_detection#merging_duplicates
[sqlite-io]: https://www.sqlite.org/testing.html#i_o_error_testing
[sqlite-crash]: https://www.sqlite.org/testing.html#crash_testing
[vscode-smoke]: https://github.com/microsoft/vscode/blob/19e0f9e681ecb8e5c09d8784acaa601316ca4571/test/smoke/README.md#L11-L39
