# Declarative plugin panels / 声明式插件面板

The current SDK supports up to two docked panels per plugin. Each panel is
host-rendered, non-modal, and contains static text plus up to six distinct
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
  control or formatting characters. No HTML, custom widgets, event hooks,
  new permissions or cross-plugin execution.
- The exact manifest fingerprint must be approved, even for data-only panels.
  The host removes the panel when disabled or uninstalled. A changed file
  requires renewed approval. Nothing executes simply by opening the panel.
- Clicking a button dispatches the existing command through the normal
  editor path, including read-only checks, selection semantics and undo.
- There are no generic editable preference fields or persistent interactive
  plugin state in this stage. Panel position and visibility are not restored
  on restart. These panels are not a Notepad++ DLL/native widget API.

中文：每个插件最多声明两个非模态左侧停靠面板，每个面板最多六个按钮；按钮只能引用本插件命名空间中已声明的命令。
安装示例后使用「插件 → Sample Panel Tools → 显示面板」打开或切换，侧栏分隔条可调整宽度，宿主关闭按钮可关闭。
无论是否含 Wasm，面板均要求对精确清单指纹的审核，禁用或卸载立即移除；打开面板不自动执行。
按钮走既有命令、选区、只读、撤销机制。本阶段不提供任意控件、插件配置表单、HTML、脚本、事件回调或持久交互状态。
