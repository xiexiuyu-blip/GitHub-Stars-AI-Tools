## 改动摘要
<!-- 用一句话描述用户动作、改前和改后结果。标明本次明确排除的内容。 -->

## 需求与验收
<!-- 功能或修复填写 B 编号、路线图任务、验收用例、关联反馈链接及当前范围。纯维护说明目的。 -->
<!-- 合入后核对需求状态与交接记录。面向用户的更新等发布验证后再关闭反馈，使用普通引用。 -->

<!-- 适用时链接现成设计与用例。用户功能分别写 macOS 和 Windows 的结果、差异或未测项。小修只需复现与回归。 -->

## 设计与撤回
<!-- 按 docs/WORKFLOW.md 的五项验收填写。共享规则在哪个模块？哪些入口或契约受影响？下一次修改从哪里入手？ -->
<!-- 替换或下线功能时，说明调用方、后台任务、专属权限和旧数据如何处理。涉及迁移、费用或远端写入时，说明撤回和恢复方式。 -->

## 改动类型
- [ ] 功能新增（Feature）
- [ ] 缺陷修复（Bugfix）
- [ ] 结构重构 / 性能优化（Refactor / Perf）
- [ ] 文档 / 规范完善（Docs）
- [ ] 测试 / 构建脚本（Test / Chore）

## 高危边界与规范自查（若不涉及可保持不勾选并简注）
- [ ] 未改动已合入的 SQLite 迁移（当前至 041）。如新增迁移，已基于最新 `main` 顺序递增并登记于 `migrations.rs`
- [ ] 未新增绕过 `spend_guard` / `jobs` 每日额度闸门的 AI 调用。付费能力具备降级方案
- [ ] 未包含个人本机路径、主机名、内网地址、Token 或 AI API Key
- [ ] 前端界面文案符合 `apps/desktop/DESIGN.md` 与 `docs/rebuild/文案审读.md`，且通过 `old-terms.test.ts`
- [ ] 未移动 `docs/rebuild/spec/`、`docs/quality/embedding-golden.json` 等编译期内嵌路径

## 本地验证清单
- [ ] `tools/cards/run.sh web-build`
- [ ] `tools/cards/run.sh web-test`
- [ ] `tools/cards/run.sh rust-fmt`
- [ ] `tools/cards/run.sh rust-test`
- [ ] `tools/cards/run.sh script-test`
- [ ] `tools/cards/run.sh ui-test`（涉及核心 UI 旅程时勾选）

## 验证结果和接手信息
<!-- 按 docs/TEST_PLAN.md 选范围。文档与治理变更附引用检查及相关脚本测试。可用 tools/cards/run.sh verify all 一次执行。根据逐项实际结果勾选，原始报告含路径时请先脱敏。 -->

| 任务或用例 | 提交和环境 | 改前与预期 | 改后实测及证据 | 通过、失败、阻塞或未测 |
|---|---|---|---|---|
| | | | | |

<!-- 写明功能与异常恢复的实测、对应回归用例和复跑命令。原有失败与本次新增失败分开列。说明还缺什么、谁接手、下一步。高风险复核标明 BLOCKER(P0/P1) 与 BACKLOG(P2)。 -->
