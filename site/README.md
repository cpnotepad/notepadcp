# NotepadCP website / 官网源码

A dependency-free bilingual static site. The standalone version lives in [cpnotepad.github.io](https://github.com/cpnotepad/cpnotepad.github.io). From the repository root, run `python3 -m http.server 8008 --bind 127.0.0.1` and open `http://127.0.0.1:8008/site/` (English) or `http://127.0.0.1:8008/site/zh-cn.html` (简体中文). Previewing directly from the working tree also works.

零依赖静态页面，不需要编译。页面复用仓库里的应用图标和真实截图。部署时请保留 `site/`、`assets/app.png`、`docs/screenshots/editor-modern-dark.png` 和 `docs/screenshots/editor-classic-light.png` 的相对路径；无需公开整个仓库。下载以 GitHub Releases 为准；本站不提供自动更新接口，也不包含统计脚本。
