# NotepadCP

[English](README.md) · 简体中文

参考 Notepad++ 操作习惯的跨平台原生文本编辑器。使用 Rust 和 [CPUI](https://github.com/DEEIX-AI/cpui)，不内嵌浏览器。当前试用版仅提供 Windows x64 安装包与免安装包。

- **经典或现代。** 两套界面各支持浅色和深色，可跟随系统切换，并分别指定使用哪套主题。
- **熟悉的编辑操作。** 标签、分屏、书签、折叠、多光标、列编辑、词语补全、正则搜索和宏录制。
- **接着上次继续。** 文件会话、草稿恢复、快捷键管理和可调整的编辑偏好。
- **插件扩展。** 本地主题、语法高亮、文本命令。明确授权的 WebAssembly 插件只在调用时处理选区，不获得系统权限。
- **签名更新。** Windows x64 可检查已配置的可信源，下载或安装由你确认。

[使用指南](docs/USAGE.zh-CN.md) · [插件模板](https://github.com/notepadcp/plugin-template) · [功能对照](docs/compatibility.md) · [Windows 更新](docs/windows-updates.md) · [构建与验证](docs/BUILD.md)

自有部分采用 [MIT 许可](LICENSE)，[第三方组件](licenses/THIRD-PARTY-NOTICES.txt) 保留原许可。NotepadCP 是独立项目，不加载 Notepad++ 原生 DLL。
