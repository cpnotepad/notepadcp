# NotepadCP

A native, cross-platform text editor with a familiar menu strip, compact toolbar, document tabs, folding margin and status bar. Written in Rust with [CPUI](https://github.com/DEEIX-AI/cpui) 0.3.0. No WebView, JavaScript runtime or embedded browser.

**0.1.0 is an independent preview, not an official Notepad++ build.** The first distribution targets Windows x64. The current implementation and remaining differences are tracked in [compatibility.md](docs/compatibility.md). Classic and Modern use original artwork.

## Windows 快速上手

- 安装版：运行 `NotepadCP-0.1.0-windows-x64-setup.exe`，安装到当前用户目录，不需管理员权限。安装器不会更改系统文件关联。
- 免安装：解压整个 `NotepadCP-0.1.0-windows-x64.zip` 后启动 `NotepadCP.exe`。两种方式默认都把设置保存在用户目录，不会写进文档目录。预览版未签名，使用前请核对随附的 SHA256SUMS。
- 默认是简体中文，进入「设置 → 首选项」可切换 English、经典或现代主题，调整字号、缩进、自动换行与会话恢复。通过「插件 → 插件管理」开关随附扩展，或安装本地 JSON 清单。
- 编辑：Ctrl+N/O/S 新建、打开、保存；Ctrl+Alt+S 另存为；Ctrl+Shift+S 全部保存；Ctrl+W 关闭；Ctrl+Shift+T 恢复最近关闭的文件。
- 查找：Ctrl+F 查找，Ctrl+H 替换，Ctrl+Shift+F 查找目录，F3 / Shift+F3 查找下一个或上一个，Ctrl+G 跳转至行或行:列，Ctrl+F2 切换书签，F2 / Shift+F2 跳转书签。
- 视图：从「视图」打开工作区、文档列表、函数列表或第二视图；F8 切换视图，F11 全屏，Alt+0 折叠，Alt+Shift+0 展开。完整按键清单见设置菜单。
- 编辑：Ctrl+Space 列出当前语言关键词和文档词语，方向键选择，Tab 或 Enter 接受，Esc 取消。Alt+C 打开列编辑器，可按列插入文字或递增序号。
- 多处编辑：按住 Ctrl 单击添加光标，用 Alt+Shift+方向键或 Ctrl+Shift+单击扩展矩形选区。按 Esc 退出，批量输入可一次撤销。
- 会话：「文件 → 保存会话」保存本地文件路径、编码、语言、书签、固定状态和光标位置，不包含未保存文字。「载入会话」先显示路径预览，再添加标签，不覆盖正在编辑的文档。
- 快捷键：「设置 → 快捷键管理」可查找、修改、解除或恢复常用组合键；基本编辑和窗口级保留键保持固定。
- 编码：打开时优先识别 BOM，再尝试 UTF-8，最后按 Windows-1252 解读。旧文件出现乱码时，先从编码菜单重新按实际编码读取，再另存为。不要直接覆盖原件。

## Desktop usage

Open a text file or drop files and folders into the window. Choose English in 设置 → 首选项 → 语言. To open a file at line 42 without restoring the previous session, run:

```console
NotepadCP --no-session -n42 -- "path/to/example.rs"
```

Settings, recently opened paths, recorded macros, optional recovery snapshots and installed manifests use `%APPDATA%\NotepadCP` on Windows, `~/Library/Application Support/NotepadCP` on macOS, or `$XDG_CONFIG_HOME/NotepadCP` (default `~/.config/NotepadCP`) on Linux. Set `NOTEPADCP_CONFIG_DIR` to an absolute directory to isolate a profile. Drafts are local, unencrypted and limited to 64 MiB of serialized data per snapshot. They are not a substitute for saving. Uninstalling leaves the profile intact.

## Build and verify

Use current stable Rust (edition 2024, minimum 1.89 for this workspace), the target's native linker and desktop system libraries. The CPUI crate is version-pinned and Cargo.lock is committed.

```sh
cargo fmt --all -- --check
cargo test --workspace --locked
cargo build --release --locked --bin NotepadCP
cargo run --locked --bin NotepadCP -- --no-session
```

The test suite drives the real CPUI context and CPU renderer without needing a display. Set `NCP_TEST_OUTPUT` to an absolute output folder to save rendered PNGs. This verifies application-level input handling, not a particular OS window manager or physical IME.

**Windows x64:** install Visual Studio C++ Build Tools, stable Rust MSVC and Unicode NSIS 3. In PowerShell, run `./packaging/windows.ps1` to run the tests, compile, launch against an isolated fixture, check a visible window and clean close, and create a ZIP, an NSIS installer and SHA256SUMS under `dist/`. Without NSIS the script makes only the ZIP. A Windows-only CI job also archives the corresponding source. It does **not** publish a release.

**Cross-build from Linux:** install the Rust `x86_64-pc-windows-gnu` target, MinGW-w64 (including windres), Unicode NSIS 3, Git and Python 3. With a clean commit run `./packaging/windows-cross.sh`. That route verifies the portable payload and creates matching source; it does not run the Windows GUI. Native Linux/macOS jobs test and compile without distributing binaries.

## Extensions and source

The local [plugin API](docs/plugins.md) supports themes, lexical highlighting and explicitly invoked text transformations. Example manifests live in [plugins/](plugins/). Start with the separate [plugin-template](https://github.com/notepadcp/plugin-template) repository and its [API v1 authoring skill](https://github.com/notepadcp/plugin-template/blob/main/.agent/skills/notepadcp-plugin/SKILL.md). Native Notepad++ DLLs are not loaded.

- `src/`: application state, command routing, CPUI menus, editing surface, dialogs, workspace, recovery and offscreen interaction tests.
- `crates/core`: document transactions, encoding, search, movement, undo and disk I/O.
- `crates/plugins`: bounded data-only manifests, lexer and text actions.
- `crates/platform`: isolated native printing and explicitly requested external-program launching.
- `assets/`: original application and toolbar icons. `packaging/`: build scripts and per-user NSIS installer.

## License and acknowledgements

NotepadCP source and original application artwork: [GPL-3.0-only](LICENSE). CPUI is Apache-2.0; see [Apache-2.0.txt](licenses/Apache-2.0.txt), [CPUI-NOTICE](licenses/CPUI-NOTICE) and [third-party notices](licenses/THIRD-PARTY-NOTICES.txt). Redistribute binaries together with a GPL-compliant way for recipients to obtain the exact corresponding source, including the build scripts. Retain dependency notices.

[Notepad++](https://github.com/notepad-plus-plus/notepad-plus-plus) is a separate project and the usability reference. No affiliation, endorsement, reuse of its mascot or binary compatibility is implied. NotepadCP does not use Notepad++ source code, Scintilla, its DLL interface or its branding.
