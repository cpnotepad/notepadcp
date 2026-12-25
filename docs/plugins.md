# Plugin marketplace and local plugins

[简体中文](#中文)

A plugin is one local UTF-8 JSON manifest. It may combine light/dark palettes,
lexical definitions, fixed text actions and import-free WebAssembly commands.
There is no Notepad++ DLL ABI or automatic plugin installation/update. The reviewed [marketplace](plugin-marketplace.md) downloads versioned JSON for explicit review.

- **Core Themes:** protected Classic and Modern families, each with light and dark variants.
- **NotepadCP Themes:** Solarized in both appearances.
- **NotepadCP Syntax:** built-in rules for 21 languages.
- **NotepadCP Text Tools:** fixed selection transforms and snippets.
- **MIME Tools, Text Converter and Text Export Tools:** encoding, conversion and rich export. These three also ship embedded and need no marketplace connection.
- **JSON Tools** is separate and removable; opening a test build does not install it.

These built-ins are embedded. Byte-identical copies in the distribution are
reference files, not additional installed plugins.

[Notepad++ capability comparison and known gaps](plugin-capability-matrix.md) · [Four tool suites](../official-plugins/README.md)

## Install and manage

Open **Plugins → Plugins Admin → Install JSON manifest** and review its
capabilities. A package containing Wasm, document context, document search, docked panels or text-file export stays inactive until approval of the exact BLAKE3 digest, including its data contributions. **Revoke permissions and disable** stops it immediately, clears stored approval and leaves its files and the user’s documents alone. Copying a file into
the profile does not grant approval. Changes to any byte require review.
Only explicit command invocation supplies the declared active input to Wasm.
It has no access to other documents, system APIs, files, network, processes or
background callbacks.

The Plugins Admin tabs list Available, Installed (with compatible update hints),
and Incompatible packages, with search and a detail pane. Enable, disable or
uninstall installed packages; marketplace updates require exact-byte review and
atomically replace the checked older manifest. A local manifest with the same installed non-built-in ID opens a new review showing previous/new version, source, digest and permission changes. Identical bytes are reported as already installed. Downgrade or a same-version replacement is separately labeled and requires explicit confirmation. The existing file remains intact on cancel, failed or stale review. The manager displays installation results inline. The verified publisher symbol uses only the
exact bundled/reviewed artifact identity or the reviewed registry digest, not
self-declared author text. A local copy of the exact JSON Tools package pinned
in this build receives the same symbol offline, but remains removable.
During pre-release development, earlier preview manifest formats are not
supported. Rebuild using the [current template](https://github.com/cpnotepad/plugin-template).
The editor leaves existing manifests and documents untouched.

## Personal language rules

For a personal syntax rule, use **Language → User Defined Language → Manage
User Defined Languages…**. These definitions reuse the local lexical engine
but do not install a plugin or run code. They live in `user-languages.json`
under the profile, separately from `plugins/`. Use a JSON plugin manifest
when distributing a syntax rule to other NotepadCP users.

## Manifest format

Required: `format: "notepadcp-plugin"`, `id`, `name`, `version`, and
`permissions`. `version` is the individual plugin's label, not an API selector.
Declare at least one nonempty contribution and match its capability exactly
without duplicates. Names and versions are nonempty strings of at most 100
UTF-8 bytes and have no control characters. IDs follow
`[a-z][a-z0-9._-]{0,63}` and are unique by category across plugins.

| Contribution | Permission | Max per plugin |
|---|---|---:|
| `themes` | `themes` | 32 |
| `languages` | `syntax` | 64 |
| `commands` | `commands` | 32 |
| Optional [lifecycle categories](plugin-events.md) | `events` | 6 |
| [Docked panels](plugin-panels.md) | `panels` | 2 panels, 6 own command buttons each |
| [Pick one text input](plugin-file-import.md) | `file_import` | User-selected local UTF-8 TXT (≤256 KiB), no path for the plugin and no save/write; status/new tab |
| [Typed settings](plugin-settings.md) | `plugin_settings` | Eight booleans/enums/bounded integers; native per-plugin configuration |
| [Panel field snapshots](plugin-panels.md) | `panel_state` | Host-owned typed controls, explicit same-panel buttons, status/new unsaved tab only |
| [Reviewed range edits](plugin-document-edit.md) | `document_edit` | Literal or Wasm-produced UTF-8 byte-range plan; explicit foreground preview and one Undo after Apply |
| [Preview replacements](plugin-document-replace.md) | `document_replace` | Explicit before/after preview, then Apply; fresh source and approval required, one undo operation |
| [Find or select matches](plugin-document-search.md) | `document_search` | One foreground bounded scan, up to 2,048 matches; no file access or document edits |
| [Write clipboard text](plugin-clipboard-write.md) | `clipboard_write` | A selection-only transform previews the output. Only a separate confirmation submits text to the system clipboard; never reads clipboard contents. |
| [Create-only text file export](plugin-file-export.md) | `file_export` | Selected text → one new, explicitly chosen local TXT; no overwrite, wider context, or guest filesystem access |
| [Scoped active-document inputs](plugin-document-context.md) | `document_context` | 256 KiB input, status/new tab output only |

**Themes.** Each theme has `id`, `name`, `light` and `dark`. Both palettes require
`background`, `foreground`, `selection`, `gutter_background`, `gutter_foreground`,
`caret`, `keyword`, `comment`, `string`, `number`, `markup` and `accent`.
Use decimal RGB integers from 0 to 16777215. Set the corresponding light
and dark backgrounds and check contrast with the selection and margins.

**Syntax.** A language needs `id` and 1–64 lowercase extensions without dots.
Optional keys: `keywords`, `case_insensitive` (ASCII folding), `line_comments`,
`block_comments` pairs, `quotes`, `markup` and `markdown`. Only simple lexical
rules are supported, not regexes, nested comments or language injection.
Extension conflicts use lexicographic plugin ID; manual selection is available.
Ranges are sorted, nonoverlapping UTF-8 byte ranges.

**Commands.** Each has a unique `id`, display `name` and an `action`. Fixed actions:

- `wrap`: literal `before` and `after`, up to 16 KiB combined.
- `insert_snippet`: literal `text` up to 16 KiB, inserted at the caret when there is no selection.
- `uppercase`, `lowercase`, `title_case`: Unicode text case transformations.
- `number_lines`: optional `start` (0–999999, default 1).
- `sort_lines`: lexical sorting with optional `descending` (default false).
- `dedupe_lines`: retain the first occurrence of each identical line.
- `json_pretty`, `json_compact`, `json_sort_keys`: preserve duplicates, string escapes and number spellings; sort stably by decoded object keys when requested. With one selection, process only that fragment. With just a caret, process the whole current document. Empty or malformed input is not changed. JSON operations preserve the document encoding, BOM, and line-ending convention; Normal in-place Wasm and snippet commands do not gain this fallback. The existing explicit export-to-new-tab action reads the current document when no text is selected, as explained in the install review.

Optional `context_menu: "editor"` adds a command under the editor's **Plugin actions** context submenu. Use `"selection"` to offer it only when the active pane has a selection; omit it to keep the command in the main Plugins menu only. This is a presentation hint, not a permission or a change to input: the same reviewed command runs through the normal dispatcher. The host preserves its own context actions and read-only restrictions. At most four context commands per package and twelve visible in the context submenu, with all commands available in the main menu. See the [runnable selection example](../crates/plugin-sdk/examples/context-selection.json).

Optional `default_shortcut` (for example `Ctrl+Alt+Shift+P`) suggests an editor-local key for a stable command ID. The host can reject reserved, conflicting or unsafe chords. Settings → Shortcut Mapper → Plugins lets the user override, clear, or restore the package default. Old manifests without this field remain unbound until the user assigns a key.

### Optional toolbar button

A command can opt in to the plugin portion of the editor toolbar by providing
a `toolbar` field. It remains an ordinary command with the same ID, permissions,
review state and edit/undo behavior; toolbar registration does not grant host
capabilities. For example:

```json
{
  "id": "example-tools.uppercase",
  "name": "Uppercase",
  "action": { "op": "uppercase" },
  "toolbar": {
    "label": "Uppercase",
    "light": ["0000", "0180", "0240", "0420", "0810", "1010", "1FF8", "2004",
              "2004", "4002", "4002", "0000", "0000", "0000", "0000", "0000"]
  }
}
```

- The command ID must begin with its manifest's exact ID followed by a dot and a
  nonempty suffix. Existing commands without a toolbar field are unchanged.
- A manifest can declare at most four toolbar buttons. Each appearance mask is
  exactly sixteen rows of one to four hexadecimal digits, leftmost pixel = bit
  15, top row first. A mask cannot be completely blank. The host supplies the
  icon color; either `light` or `dark` may be omitted and will reuse the other.
- Optional `label` defaults to the command name. Both explicit and fallback
  labels are limited to 100 UTF-8 bytes / 64 Unicode code points and must not
  contain control or invisible direction-formatting characters.
- No SVG, URLs, scripts, paths, image loaders or separate toolbar permissions.
  Unknown/duplicate fields and malformed graphics are rejected at manifest
  validation. The toolbar API exposes only enabled, approved commands.
- The host reserves its fixed toolbar actions and controls layout/overflow.
  Buttons never overwrite host actions or run automatically. A Wasm package's
  exact-byte review includes its toolbar labels and bitmap rows, so changing
  graphics changes its fingerprint just like changing any other field.

Optional command `output: "new_document"` opens a new unsaved document from the selected text (or current document when no selection); the default replaces the selection.
For an action `{"op":"wasm","export":"my_command"}`, provide a single `wasm_hex`
field containing the binary module encoded as hex. Include the module only
when there is a Wasm command. A plugin may contain both fixed and Wasm actions.
See [the SDK and porting guide](plugin-porting.md) for exports, memory and fuel.

Command input is capped at 256 KiB, output at 1 MiB, and line transformations at
32,768 lines. An error leaves the document unchanged; one successful command is
one Undo step. Registry caps: 256 KiB per manifest, 64 loaded manifests, up to
256 entries examined in the plugin folder. Highlighting stops at 2 MiB or
100,000 ranges. The host rejects symlink manifests, unknown fields and unsupported
roles; it does not extract archives.

## Rust integration

Use `PluginManager::prepare_install` to read and validate without activating or
writing. Display the resulting `PluginInfo`, then call `install_prepared` after
review to write the exact reviewed bytes. Startup `load_dir` reports recoverable
errors; `approve_existing` takes the exact trusted fingerprint of a package with
Wasm and `set_enabled` enables it. List `commands()` and pass only the selected
text to `run_command`. Use `theme(id).palette(dark)` for an enabled appearance,
`detect_language(path)` for matching and `highlight_language` for tokens.
`toolbar_buttons()` returns `PluginToolbarButton { command_id, label, light, dark }`,
with decoded `[u16; 16]` masks. It is an enumeration only, never an execution API.

## 中文

个人高亮规则可在「语言 → 自定义语言 → 管理自定义语言…」创建和编辑。规则存放于
本机配置目录的 `user-languages.json`，与插件目录分开，只参与本地词法高亮，不执行代码。
分享给其他 NotepadCP 用户时可另制 JSON 语法插件。

一个插件交付一份本地 UTF-8 JSON 清单，固定写
`format: "notepadcp-plugin"`。`version` 是插件自己的版本。主题、高亮、固定命令和受限 Wasm 可同包提供。只声明实际贡献并使用对应权限。可选[常驻面板](plugin-panels.md)、[文档上下文](plugin-document-context.md)、[会话事件计数](plugin-events.md)有独立授权边界。每个主题必须有同一 ID 下的完整浅色和深色配色。请从
[当前模板](https://github.com/cpnotepad/plugin-template) 创建独立插件仓库。
正式发布前不维护旧预览插件清单兼容；遇到旧格式请用模板重建，程序不删不改原文件。

插件管理提供「可安装」「已安装」「不兼容」三个市场标签、搜索和详情。已安装插件可显示
兼容版本更新，必须主动审核后安全替换；仍可从「安装 JSON 清单」安装本地文件或禁用、启用、卸载。包含 Wasm 的
整份清单按原始字节计算 BLAKE3 并审核；未审核或字节改变时不会生效。只有用户
主动执行命令才把选区传给新建的 Wasm 实例。没有其他文档、文件、网络、进程或
系统权限。成功编辑可一次撤销，失败不改文档。不加载 Notepad++ DLL，不执行
后台回调；已有插件需移植纯文本算法和数据，详见[移植指南](plugin-porting.md)。


### 插件工具栏 SDK

命令可选增加 `toolbar` 对象（见上方完整 JSON 示例），旧清单不添加此字段仍可使用。
每个插件最多四个工具栏按钮，命令 ID 必须为插件自身 ID 加点号及非空后缀。
`light`、`dark` 至少提供一套，每套恰好 16 行、每行 1–4 位十六进制字符串，
bit15 为最左像素，行从上到下。不可使用全空位图，缺少一套时共用另一套；
颜色由宿主主题控制。可选 `label` 缺省使用命令名，最多 100 UTF-8 字节和
64 个 Unicode 码点，不允许控制及隐藏方向字符。禁止 SVG、远程资源、任意路径和脚本。
插件按钮只会在已启用且符合现有审核规则时被枚举，无独立权限、不自动执行、
不覆盖固定宿主按钮。修改含 Wasm 清单的任意像素或标签都会改变原始字节审核摘要。
