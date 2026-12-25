# Declarative plugin panels / 声明式插件面板

The current SDK supports up to two docked panels per plugin. Each panel is
host-rendered, non-modal, and contains static text, optional typed controls, and up to six distinct
buttons referencing existing namespaced commands from the same manifest.
Install and approve [sample-panels.json](../crates/plugin-sdk/examples/sample-panels.json),
then choose **Plugins → Sample Panel Tools → Show panel: Letter case**.
The left sidebar remains visible while editing. Select another panel from the
plugin menu, use the normal View commands to switch to native sidebars, or
close it with the host's × button. The standard sidebar divider resizes it.

Add the exact `panels` capability alongside `commands` in `permissions` and
declare, for example:

```json
"panels": [{
  "id": "case",
  "label": "Letter case",
  "description": "Select text in the editor, then click a command.",
  "buttons": ["sample-panels.upper", "sample-panels.lower"]
}]
```

- IDs are unique within this plugin. Buttons must name existing commands in
  the plugin's own namespace. Text labels are bounded and reject invisible
  control or formatting characters. No HTML, custom widgets, event hooks or cross-plugin execution.
- The exact manifest fingerprint must be approved, even for data-only panels.
  The host removes the panel when disabled or uninstalled. A changed file
  requires renewed approval. Nothing executes simply by opening the panel.
- Clicking a button dispatches the existing command through the normal
  editor path, including read-only checks, selection semantics and undo.
- Panel fields are ephemeral and separate from persistent plugin settings.
  Panel position, visibility and field values are not restored on restart.
  These panels are not a Notepad++ DLL/native widget API.

中文：每个插件最多声明两个非模态左侧停靠面板，每个面板最多六个按钮；按钮只能引用本插件命名空间中已声明的命令。
安装示例后使用「插件 → Sample Panel Tools → 显示面板」打开或切换，侧栏分隔条可调整宽度，宿主关闭按钮可关闭。
无论是否含 Wasm，面板均要求对精确清单指纹的审核，禁用或卸载立即移除；打开面板不自动执行。
按钮走既有命令、选区、只读、撤销机制。本阶段只提供下列受限宿主控件，不提供任意控件、HTML、脚本、事件回调或持久交互状态。


## Ephemeral panel control fields / 当前面板临时字段

Install and approve [sample-panel-controls.json](../crates/plugin-sdk/examples/sample-panel-controls.json).
Choose **Plugins → Sample Panel Controls → Show panel: Test fields**. The sample is
inert until a user clicks one of its command buttons. It demonstrates four field types:

- `text`: `id`, `label`, required `max_length` (1–256 Unicode characters),
  optional empty/default UTF-8 string; control characters are not permitted.
- `boolean`: `id`, `label`, `default` (true/false).
- `enum`: `id`, `label`, `options` (1–12 objects with unique ID/label),
  `default` option ID.
- `integer`: `id`, `label`, `min`, `max`, `default`, within -10000..10000.

Each panel has at most eight controls, distinct field IDs and labels, and up
to six explicit command buttons. A panel with fields must reference a
`panel_state` command; each such command belongs to exactly one panel.
In the manifest add `panel_state` alongside `commands` and `panels`, and
declare the command `"input":"panel_state"` with `"output":"status"` or
`"output":"new_document"`. The action is a pure existing command or bounded
Wasm. The command receives one JSON object mapping control IDs to values
(strings, booleans and integers); enum values are IDs, not presentation labels.
The input has a 16 KiB cap. It includes no document, path, clipboard, settings
or other panel data. Output goes only to the bounded host status or a new
unsaved document.

Panel-state commands cannot be bound to editor shortcuts, native context
menus or toolbar actions. The Plugins menu exposes the panel itself; the
only execution surface for its state commands is the button on that panel.
A manifest cannot combine `panel_state` with `file_import`, `file_export`
or `clipboard_write`. No changes execute commands automatically. Closing,
switching, disabling, revoking, uninstalling or changing reviewed approval
invalidates the active session; reopened fields use declared defaults.
Ordinary editing can continue in the adjacent editor without exposing its
source text to these state commands.

中文：字段仅属于当前已审核面板会话（最多八个），包括有界单行文本、开关、枚举及小整数。
声明 `panel_state` 权限和同名命令输入类型，只能从所属面板点击按钮，接收字段 ID→值的
JSON 对象。结果仅状态/新标签，不读取文档、路径或剪贴板；不能和文件导入/导出、剪贴板写入权限组合。
切换/关闭面板、禁用/撤销/卸载/变更审核后，临时字段清除且重新打开使用默认值。旧无字段面板保持兼容。
