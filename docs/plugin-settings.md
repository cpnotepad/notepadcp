# Declarative plugin settings / 声明式插件配置

NotepadCP plugins can declare up to eight local settings. The manifest must
include the exact `plugin_settings` permission. Only boolean values, enums of
1–12 fixed IDs/labels, and integers within −10000…10000 are supported.
There are no free-form strings, file paths, URLs, HTML, code, or secret fields.

第三方插件最多声明 8 项本地配置，仅支持布尔值、1–12 个固定选项的枚举及
−10000…10000 范围内的小整数。清单必须明确声明 `plugin_settings` 权限。
不支持任意字符串、文件路径、URL、HTML、代码或秘密输入。

See [sample-settings.json](../crates/plugin-sdk/examples/sample-settings.json).
Example:

```json
{
  "id": "count",
  "label": "Repeat count",
  "type": "integer",
  "min": 1,
  "max": 8,
  "default": 2
}
```

Use native controls in **Plugins → Plugins Admin → Installed**, after reviewing
and enabling the plugin. Edits and Reset affect only that plugin's local
settings; they never invoke plugin code. Settings are scoped by registered
plugin ID and setting ID. Disable/revoke hides the controls and suspends
access while retaining valid preferences for re-approval. Uninstall removes
the values. An approved upgrade resets changed value types, integer ranges,
or enum option IDs, and removes obsolete settings; label or presentation
order changes alone preserve valid values.

在 **插件 → 插件管理 → 已安装** 审核并启用后，可通过宿主原生控件修改或
恢复默认值。编辑时不会自动运行插件。禁用/撤销授权时，配置保留但插件无法读取；
卸载时删除配置。升级后，类型、整数范围、枚举选项 ID 变化会使旧值失效；
删除的设置会清理，仅文字标签/显示顺序变化不会清除有效值。

A command may use `"input":"plugin_settings"` with `"output":"status"` or
`"output":"new_document"`. For each explicit invocation the host builds a
small JSON object containing only that plugin's effective setting IDs and
validated values. The plugin cannot read other plugins, the active selection,
document contents, paths, clipboard, environment, filesystem or process APIs
through this input. It cannot change settings. Separate document-context
commands need their own permission and remain independently reviewed.
A manifest cannot combine `plugin_settings` with `file_export`.

命令可声明 `"input":"plugin_settings"`，仅允许输出状态栏文本或独立未保存
文档。每次主动执行时宿主构造仅含本插件有效配置的 JSON，不提供正文、选区、
路径、剪贴板、环境变量或其他插件数据，也不允许命令反写设置。
独立文档上下文命令需另行明确声明权限；配置能力不得与 `file_export` 同清单组合。

The exact manifest fingerprint is reviewed even for a data-only plugin.
The controls are implemented by the native CPUI host; no DLLs, background
plugin code, embedded pages, external scripts, or arbitrary configuration
form executable actions are loaded. A plugin name/ID does not grant a verified
publisher badge or override an embedded package.
