<p align="center">
  <img src="docs/images/icon.png" width="96" height="96" alt="">
</p>
<h1 align="center">层镜</h1>
<p align="center">看清 AI 编程工具会用哪份配置，把反复提醒的话变成规则。</p>
<p align="center"><a href="README.md">English</a> · 简体中文</p>
<p align="center">
  <a href="docs/install.zh-CN.md"><img alt="macOS 26+" src="https://img.shields.io/badge/macOS-26%2B-24292f"></a>
  <a href="LICENSE"><img alt="GPL-3.0" src="https://img.shields.io/badge/license-GPL--3.0-blue"></a>
  <a href="https://github.com/Astrix74/layerglass/actions/workflows/ci.yml"><img alt="CI" src="https://github.com/Astrix74/layerglass/actions/workflows/ci.yml/badge.svg"></a>
</p>

<p>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/configuration-zh-dark.webp">
    <img src="docs/images/configuration-zh-light.webp" alt="OpenCode 的 Skills 列表中，一份技能标为“已被覆盖”。右侧的“被谁覆盖”指向优先级更高的文件。">
  </picture>
</p>

Claude Code、Codex 和 OpenCode 各有一套配置文件和读取顺序，个人设置和项目设置还会互相覆盖。层镜是一款 Mac 应用，它把七款工具的规则、技能、MCP 服务器和钩子放进同一个窗口，写明每一项来自哪个文件、预计会不会生效。

如果你总得提醒工具同一件事，比如“这个项目用 pnpm”，可以请它回看会话，起草一条规则。你确认以后，它才会修改文件。

[支持的工具](#支持的工具) · [安装](#安装) · [隐私](#隐私) · [使用指南](docs/guide.zh-CN.md)

## 功能

### 查看配置

- **查看原文。** 从设置或技能跳到定义它的文件，看哪一份覆盖了它。
- **查找共用的文件。** 按 ⌘K 搜索配置，在“共享关系”里看改一处可能影响哪些工具。
- **找出失效的配置。** “健康检查”会指出写错的值、断开的链接和找不到的脚本。
- **回看会话。** 在“改进”里对照工具记下的规则，看它实际改了哪些文件、跑了哪些命令。

<p>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/session-zh-dark.webp">
    <img src="docs/images/session-zh-light.webp" alt="会话时间线按发言分组，展开后能看到工具编辑的文件、运行的命令和执行结果。">
  </picture>
</p>

### 改进规则

- **找出反复提醒的事。** 请原工具审查选中的会话，点开建议就能看到你的原话。
- **修改草稿。** 自己编辑或请工具重写，有多种改法时可以选项目或全局。
- **核对改动。** 采纳后逐个文件看差异，有备份且能安全恢复的改动可以撤销。
- **定时审查。** 按天或按周审查，每次从上次检查到的地方继续。

<p>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/suggestion-zh-dark.webp">
    <img src="docs/images/suggestion-zh-light.webp" alt="建议卡片依次显示原因、两段会话里的原话和要在 CLAUDE.md 里加的一行，底部是“拒绝”和“采纳”。右栏里有人请 Claude Code 把 npx 也写进去，Claude Code 回复了第 2 稿。">
  </picture>
</p>

## 支持的工具

无论用哪款工具，你都可以查看配置、回看会话，再根据审查建议修改规则。点工具名查看配置文件的读取顺序和已知限制。

| 工具 | 核对配置规则的版本 | 审查和修改 |
| --- | --- | --- |
| [Claude Code](docs/tools/claude-code.md) | 2.1.358 | 用模拟服务测过，真实账号待验 |
| [Codex](docs/tools/codex.md) | 0.180.0 | 用真实账号测过 |
| [Kimi Code](docs/tools/kimi.md) | 2.11.0 | 用真实账号测过 |
| [OpenCode](docs/tools/opencode.md) | 2.6.7 | 用真实账号测过 |
| [ZCode](docs/tools/zcode.md) | 4.2.1 | 用真实账号测过 |
| [OpenClaw](docs/tools/openclaw.md) | 2026.12.21 | 用模拟服务测过，真实账号待验 |
| [Antigravity CLI](docs/tools/antigravity.md) | 1.6.4 | 用模拟服务测过，真实账号待验 |

层镜根据本机文件推算结果。启动参数、环境变量和授权可能让某次会话有所不同。

## 安装

支持 macOS 26 及以上版本，适用于 Apple 芯片和 Intel Mac。

> [!NOTE]
> 首个下载包尚未发布，目前请[从源码构建](CONTRIBUTING.md#first-build)。发布后可按以下步骤安装。

1. 从 [GitHub 最新发布页](https://github.com/Astrix74/layerglass/releases/latest)下载 `Layerglass.zip`。
2. [核对 SHA-256](docs/install.zh-CN.md#核对校验值)。来源不明或校验值不符就停止安装。
3. 解压，把“层镜”拖进“应用程序”，从那里打开。
4. 层镜未经 Apple 公证。如果系统提示无法验证，请按[首次打开说明](docs/install.zh-CN.md#第一次打开)操作。

## 隐私

- 浏览配置和会话时，层镜只读原文件，不联网，也不启动编程工具。
- 审查、在建议里发消息、请工具起草和采纳建议都会启动工具。
- 工具可能使用你的额度，把会话摘录、路径和规则发给模型服务商，其中可能涉及其他项目。
- 采纳后，层镜先在本机备份列出的文件，有一份备份失败就停止修改。
- 层镜会先遮住识别出的凭据，再把建议保存在本机，但文件备份可能含有明文密钥。

## 文档

[安全说明](SECURITY.md)（英文）列出工具的权限和备份范围。更多内容见[文档目录](docs/README.md)（英文）。

## 参与贡献

欢迎[报告问题、指出规则偏差或提建议](https://github.com/Astrix74/layerglass/issues/new/choose)。安全问题请[私下报告](SECURITY.md#reporting-a-vulnerability)。参与开发请看[贡献指南](CONTRIBUTING.md)（英文）。

## 许可证

层镜采用 [GPL-3.0-only](LICENSE) 许可证。本项目独立开发，与所支持工具的厂商没有隶属关系，也未获其背书。产品名称归各自所有者所有。
