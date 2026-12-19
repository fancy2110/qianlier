//! Opt-in for the standalone host. Embedded workspaces never touch this file.
use super::*;
use std::{
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

#[derive(serde::Serialize, serde::Deserialize, Default)]
struct Appearance {
    #[serde(default)]
    english: bool,
    dark: Option<bool>,
}

impl Appearance {
    fn load(path: &Path) -> io::Result<Self> {
        let file = match fs::File::open(path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            result => result?,
        };
        Ok(serde_json::from_reader(file.take(4096))?)
    }
    fn save(&self, path: &Path) -> io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
        let mut file = fs::File::create_new(&tmp)?;
        let result = (|| {
            file.write_all(&serde_json::to_vec(self)?)?;
            drop(file);
            fs::rename(&tmp, path)
        })();
        if result.is_err()
            && let Err(error) = fs::remove_file(tmp)
        {
            eprintln!("Appearance cleanup failed ({:?})", error.kind());
        }
        result
    }
}

impl Workspace {
    /// Restore before the first frame and save subsequent user changes.
    /// Call only for the standalone main window, since Kit theme is app-wide.
    pub fn restore_appearance(&mut self, w: &mut Window, cx: &mut Cx) {
        self.load_appearance(
            qianlier::settings::config_dir().join("desktop-appearance.json"),
            w,
            cx,
        )
    }

    fn load_appearance(&mut self, path: PathBuf, w: &mut Window, cx: &mut Cx) {
        self.appearance_path = Some(path.clone());
        match Appearance::load(&path) {
            Ok(saved) => {
                self.chinese = !saved.english;
                if let Some(dark) = saved.dark {
                    Theme::change(
                        if dark {
                            ThemeMode::Dark
                        } else {
                            ThemeMode::Light
                        },
                        Some(w),
                        cx,
                    );
                }
                cx.notify();
            }
            Err(error) => eprintln!("Appearance unavailable ({:?})", error.kind()),
        }
    }

    pub(super) fn save_appearance(&self, w: &mut Window, cx: &mut Cx) {
        let Some(path) = &self.appearance_path else {
            return;
        };
        let value = Appearance {
            english: !self.chinese,
            dark: Some(cx.theme().is_dark()),
        };
        if let Err(error) = value.save(path) {
            eprintln!("Appearance not saved ({:?})", error.kind());
            w.push_notification(
                self.t("Could not save language and theme.", "无法保存语言和主题。"),
                cx,
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Appearance, Backend, Theme, ThemeMode, mount};
    use gpui_kit::{
        AppContext, TestAppContext,
        component::{ActiveTheme, Root},
        px, size,
        test::TestWindowExt,
    };
    use std::sync::Arc;

    #[gpui_kit::test]
    fn standalone_controls_survive_remount(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("appearance.json");
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let backend = rt.block_on(async { Arc::new(Backend::for_ui_tests()) });
        cx.update(gpui_kit::init);
        for first in [true, false] {
            cx.update(|cx| Theme::change(ThemeMode::Light, None, cx));
            let handle = cx.open_window(size(px(480.), px(320.)), |w, cx| {
                let view = mount(
                    backend.clone(),
                    rt.handle().clone(),
                    Default::default(),
                    w,
                    cx,
                );
                view.update(cx, |s, cx| s.load_appearance(path.clone(), w, cx));
                assert_eq!(view.read(cx).chinese, first);
                assert_eq!(cx.theme().is_dark(), !first);
                Root::new(view, w, cx)
            });
            cx.update_window(handle.into(), |_, w, cx| {
                w.render_frame(cx);
                if first {
                    w.click("locale", cx);
                    w.click("theme", cx);
                }
                assert!(cx.theme().is_dark());
                let saved = Appearance::load(&path).unwrap();
                assert!(saved.english && saved.dark == Some(true));
                w.remove_window();
            })
            .unwrap();
        }
    }
}
