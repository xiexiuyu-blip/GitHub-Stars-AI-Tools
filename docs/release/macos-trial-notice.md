# REL-01 / REL-02 · GitHub 发布与 Mac 更新

**分发方式已定，发布工具与应用接线待开发。** 每个可用新版在本项目 GitHub Releases 发布一次。用户只需要[最新版页面](https://github.com/xiexiuyu-blip/GitHub-Stars-AI-Tools/releases/latest)和[安装说明](mac-trial-checklist.md)。任何人都可以从公开仓库下载发布附件。个人使用范围沿用[原许可](../../LICENSE)。

## 维护者每次发版做什么

1. 从验收通过的提交生成一个新版本。统一应用与标签版本，保留应用标识和本机资料位置。以 `v<版本>` 为标签，Mac 包统一命名为 `Fox-Stars-Lab_<版本>_aarch64.dmg`。只做 Apple Silicon。打包工具显式指定目标，成品重命名与检查只用一处规则。
2. 一个打包入口完成干净构建、临时签名、附完整 LICENSE 与两条 Required Notice、生成 DMG、只读挂载比对、检查构建用户路径和私有文件、计算 SHA-256。系统声明与实际依赖对齐，当前内置库要求至少 macOS 14。把支持范围、版本变化和更新方式写入简短中文发布说明。
3. 发版时在 GitHub 创建指向该提交的 Release，先上传 DMG 并核对附件，再公开并标为 Latest。预先上传附件避免用户收到空页面提醒，无需另设审批轮次。公开后从[所有版本](https://github.com/xiexiuyu-blip/GitHub-Stars-AI-Tools/releases)和固定最新版入口核对版本，匿名下载实包比对摘要。提交代码、推送标签或只上传 Actions 构建产物都不会自动完成这一步。参见 [GitHub 发布方法](https://docs.github.com/en/repositories/releasing-projects-on-github/managing-releases-in-a-repository)与[固定下载入口](https://docs.github.com/en/repositories/releasing-projects-on-github/linking-to-releases)。
4. 若打包成功但发布失败，保留原有最新版本，重试同一草稿。已发布的有问题版本停止推荐，恢复可用版本入口，修复后递增版本。涉及资料结构时，不引导旧程序直接打开新库。

目前的 [release.yml](../../.github/workflows/release.yml) 沿用了旧产品文件名、多平台产物与自动更新签名要求。复用 [Mac 打包脚本](../../apps/desktop/scripts/package-dmg.mjs)，将 Mac 单平台发版与旧流程分开。先支持本地一条命令产出安装包和说明，发版可直接使用同一制品。无需自建下载站或维护第二份线上清单。

## 软件如何提醒

**现状**　`2.2.0-fox.1` 本机包没有配置正式来源，旧版不会因 GitHub 新增附件自动获得提醒能力，第一次升级可直接访问固定页面。当前 [source.rs](../../apps/desktop/src-tauri/src/macos_notice/source.rs) 使用编译期固定来源，旧版 [JSON 样例](friends-macos-notice.example.json) 仅作已有格式的离线回归。GitHub Release 响应与样例结构不同，不能只改 URL。

**目标**　发一次 GitHub Release 即可同时提供下载和提醒。

- 应用只读[本仓库的最新正式 Release](https://api.github.com/repos/xiexiuyu-blip/GitHub-Stars-AI-Tools/releases/latest)。用不含个人信息的应用名作为 `User-Agent`，不发送 GitHub 登录令牌、AI 密钥或用户资料。采用[最新发布接口](https://docs.github.com/en/rest/releases/releases#get-the-latest-release)和 [GitHub 请求头要求](https://docs.github.com/en/rest/using-the-rest-api/getting-started-with-the-rest-api#user-agent)。为该接口单独验证响应大小上限，原清单的 16 KiB 限制不能直接套用。
- 仅当发布已公开、非预发布、标签可解析且高于当前版本，且有同版本同架构、上传完成、大小大于零的 DMG 时才提醒。`-fox.10` 应高于 `-fox.9`。草稿、测试版、源码压缩包、错版本、空附件、架构不匹配均不提示。未发布、限流、网络异常分别说明，不把查询失败显示为“已是最新版”。
- 发布说明只显示简短纯文本。顶部提醒及「设置 → 外观与关于 → 应用更新」提供 **去 GitHub 下载新版**。点击后由系统默认浏览器打开固定最新版页面。设置中始终提供手动入口，即使检查失败也可点开。不从更新正文提取链接，无需增加任意 `downloadUrl` 字段。应用自身不下载、执行、替换或重启。
- 复用现有自动检查开关、24 小时间隔、手动检查、稍后、按版本跳过与重叠请求合并。更换来源后仍尊重用户主动关闭的选择，清除不再适用的旧提示。
- 支持常见系统 HTTPS 代理和 TUN/Fake-IP 环境。对固定 GitHub 目标分别验证直连、代理代解析、TUN 解析及断网。保留 HTTPS 证书与主机校验、超时和响应上限，代理本地监听地址与远端目的地分开处理。不把保留网段一律视为公网，也不修改收集器的任意网址访问规则。

## 验收

沿用 [REL-02.1–4](../quality/cases.md#rel-02-试用新版提醒)，补 .5–7 和实际安装包检查。自动化用合成 GitHub 响应、模拟浏览器打开动作和匿名回环测试，不上传测试发布。记录本机实测、其他系统未测范围和真实分享后的反馈。跨机测试有价值，朋友可以直接使用，参与测试自愿。

本机临时签名和 Apple 公证分开表述。未购买 Apple 开发者会员的情况下继续提供 DMG 和[首次打开说明](mac-trial-checklist.md)。系统安全设置由使用者自行决定。
