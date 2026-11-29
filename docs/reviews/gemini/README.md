# Gemini 审核交付与本地验收

复核基线为 `main@917d13e`。本批包括桌面应用和研发脚本修复、两个接入原型、一份评测候选和三份评审文档。日常开发与运行继续使用仓库的隔离流程。 [开发者上手指南](../../HANDOFF.md)

| 原始交付 | 本分支的内容 |
| --- | --- |
| `fix-tools-cards-portable-paths.patch` | 已验证的工具卡分支，含工作树路径、临时目录回退、脚本测试和 CI 路径检查。 [工具卡](../../../tools/cards/) |
| `fix-repo-hygiene-and-csp.patch` | 包主页、构建依赖分类和本机字体策略，包含相应锁文件。 [桌面包](../../../apps/desktop/package.json) · [锁文件](../../../pnpm-lock.yaml) · [Tauri 策略](../../../apps/desktop/src-tauri/tauri.conf.json) |
| `fix-rust-ai-spend-guard-and-http-safety.patch` | 复核版代码覆盖远程向量生成、请求重定向及 JSON 和 SSE 的响应读取。 [AI 请求](../../../apps/desktop/src-tauri/src/ai.rs) · [预算与记账](../../../apps/desktop/src-tauri/src/spend_guard.rs) |
| `fox-stars-lab-mcp-server.mjs` | 只读检索桥接原型，含字段映射和检索权限测试。 [MCP 脚本](../../../tools/mcp/fox-stars-lab-mcp-server.mjs) |
| `fox-stars-lab-web-clipper.zip` | 可加载的浏览器扩展源码，通过剪贴板把链接、标题和选中文字带入现有「收集」页。 [剪藏原型](../../../tools/web-clipper/) |
| `embedding-golden-v3-candidate.json` | 30 篇资料和 64 条查询，保留原有 40 条查询。现行 v2 评测路径继续由已有测试读取。 [v3 候选](../../quality/embedding-golden-v3-candidate.json) · [v2 基线](../../quality/embedding-golden.json) |
| 架构与 v2.2 设计 | 模块拆分、飞书离线收件、OCR、向量检索和双机快照的实施顺序。 [架构和阶段计划](architecture-and-v2.2.md) |
| GitHub Issue 模板 | 七条审查事项的状态与验收口径。 [审查事项](issue-triage.md) |
| 更新与接入指南 | 签名发布核对、MCP 替身测试和浏览器扩展的本地试用。 [更新与接入](updater-and-integration.md) |

## 桌面端验收

在仓库根目录使用锁文件安装后运行现有门禁。界面验收使用隔离夹具。 [界面验收依赖](../../../tools/dev-ui/README.md)

```sh
pnpm install --frozen-lockfile
./tools/cards/run.sh script-test
./tools/cards/run.sh web-build
./tools/cards/run.sh web-test
./tools/cards/run.sh ui-test
./tools/cards/run.sh rust-fmt
./tools/cards/run.sh rust-test
node --test tools/mcp/fox-stars-lab-mcp-server.test.mjs
node --test apps/desktop/scripts/normalize-updater-manifest.test.mjs
```

需要在应用里手动核对设置时，用隔离开发版观察远程向量连接检查、重建索引和语义检索的额度提示。零额度和暂停应阻止远程请求。本机模型走本地加载与计算路径。用替身服务验证向量用量、模型列表、卡片生成及流式响应。 [隔离启动](../../HANDOFF.md#2-日常开发启动安全隔离)
