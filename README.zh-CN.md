# NotepadCP

[English](README.md) · 简体中文

一款沿用 Notepad++ 操作习惯的原生文本和代码编辑器。使用 Rust 与 [CPUI](https://github.com/DEEIX-AI/cpui) 开发，不内嵌浏览器。

[使用指南](docs/USAGE.zh-CN.md) · [平台与功能对照](docs/compatibility.md) · [插件模板](https://github.com/notepadcp/plugin-template)

![NotepadCP 现代深色主题，显示文件树、三个标签以及 Rust 语法高亮](docs/screenshots/editor-modern-dark.png)

## 核心功能

- **多文件编辑。** 固定或拖动标签，分屏对照两个文件，也能把同一个文件放在两边。支持多光标、列选择、代码折叠和书签。
- **查找与批量编辑。** 支持正则表达式，可搜索当前文档、所有打开的标签或指定文件夹，也能录制宏处理重复操作。
- **接着上次继续。** 恢复文件会话和未保存草稿。经典与现代界面都有浅色、深色，可跟随系统切换。
- **按习惯定制。** 自定义快捷键、主题和语法高亮，也可以通过本地插件扩展文本处理功能。

## 界面截图

以下画面由 NotepadCP 直接渲染，使用的是示例文件。

### 分屏编辑

![NotepadCP 的两个编辑区域并排显示](docs/screenshots/split-editor.png)

### 首选项

![NotepadCP 首选项，左侧是分类导航，右侧是分组设置](docs/screenshots/preferences.png)

## 项目信息

[打包与构建文档](docs/BUILD.md) · [Windows 更新说明](docs/windows-updates.md)

自有部分采用 [MIT 许可](LICENSE)，[第三方组件](licenses/THIRD-PARTY-NOTICES.txt) 保留原许可。NotepadCP 是独立项目，不加载 Notepad++ 原生 DLL。
