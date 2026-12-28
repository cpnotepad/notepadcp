//! Optional SDK 2 contribution. Only the host owns the native picker and bitmap.
use crate::{
    app::{Editor, Modal},
    files::Picker,
};
use cpui::{Bitmap, Frame, Rect, Ui};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

const CACHE: &str = "editor-background-image";
#[derive(Serialize, Deserialize, Default, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Fit {
    Contain,
    #[default]
    Cover,
    Stretch,
    Tile,
}
#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub(crate) struct Settings {
    pub(crate) provider: String,
    fingerprint: String,
    opacity: u8,
    fit: Fit,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            provider: String::new(),
            fingerprint: String::new(),
            opacity: 15,
            fit: Fit::Cover,
        }
    }
}
#[derive(Default)]
pub(crate) struct State {
    image: Option<Bitmap>,
    loaded: Option<(String, String)>,
    pub(crate) configuring: String,
    pub(crate) error: String,
    pub(crate) pending: Option<(String, String, u64)>,
    pub(crate) generation: u64,
}
fn decode(bytes: &[u8]) -> Result<Bitmap, String> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        let (w, h, rgba) =
            cpui_render::png::decode(bytes, 16 * 1024 * 1024).map_err(str::to_owned)?;
        return Bitmap::from_rgba(w, h, rgba).ok_or("Invalid image dimensions".into());
    }
    if !bytes.starts_with(&[0xff, 0xd8]) {
        return Err("Expected PNG or JPEG".into());
    }
    // Parse only marker segment lengths before calling the actual decoder:
    // bound allocation for untrusted progressive as well as baseline images.
    let mut at = 2;
    loop {
        if bytes.get(at) != Some(&255) {
            break;
        }
        while bytes.get(at) == Some(&255) {
            at += 1;
        }
        let Some(&marker) = bytes.get(at) else {
            break;
        };
        at += 1;
        if matches!(marker, 0xd9 | 0xda) {
            break;
        }
        let Some(seg) = bytes.get(at..at + 2) else {
            break;
        };
        let n = u16::from_be_bytes([seg[0], seg[1]]) as usize;
        if n < 2 || at + n > bytes.len() {
            break;
        }
        if matches!(marker, 0xc0 | 0xc1 | 0xc2) {
            if n < 8 {
                break;
            }
            let w = u16::from_be_bytes([bytes[at + 5], bytes[at + 6]]);
            let h = u16::from_be_bytes([bytes[at + 3], bytes[at + 4]]);
            if w == 0 || h == 0 || u64::from(w) * u64::from(h) > 16 * 1024 * 1024 {
                return Err("Image exceeds 16 megapixels".into());
            }
            let image = Bitmap::from_jpeg(bytes).map_err(|e| e.to_string())?;
            return (image.size() == (w.into(), h.into()))
                .then_some(image)
                .ok_or("JPEG dimensions changed".into());
        }
        at += n;
    }
    Err("Unsupported or invalid JPEG".into())
}
impl Editor {
    pub(crate) fn sync_background(&mut self) {
        let s = &self.prefs.background;
        if self.plugins.background_fingerprint(&s.provider) != Some(s.fingerprint.as_str()) {
            self.background.image = None;
            self.background.loaded = None;
            return;
        }
        let key = (s.provider.clone(), s.fingerprint.clone());
        if self.background.loaded.as_ref() == Some(&key) {
            return;
        }
        self.background.loaded = Some(key);
        self.background.image =
            match notepadcp_plugins::read_background_image(&self.dir.join(CACHE))
                .map_err(|e| e.to_string())
                .and_then(|b| decode(&b))
            {
                Ok(image) => Some(image),
                Err(e) => {
                    self.background.error = e;
                    None
                }
            };
    }
    pub(crate) fn clear_background(&mut self) {
        self.background.loaded = None;
        self.background.image = None;
        self.prefs.background = Settings::default();
        if self.dir.is_absolute() {
            let _ = std::fs::remove_file(self.dir.join(CACHE));
        }
        self.changed_settings = true;
    }
    pub(crate) fn background_pick_valid(&self) -> bool {
        self.background
            .pending
            .as_ref()
            .is_some_and(|(id, fp, epoch)| {
                self.picker == Some(Picker::Background)
                    && self.modal == Modal::None
                    && !self.close_request
                    && !self.closing
                    && self.plugins.approval_epoch() == *epoch
                    && self.plugins.background_fingerprint(id) == Some(fp.as_str())
            })
    }
    pub(crate) fn start_background_pick(&mut self) {
        let id = &self.background.configuring;
        let Some(fp) = self.plugins.background_fingerprint(id) else {
            return;
        };
        if self.picker.is_some() || self.closing || self.close_request {
            return;
        }
        self.background.pending = Some((id.clone(), fp.into(), self.plugins.approval_epoch()));
        self.background.generation = self.background.generation.wrapping_add(1);
        self.pick(Picker::Background);
    }
    pub(crate) fn finish_background_pick(&mut self, paths: Vec<PathBuf>) {
        if !self.background_pick_valid() || paths.len() != 1 {
            self.cancel_flow();
            return;
        }
        let (id, fp, _) = self.background.pending.clone().unwrap();
        let result = (|| -> Result<Bitmap, String> {
            let bytes =
                notepadcp_plugins::read_background_image(&paths[0]).map_err(|e| e.to_string())?;
            let img = decode(&bytes)?;
            crate::persistence::write(&self.dir.join(CACHE), &bytes).map_err(|e| e.to_string())?;
            Ok(img)
        })();
        self.cancel_flow();
        match result {
            Ok(img) => {
                self.prefs.background.provider = id.clone();
                self.prefs.background.fingerprint = fp.clone();
                self.background.loaded = Some((id, fp));
                self.background.image = Some(img);
                self.background.error.clear();
                self.changed_settings = true;
                self.save_settings();
            }
            Err(e) => self.background.error = e,
        }
    }
    pub(crate) fn background_controls(&mut self, ui: &mut Ui<'_>) -> bool {
        if self
            .plugins
            .background_fingerprint(&self.background.configuring)
            .is_none()
        {
            ui.text(self.tr("请先启用并审核插件", "Enable and review the plugin first"));
            return false;
        }
        let pick = ui
            .button(self.tr("选择本地图片…", "Choose local image…"))
            .clicked();
        if !self.background.error.is_empty() {
            ui.text(&self.background.error).w_fill();
        }
        if self.prefs.background.provider != self.background.configuring {
            return pick;
        }
        let label = self.tr("图片不透明度", "Image opacity");
        let mut val = i32::from(self.prefs.background.opacity.min(100));
        ui.text(format!("{label}: {val}%"));
        if ui
            .slider(&mut val, 0..=100)
            .step(1)
            .aria_label(label)
            .changed()
        {
            self.prefs.background.opacity = val as u8;
            self.changed_settings = true;
        }
        ui.row().gap(4).children(|ui| {
            for (mode, zh, en) in [
                (Fit::Cover, "填充", "Cover"),
                (Fit::Contain, "适应", "Fit"),
                (Fit::Stretch, "拉伸", "Stretch"),
                (Fit::Tile, "平铺", "Tile"),
            ] {
                let btn = ui.button(self.tr(zh, en)).small();
                if (if self.prefs.background.fit == mode {
                    btn.primary()
                } else {
                    btn.outline()
                })
                .clicked()
                {
                    self.prefs.background.fit = mode;
                    self.changed_settings = true;
                }
            }
        });
        if ui
            .button(self.tr("移除背景图", "Remove background"))
            .clicked()
        {
            self.clear_background();
            self.save_settings();
        }
        pick
    }
    pub(crate) fn paint_background(&self, f: &mut Frame<'_>, body: Rect) {
        let s = &self.prefs.background;
        if s.opacity == 0
            || body.w <= 0.
            || body.h <= 0.
            || self.plugins.background_fingerprint(&s.provider) != Some(s.fingerprint.as_str())
        {
            return;
        }
        let Some(img) = &self.background.image else {
            return;
        };
        let (w, h) = img.size();
        let (iw, ih) = (w as f32, h as f32);
        f.with_opacity(f32::from(s.opacity.min(100)) / 100., |f| {
            if s.fit == Fit::Tile {
                // A 1px image would otherwise require millions of draw calls.
                let scale = (32. / iw.min(ih)).max(1.);
                let (tw, th) = (iw * scale, ih * scale);
                let mut y = body.y;
                while y < body.y + body.h {
                    let mut x = body.x;
                    while x < body.x + body.w {
                        f.pixels_scaled(Rect::new(x, y, tw, th), w, h, img.rgba(), body);
                        x += tw;
                    }
                    y += th;
                }
                return;
            }
            let (rw, rh) = if s.fit == Fit::Stretch {
                (body.w, body.h)
            } else {
                let (sx, sy) = (body.w / iw, body.h / ih);
                let scale = if s.fit == Fit::Cover {
                    sx.max(sy)
                } else {
                    sx.min(sy)
                };
                (iw * scale, ih * scale)
            };
            f.pixels_scaled(
                Rect::new(
                    body.x + (body.w - rw) * 0.5,
                    body.y + (body.h - rh) * 0.5,
                    rw,
                    rh,
                ),
                w,
                h,
                img.rgba(),
                body,
            );
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn picked_image_paints_only_editor_and_survives_restart_or_disable() {
        let root = tempfile::tempdir().unwrap();
        // macOS tempdir may start with the /var symlink. The native picker
        // delivers a real local path; retain the original Windows path to
        // exercise a legitimate short DOS profile/selected-image spelling.
        #[cfg(unix)]
        let local = root.path().canonicalize().unwrap();
        #[cfg(not(unix))]
        let local = root.path().to_path_buf();
        let profile = local.join("profile");
        let mut app = Editor::open(profile.clone(), true, vec![]);
        app.doc_mut().insert("中文😀: unsaved text");
        let id = "cpnotepad-background-image";
        let manifest = local.join("plugin.json");
        std::fs::write(
            &manifest,
            include_bytes!("../crates/plugins/tests/fixtures/background-image-sdk2.json"),
        )
        .unwrap();
        app.inspect_plugin(&manifest).unwrap();
        app.finish_plugin_review().unwrap();
        app.modal = Modal::None;
        app.show_modal = false;
        let image = local.join("wall.png");
        let data = {
            let mut bytes = Vec::new();
            {
                let mut e = png::Encoder::new(&mut bytes, 2, 2);
                e.set_color(png::ColorType::Rgba);
                e.set_depth(png::BitDepth::Eight);
                e.write_header()
                    .unwrap()
                    .write_image_data(&[255, 0, 0, 255].repeat(4))
                    .unwrap();
            }
            bytes
        };
        std::fs::write(&image, &data).unwrap();
        let mut ctx = cpui::Context::new(app.skin().ui);
        ctx.set_window_focused(true);
        let mut surface =
            cpui::Offscreen::with_fonts(900., 600., 1., &crate::appearance_io::editor_fonts())
                .unwrap();
        for _ in 0..3 {
            ctx.frame(&mut surface, &mut app);
        }
        app.background.configuring = id.into();
        app.start_background_pick();
        let (request, dialog) = ctx.frame(&mut surface, &mut app).file_dialog.unwrap();
        assert_eq!(dialog.kind, cpui::FileDialogKind::OpenFile);
        ctx.input.file_dialog = Some((request, vec![image.clone()]));
        for _ in 0..3 {
            ctx.frame(&mut surface, &mut app);
        }
        assert!(app.background.image.is_some(), "{}", app.background.error);
        assert_eq!(app.prefs.background.opacity, 15);
        assert_eq!(app.doc().text(), "中文😀: unsaved text");
        app.modal = Modal::None;
        app.show_modal = false;
        app.prefs.background.opacity = 100;
        let mut pix = |app: &mut Editor| {
            let mut fresh = cpui::Context::new(app.skin().ui);
            for _ in 0..3 {
                fresh.frame(&mut surface, app);
            }
            let r = app.tab().view.rect;
            let s = surface.snapshot();
            s.pixels[(r.y as usize + 65) * s.width as usize + (r.x as usize + 190)] & 0xffffff
        };
        assert_eq!(pix(&mut app), 0xff0000);
        app.prefs.background.opacity = 0;
        assert_ne!(pix(&mut app), 0xff0000);
        app.prefs.background.opacity = 100;
        app.plugins.set_enabled(id, false);
        app.apply_settings();
        assert!(app.background.image.is_none());
        assert_ne!(pix(&mut app), 0xff0000);
        app.plugins.set_enabled(id, true);
        app.apply_settings();
        assert_eq!(pix(&mut app), 0xff0000);
        std::fs::remove_file(image).unwrap();
        app.save_settings();
        let mut other = Editor::open(profile.clone(), true, vec![]);
        assert!(other.background.image.is_some());
        other.remove_plugin(id).unwrap();
        assert!(other.background.image.is_none());
        assert!(!profile.join(CACHE).exists());
    }
    #[test]
    fn stale_native_choice_does_not_read_or_install_anything() {
        let root = tempfile::tempdir().unwrap();
        let mut app = Editor::open(root.path().join("profile"), true, vec![]);
        let path = root.path().join("bg.json");
        std::fs::write(
            &path,
            include_bytes!("../crates/plugins/tests/fixtures/background-image-sdk2.json"),
        )
        .unwrap();
        app.inspect_plugin(&path).unwrap();
        app.finish_plugin_review().unwrap();
        let id = "cpnotepad-background-image";
        app.background.configuring = id.into();
        app.start_background_pick();
        assert!(app.background_pick_valid());
        app.plugins.set_enabled(id, false);
        app.plugins.set_enabled(id, true);
        assert!(!app.background_pick_valid());
        app.finish_background_pick(vec![path]);
        assert!(app.background.image.is_none());
        assert!(!app.dir.join(CACHE).exists());
    }
}
