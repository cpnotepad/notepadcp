<p align="center">
  <img src="assets/app.png" width="128" height="128" alt="NotepadCP 应用图标">
</p>

<h1 align="center">NotepadCP</h1>

<p align="center">
  <a href="LICENSE"><img src="https://img.shields.io/github/license/cpnotepad/notepadcp?style=flat&label=%E8%AE%B8%E5%8F%AF" alt="许可：MIT"></a>
  <a href="https://github.com/cpnotepad/notepadcp/releases"><img src="https://img.shields.io/github/v/release/cpnotepad/notepadcp?style=flat&display_name=tag&label=%E7%89%88%E6%9C%AC" alt="GitHub 发布版本"></a>
  <a href="https://linux.do/"><img src="https://img.shields.io/badge/Linux_DO-%E7%A4%BE%E5%8C%BA-0a7?style=flat&logo=linux&logoColor=white" alt="LINUX DO 社区"></a>
</p>

<p align="center"><a href="README.md" lang="en">English</a> · 简体中文</p>

一款沿用 Notepad++ 操作习惯的原生文本和代码编辑器。使用 Rust 与 [CPUI](https://github.com/DEEIX-AI/cpui) 开发，不内嵌浏览器。

[使用指南](docs/USAGE.zh-CN.md) · [平台与功能对照](docs/compatibility.md) · [插件模板](https://github.com/cpnotepad/plugin-template) · [插件索引](https://github.com/cpnotepad/plugin-registry)

![NotepadCP 经典浅色主题（中文界面），显示文件树、标签和 Rust 语法高亮](docs/screenshots/editor-classic-light-zh-cn.png)

*经典 · 浅色。本截图由当前版本 NotepadCP 中文界面基于示例工作区实际渲染。*

## 核心功能

- **多文件编辑。** 固定或拖动标签，分屏对照两个文件，也能把同一个文件放在两边。支持多光标、列选择、代码折叠和书签。
- **查找与批量编辑。** 支持正则表达式，可搜索打开的标签或指定文件夹，也能录制宏处理重复操作。
- **接着上次继续。** 默认下次启动时恢复未保存的修改，不写入原文件。
- **按习惯定制。** 经典和现代主题都可选浅色、深色或跟随系统，支持自定义快捷键，在规则编辑器的四个页签中定制语法。Markdown 默认按系统浅深色使用内置预设，也可单独为当前文档覆盖。

- **安全扩展。** 在插件市场浏览经审核的清单；MIME Tools、Converter 和 Text Export Tools 随程序离线提供，JSON Tools 独立安装。SDK 支持审核式快捷键、工具栏/右键贡献、类型化面板、显式文本输入输出、确认式范围编辑和会话元数据授权。详见 [插件能力对照](docs/plugin-capability-matrix.md) 与 [工具覆盖范围](official-plugins/README.md)。

## 现代主题

![NotepadCP 现代深色主题（中文界面），显示同一个示例工作区和 Rust 文件](docs/screenshots/editor-modern-dark-zh-cn.png)

*现代 · 深色。两张中文界面截图都由 NotepadCP 使用同一已核验示例工作区实际渲染。*

## 下载

各平台文件以 [GitHub Releases](https://github.com/cpnotepad/notepadcp/releases)
实际提供的下载为准：Windows x64 安装版和免安装 ZIP、WinPE x64 单 EXE、
macOS Intel 和 Apple Silicon 两种 ZIP，以及 Linux x86-64 AppImage。

### Homebrew（macOS）

通过 [NotepadCP Tap](https://github.com/cpnotepad/homebrew-tap) 安装，自动选择适合
Apple Silicon 或 Intel 的原生安装包：

```sh
brew install --cask cpnotepad/tap/notepadcp
```

使用 `brew upgrade --cask cpnotepad/tap/notepadcp` 升级。Tap 会自动跟随已核验的
GitHub 稳定版发布。目前 macOS 安装包仅 ad-hoc 签名，未经 Apple Developer ID 签名或公证；
Homebrew 不会改变 macOS 的安全保护机制。

## 项目信息

[官网源码](https://github.com/cpnotepad/cpnotepad.github.io) · [打包与构建文档](docs/BUILD.md) · [Windows 更新说明](docs/windows-updates.md)

自有部分采用 [MIT 许可](LICENSE)，[第三方组件](licenses/THIRD-PARTY-NOTICES.txt) 保留原许可。NotepadCP 是独立项目，不加载 Notepad++ 原生 DLL。
