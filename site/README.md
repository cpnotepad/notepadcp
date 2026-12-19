# NotepadCP website / 官网源码

A dependency-free bilingual static site. From the repository root, run `python3 -m http.server 8008 --bind 127.0.0.1` and open `http://127.0.0.1:8008/site/` (English) or `http://127.0.0.1:8008/site/zh-cn.html` (简体中文). Previewing directly from the working tree also works.

零依赖静态页面，不需要编译。页面复用仓库里的应用图标和真实截图。部署时请保留 `site/`、`assets/app.png`、`docs/screenshots/editor-modern-dark.png` 和 `docs/screenshots/editor-classic-light.png` 的相对路径；无需公开整个仓库。当前不包含下载地址、更新接口、统计脚本或对外部署配置。
