# NotepadCP 使用指南

[English](USAGE.md) · 简体中文

## 打开与编辑

将 Windows x64 免安装包完整解压，运行 `NotepadCP.exe`。安装版默认装到当前用户目录，不改系统的文件关联。试用包未签名，先核对来源和 SHA-256，再用文件副本试用。

支持打开、拖入文件；拖入文件夹会建立工作区。如果只剩一页未修改、没有路径的空白页，打开第一个文件会替换它，不会吞掉其他标签或未保存内容。点击标签旁的图钉或从右键菜单固定与取消固定。「全部关闭」包含固定标签，若只想保留固定标签请用「关闭所有未固定标签」。工具栏的窗口图钉独立控制窗口置顶。「文件 → 载入会话 / 保存会话」只记录文件路径和编辑状态，导入前可以查看清单。

| 操作 | Windows / Linux 默认键 |
| --- | --- |
| 切换文档 | Ctrl+Tab / Ctrl+Shift+Tab |
| 查找、替换、跳往行列 | Ctrl+F / Ctrl+H / Ctrl+G |
| 查找下一个、上一个 | F3 / Shift+F3 |
| 设置和跳转书签 | Ctrl+F2、F2 / Shift+F2 |
| 列编辑器 | Alt+C（macOS：Control+Option+C） |
| 矩形选择 | Alt+Shift+方向键、Ctrl+Shift+单击 |
| 添加光标 | Ctrl+单击（macOS：Command+单击） |
| 词语补全 | Ctrl+Space |
| 重置编辑字号 | Ctrl+0 |
| 两个视图间切换 | F8 |

「设置 → 快捷键管理」显示当前平台有效的按键，也可修改常用组合键。系统和核心编辑保留键不被插件占用。

## 外观与新文档

「设置 → 首选项」可配置主题、界面语言、标签栏、编辑、字体、边距、新文档、目录、近期文件及备份等。主题可以固定浅色或深色，也可跟随系统，并分别指定两个模式的主题家族。默认使用 13 px 等宽字体；Windows 优先 Consolas。缺少自选字体时回退系统等宽字体，字号和行距可单独设置。

打开旧文本时先识别 BOM，再尝试 UTF-8，最后用 Windows-1252 读取。如果乱码，先在「编码」选择按实际原编码重新读取，再另存为其他编码。

## 插件与数据目录

在「插件 → 插件管理 → 安装 JSON 清单」选择本地文件，审核后安装。Wasm 插件只能在主动发出命令时处理选区；清单字节改变后须重新审核。详情见 [插件 API](plugins.md)、[移植指南](plugin-porting.md)。

首选项、安装的插件及本地草稿位于 Windows 的 `%APPDATA%\NotepadCP`、macOS 的 `~/Library/Application Support/NotepadCP`、Linux 的 `$XDG_CONFIG_HOME/NotepadCP`（默认 `~/.config/NotepadCP`）。设置绝对路径环境变量 `NOTEPADCP_CONFIG_DIR` 可隔离一个试用配置。卸载不删设置。恢复文件未加密，不代替保存。
