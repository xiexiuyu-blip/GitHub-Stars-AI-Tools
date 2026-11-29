# 自动更新和外部接入验收

## Tauri Updater

当前桌面端更新端点为空，应用内更新开关关闭。结合实际打包输出逐项核对上游遗留的产物名称和路径。 [Tauri 更新配置](../../../apps/desktop/src-tauri/tauri.conf.json) · [发布工作流](../../../.github/workflows/release.yml) · [清单生成脚本](../../../apps/desktop/scripts/normalize-updater-manifest.mjs)

1. 维护者在可信机器生成该项目的签名密钥。私钥和口令存入受控凭据库及发布环境的 `TAURI_SIGNING_PRIVATE_KEY`、`TAURI_SIGNING_PRIVATE_KEY_PASSWORD`。将相应公钥写入应用配置。
2. 逐平台核对实际输出目录、产物名、签名和发布资产。工作流引用带空格的产物路径时使用完整引号。清单中的平台键、版本、URL 和签名应与公开资产匹配。
3. 用候选发布包验证下载、签名校验、网络失败、取消与重启。把成功验证的 `latest.json` 端点接入应用，并验收整理和同步进行时的升级提醒。
4. 以仍在使用 `2.1.1-fox.1` 的测试安装包演练备份和首次覆盖安装。用带自有签名和更新端点的版本验证后续原地更新和恢复。macOS 和 Windows 的真机验收应包含各自的签名与安装提示。 [原地升级与备份](../../rebuild/切库清单.md)

## MCP 只读原型

运行替身契约测试可验证 stdio 握手、只读搜索、字段显示和权限拒绝。脚本把当前 `WorkspaceCard` 的 `readingLabel` 和 `oneLiner` 映射到助手输出的 `readStatus` 和 `oneLinerZh`。 [桥接脚本](../../../tools/mcp/fox-stars-lab-mcp-server.mjs) · [契约测试](../../../tools/mcp/fox-stars-lab-mcp-server.test.mjs)

```sh
node --test tools/mcp/fox-stars-lab-mcp-server.test.mjs
```

桌面端正式接入需增加检索专用令牌。配置项为 `FSL_MCP_API_URL` 和 `FSL_MCP_READ_TOKEN`，只读服务通过健康接口声明 `searchScope: "search:read"`。桥接器只向用户指定的本机地址发出读取请求。原型的本地验收使用替身服务和夹具凭据。

## 浏览器剪藏

在 Chromium 浏览器的扩展管理页加载 `tools/web-clipper`。打开网页并选择一段文字，点击扩展后核对预览中的链接、标题和选段。点击「复制链接和摘录」，再粘贴到 Fox Stars Lab 的「收集」页预览并确认。可再试一次无选段的网页，验证仍能复制链接。 [扩展源码](../../../tools/web-clipper/)

当前交付由用户通过剪贴板确认内容。后续自动投递方案需使用独立的收件权限并保留本机接口的来源校验。收件后的 Star、出处和稍后读按产品流程继续处理。 [收件开发计划](https://github.com/xiexiuyu-blip/GitHub-Stars-AI-Tools/blob/c44598fe082e8a9a143a2b037ab2fec8e405785c/docs/plans/capture-to-use.md)
