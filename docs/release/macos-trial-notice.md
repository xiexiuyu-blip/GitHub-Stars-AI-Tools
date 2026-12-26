# REL-01 / REL-02 · GitHub 发布与 Mac 更新

**双端正式版 [v2.3.0](https://github.com/xiexiuyu-blip/GitHub-Stars-AI-Tools/releases/tag/v2.3.0)**　附件为 Apple 芯片 DMG、Windows x64 EXE 和 `SHA256SUMS`。沿用[原许可](../../LICENSE)。

## v2.3.0 候选核对

- 先核对 Apple 芯片 DMG 和 Windows x64 NSIS 的源码、版本、身份、离线校验结果及 SHA-256。分别验证从 v2.2.2 识别正确附件、同版不再提醒。安装仍由用户决定。
- 旧库 043 升至 046 前先做整库备份。Mac 用 ⌘Q 退出，Windows 先关闭应用。回退必须使用旧程序配对应的旧库，保留升级后的新增内容和费用记录。
- 发布前保留两端现有下载入口。获得授权后才发布，核对 Latest、两个包及校验文件的匿名下载，再更新首页与两端安装指南。正式包的系统桌面体验和实际更新网络另记结果。

## v2.2.1 发布说明

- 修复设置分类跳转、资料库详情返回，以及窄窗滚动后的操作反馈。抽屉内提示条上的「撤销」按钮不再被遮住。
- 在更新面板打开下载页失败后，重试成功即清除旧错误；不支持的平台不再误报「未配置」。针对国内网络，回归检查匿名发布接口、ETag 缓存及接口受限时的网页和附件跳转回退。
- 仍支持 Apple Silicon、macOS 14 起，使用 Ad-hoc 临时签名，未经 Apple 公证。从 [GitHub Releases](https://github.com/xiexiuyu-blip/GitHub-Stars-AI-Tools/releases) 下载 `Fox-Stars-Lab_2.2.1_aarch64.dmg`，退出应用后手动覆盖。应用只提示，不自动安装。详见[安装说明](mac-trial-checklist.md)。

### 下次发布页写什么

第一段列支持的系统、架构和直接下载的附件名，附校验文件。接着写用户能看到的变化、手动升级步骤和已知限制。测试构建不放正式下载区。只更新一个平台时给另一个平台保留上次可用版本的链接。最后核对[首页](../../README.md)、安装说明和[公开计划](../ROADMAP.md#public-roadmap)是否一致。

## 上一正式版 v2.2.0

支持 Apple Silicon 和 macOS 14 起的系统，采用临时签名。新增免登录本机收集、推荐出处和按需收藏。改进窄窗交接、自动整理状态与同步读取。更新提醒仅带你到对应发布页，关闭浮层保留自动检查偏好。仅供个人非商业使用。

升级前先备份。回退前停用写入和队列，保全新版整库与新增记录，恢复旧包及其配套旧库，再核对笔记、出处、费用和队列。没有配套备份时不要用旧程序打开新库。

## 维护者每次发版做什么

1. 从验收通过的提交生成一个新版本。首发公开正式版统一采用 `2.2.0`（高于本机过渡候选 `2.2.0-fox.1`，不再对外使用 `-fox.N` 后缀），后续按 `2.2.1`、`2.2.2` 递增。统一应用与标签版本，保留应用标识和本机资料位置。以 `v<版本>` 为标签，Mac 包统一命名为 `Fox-Stars-Lab_<版本>_aarch64.dmg`。只做 Apple Silicon。打包工具显式指定目标，成品重命名与检查只用一处规则。
2. 一个打包入口完成干净构建、将 `tauri.conf.json` 的 `createUpdaterArtifacts` 设为 `false`（桌面端同步收口为单一 `TrialNotice` 更新提示，不再双轨并挂旧自动安装弹窗）、临时签名、附完整 LICENSE 与两条 Required Notice、生成 DMG、只读挂载比对、检查构建用户路径和私有文件、计算 SHA-256。系统声明与实际依赖对齐，当前内置库要求至少 macOS 14。把支持范围、版本变化和更新方式写入简短中文发布说明。
3. **真机覆盖升级。** 旧、新临时签名包使用相同的隔离测试身份和路径，确认两份应用的 `CDHash` 不同。旧包用专用测试项写入模拟 GitHub 令牌与 AI 密钥，换包后重开分别读取。记录直接成功、系统弹窗或读取失败的实际情况。拒绝时由 `auth.rs` 和前端引导放行或重新填写一次，重开核对资料与授权恢复。若系统未弹窗，另用模拟拒绝验证恢复文案，记录为模拟。不得读取真实凭据或改动在用资料。
4. 获发布授权后创建指向验收提交的 Release 草稿，上传同一制品并核对文件名和摘要。Mac 首发公开并设为 Latest，再匿名下载核对。后续单端补丁可以独立发布，按该版本标签页核对附件，无需等待另一平台出包。保留 Mac 首次下载入口，Windows 独发时可不改 Latest。见 [GitHub 发布方法](https://docs.github.com/en/repositories/releasing-projects-on-github/managing-releases-in-a-repository)与[固定入口](https://docs.github.com/en/repositories/releasing-projects-on-github/linking-to-releases)。
5. 若打包成功但发布失败，保留原有最新版本，重试同一草稿。已发布的有问题版本停止推荐，恢复可用版本入口，修复后递增版本。涉及资料结构时，不引导旧程序直接打开新库。

从干净候选根目录运行 `python3 -B tools/cards/mac_trial.py --candidate`。正式标识为 `com.foxwork.fox-stars-lab`。完整性检查通过后，`target/verification/candidate-mac-*/` 中才会写入候选 DMG、SHA256SUMS、文件清单与检查记录。使用 `python3 -B tools/cards/mac_trial.py` 仅构建 `.verify` 身份、带 `VERIFY` 文件名的隔离包。两个模式共享[构建和挂载检查](../../tools/cards/mac_trial.py)，均不发布。[release.yml](../../.github/workflows/release.yml) 只校验配置。

**待真机确认**　首次打开与系统提示、访达启动的真实代理、跨签名钥匙串读取和拒绝后重填、升级后重开两次。每次发布后分别记录匿名下载、摘要核对和旧版应用内提醒实测。测试进程的断网与临时库演练单列。

## 软件如何提醒

**现状**　`2.2.0-fox.1` 本机包没有配置正式来源，旧版不会因 GitHub 新增附件自动获得提醒能力，第一次升级可直接访问固定页面。新包使用 [固定 GitHub 来源](../../apps/desktop/src-tauri/src/macos_notice/github.rs)，旧版 [JSON 样例](friends-macos-notice.example.json) 仅作已有格式的离线回归。GitHub Release 响应与样例结构不同，不能只改 URL。

[双端分页样本](../TEST_PLAN.md#release-pages)记录 v2.2.2 双端的更新行为，Mac v2.2.1 只读首批结果。核对安装版时按标签区分。

### O-02　按系统和架构选发布包

- 正常检查先发一次匿名请求，查[本仓库发布列表](https://api.github.com/repos/xiexiuyu-blip/GitHub-Stars-AI-Tools/releases?per_page=5)。[GitHub 列表接口](https://docs.github.com/en/rest/releases/releases#list-releases)的 `per_page=5` 限定每页数量。页面返回顺序不作为版本顺序。使用不含个人信息的 `User-Agent`，限制响应大小和总耗时，旧清单的 16 KiB 上限需按列表样本验证。
- 解析一处实现。先排除草稿、预发布和无效标签，去掉单个前导 `v` 比较版本，保留原标签用于构造地址。验证 `2.2.0 > 2.2.0-fox.1`、`-fox.10 > -fox.9`。按 `(os, arch)` 生成同版本的预期文件名，`macos/aarch64` 只匹配 `Fox-Stars-Lab_<版本>_aarch64.dmg`，`windows/x86_64` 只匹配 `Fox-Stars-Lab_<版本>_x64-setup.exe`。Windows 候选包作为 Actions 验收产物，不创建正式 Release。
- 从本页包含已上传、非空、名称和版本完全匹配附件的正式发布中取最高版本。只有高于本机才提示。首页满 5 条且没有本平台附件时，只用本地构造的 API 地址翻页（最多四页）；首页 304 不会冻结后页结果。到时间、字节或页数上限不宣称已查完。确认近期无本平台包时，可打开[全部发布](https://github.com/xiexiuyu-blip/GitHub-Stars-AI-Tools/releases)，不能误报最新版或引导下载其他系统的包。
- 提醒与设置页只从已校验标签拼出本仓库 `/releases/tag/<原标签>`，由浏览器打开。设置中始终保留手动入口。发布说明只用简短纯文本，忽略正文链接和任意 `downloadUrl`。应用不下载完整安装包、不执行安装或重启。
- 保留自动检查开关、24 小时间隔、手动检查、稍后、按版本跳过与重叠请求合并。更换来源后尊重用户已关闭的选择，清除不适用的旧提示。

<a id="network"></a>

### B013　国内网络与共享出口

1. **先选路，再解析（M-02）。** 从访达双击 GUI，进程中没有终端的 `HTTPS_PROXY` 也须按 macOS 系统设置选路。优先复用依赖已有的系统代理支持，必要时读取 SystemConfiguration。对 API、网页、附件和每次跳转分别按目标 URL 选路。系统 HTTPS 代理生效时，交给代理 `CONNECT 目标域名:443` 并由代理解析目标。不得先对目标运行 `lookup_host`、`resolve_to_addrs` 或要求本地 DNS 成功。显式系统代理本身可以是本机服务，不把它当成内容目标。
2. **直连与 TUN。** 更新客户端移除 `.no_proxy()`。仅在未选中代理的直连或 TUN 路径解析目标。只对固定 GitHub 更新目标兼容 `198.18.0.0/15` Fake-IP，始终保留 HTTPS、主机名校验及回环和内网目标限制。通用网页收集器继续逐跳校验公网地址。
3. **条件请求。** 按来源、查询参数和平台持久化成功响应的 `ETag` 与已核验结果。重启后用 `If-None-Match` 查询，304 只复用匹配的有效缓存并按当前版本重新比较。缓存损坏时无条件重取一次。失败不覆盖有效缓存，网页结果不得沿用 API 的 ETag。[匿名额度](https://docs.github.com/en/rest/using-the-rest-api/rate-limits-for-the-rest-api#primary-rate-limit-for-unauthenticated-users)由出口共享，[304 免扣主额度](https://docs.github.com/en/rest/using-the-rest-api/best-practices-for-using-the-rest-api#use-conditional-requests)只对正确认证请求有明确保证。始终匿名，不借用用户令牌。
4. **网页回退。** 遇到 API 403、429 或不可达，直接访问[本仓库最新正式发布页](https://github.com/xiexiuyu-blip/GitHub-Stars-AI-Tools/releases/latest)，不轮询其他 API。读取 `302 Location`，只接受 `https://github.com/xiexiuyu-blip/GitHub-Stars-AI-Tools/releases/tag/<标签>`。用同一版本与平台规则构造本仓库 `releases/download/<原标签>/<预期文件名>`。另核对本仓库公开发布列表里的正式版本标记及本平台附件，Latest 没有本机包时仍有机会找到上一可用版本。无法确认时不提示下载，绝不把另一端的包当成本机更新。
5. **附件跳转（M-03）。** 匿名 `HEAD` 探测，必要时用 `Range: bytes=0-0`。支持直接响应和跨域 302。保留手动逐跳校验，只有附件探测可从固定下载地址跳到 `objects.githubusercontent.com` 或 `release-assets.githubusercontent.com`，精确匹配 HTTPS 443，禁止通配子域、用户信息及越界跳转。限制跳数、读取量和总耗时。不携带登录凭据，不记录带签名的临时地址，不把它交给浏览器。
6. **非空证据。** 仅接受最终成功的附件响应。HEAD 显示正长度，或 206 的 `Content-Range` 表示首字节且总量为正。跳转本身、HTML 错误页、空包、无效范围都不能触发提醒。两路都不可用时提示“暂时无法检查更新”，仍可手动进入发布页。



## 验收

沿用 [REL-02.1–7](../quality/cases.md#rel-02-试用新版提醒)，按[验收矩阵](../TEST_PLAN.md#update-network)分开记录自动化替身、真机网络和正式发布后的匿名下载结果。模拟浏览器打开动作，不上传测试发布。朋友可直接使用，反馈自愿。

本机临时签名和 Apple 公证分开表述。未购买 Apple 开发者会员的情况下继续提供 DMG 和[首次打开说明](mac-trial-checklist.md)。系统安全设置由使用者自行决定。
