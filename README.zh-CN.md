# NotepadCP

<img src="assets/app.png" width="64" height="64" alt="NotepadCP 应用图标">

[English](README.md) · 简体中文

一款沿用 Notepad++ 操作习惯的原生文本和代码编辑器。使用 Rust 与 [CPUI](https://github.com/DEEIX-AI/cpui) 开发，不内嵌浏览器。

[使用指南](docs/USAGE.zh-CN.md) · [平台与功能对照](docs/compatibility.md) · [插件模板](https://github.com/notepadcp/plugin-template)

![NotepadCP 经典浅色主题，显示文件树、标签和 Rust 语法高亮](docs/screenshots/editor-classic-light.png)

*经典 · 浅色*

## 核心功能

- **多文件编辑。** 固定或拖动标签，分屏对照两个文件，也能把同一个文件放在两边。支持多光标、列选择、代码折叠和书签。
- **查找与批量编辑。** 支持正则表达式，可搜索打开的标签或指定文件夹，也能录制宏处理重复操作。
- **接着上次继续。** 默认下次启动时恢复未保存的修改，不写入原文件。
- **按习惯定制。** 经典和现代主题都可选浅色、深色或跟随系统，支持自定义快捷键和语法高亮。

## 现代主题

![NotepadCP 现代深色主题，显示同一个示例工作区和 Rust 文件](docs/screenshots/editor-modern-dark.png)

*现代 · 深色。两张截图都由 NotepadCP 使用示例文件实际渲染。*

## 项目信息

[官网源码](site/README.md) · [打包与构建文档](docs/BUILD.md) · [Windows 更新说明](docs/windows-updates.md)

自有部分采用 [MIT 许可](LICENSE)，[第三方组件](licenses/THIRD-PARTY-NOTICES.txt) 保留原许可。NotepadCP 是独立项目，不加载 Notepad++ 原生 DLL。
