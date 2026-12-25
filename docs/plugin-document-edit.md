# Explicit preview-confirmed document range editing

Install and review [Document Range Edit Demo](../crates/plugin-sdk/examples/sample-document-edit.json).
This permission is new development-host functionality; it is not a promise of
compatibility with an older released host.

Declare `commands` and `document_edit`, with the default `selection` input,
`output: "preview_edit"`, and one of these actions:

    {"op":"edit_ranges","scope":"selection","edits":[
      {"start":0,"end":3,"replacement":"好"},
      {"start":6,"end":6,"replacement":"!"}
    ]}

    {"op":"wasm_edit_ranges","scope":"selection","export":"plan"}

The scope is `document` (current buffer), `selection` (one nonempty
contiguous selection), or `from_caret` (current buffer suffix). Offsets
are zero-based, half-open **UTF-8 byte offsets relative to that scope**,
not the whole document or character indices. Empty ranges insert; empty
replacement deletes. Ranges must be ordered and nonoverlapping; insertion
positions cannot be repeated or touch another edit's endpoint. Every
offset must be within the scope and on a UTF-8 character boundary. All
replacement text is literal, without NUL. A plan must contain 1–128
records and change the text. Scope is limited to 256 KiB, total replacement
bytes and resulting scope each to 1 MiB.

The optional `wasm_edit_ranges` action uses the existing bounded,
import-free Wasm transform ABI and `wasm_hex`. The fresh guest receives
only its reviewed scope text, and returns a UTF-8 JSON **array** of exact
`{start,end,replacement}` records; no extra or duplicate fields, trailing
content, negative/floating offsets, oversized list or invalid plan is
accepted. The standard fuel, memory, module and input/output bounds
remain in force. The guest has no editor mutation or direct host API;
the host validates precisely the same ranges as the static form.
Ordinary transform dispatch cannot run either edit action.

Each package requires explicit review of exact manifest bytes. All
commands in a document-edit package must be namespaced preview-edit
commands; only inert themes/syntax may coexist. Document replace is a
separate permission. No file, clipboard, network, settings, event,
panel, broader context or other active capability may be included.

Only a foreground user invocation on the current writable document can
prepare a frozen plan. Multiple selections and macro recording are
refused. The host displays a paginated before/after diff with plugin name,
absolute byte ranges, line numbers and total count. Every before/after
scalar is available in lossless 64-codepoint parts with original byte and
codepoint counts and half-open positions. Controls, whitespace and non-ASCII
are explicitly escaped; tokens are separated by spaces. Scroll within the
bounded viewport, use Previous/Next edit and part buttons or Up/Down and
Left/Right (Home/End jump to the first/last part). Both sides can be
reviewed to the end without copying or saving. Apply is a separate user choice. Cancellation or invalid plan
changes nothing. Tab, selection, revision/content epoch, read-only state,
picker/modal/flow, macro state and exact current approval are checked
again before Apply. Disabled, removed, updated, revoked/reapproved, or
stale work cannot apply. Successful Apply performs a single atomic native
Undo/Redo transaction and does not save the file.

For a disposable document containing `a中文z`, select just `中文` and
invoke **Preview sample range edits**. The proposed edits replace the
first character and append an exclamation mark. Cancel should preserve
`a中文z`; Apply should produce `a好文!z` and one Undo return to the
original. A non-UTF-8-aligned range, stale selection or authorization,
read-only buffer and invalid overlap must not change the source.

## 中文简要说明

`document_edit` 是独立的受控批量范围编辑权限，命令需显式
`preview_edit`，所有位置都是声明 scope 内 UTF-8 字节偏移，最多
128 项，禁止重叠、重复或与邻居端点相接的插入以及拆分字符。
输入范围 ≤256 KiB，替换总量与变更后范围分别 ≤1 MiB。固定清单
`edit_ranges` 或现有无导入 Wasm ABI 的 `wasm_edit_ranges` 可提议
变更；Wasm 仅返回严格 JSON 数组，不具有编辑器调用能力。所有操作
需审核精确清单并前台主动执行，宿主可完整分页查看每项前后文本（64 码点一片，显示原始字节/码点位置，
空白、控制、非 ASCII 字符转义；按钮/方向键切换，Home/End 跳首尾，不复制/保存），
另行 Apply，
核对文档和授权是否仍有效。取消、失败、过期都不修改；成功一次撤销，
不会保存文件。禁用多选区、宏录制、只读、其他活动能力和 I/O。
