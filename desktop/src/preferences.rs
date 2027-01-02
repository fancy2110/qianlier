//! Opt-in for the standalone host. Embedded workspaces never touch this file.
use super::*;
use std::{
    collections::HashSet,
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
        read_json(path, 4096)
    }
}

// Session marks share the standalone preference writer but not the appearance
// file. A damaged or oversized marks file must not prevent theme restoration.
const FAVORITE_BYTES: u64 = 4 * 1024 * 1024;

pub(crate) fn read_json<T: serde::de::DeserializeOwned + Default>(
    path: &Path,
    limit: u64,
) -> io::Result<T> {
    let file = match fs::File::open(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(T::default()),
        result => result?,
    };
    if file.metadata()?.len() > limit {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(serde_json::from_reader(file.take(limit))?)
}

pub(crate) fn write_json(path: &Path, value: &impl serde::Serialize, limit: u64) -> io::Result<()> {
    let bytes = serde_json::to_vec(value)?;
    if bytes.len() as u64 > limit {
        return Err(io::ErrorKind::InvalidData.into());
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    let mut file = fs::File::create_new(&tmp)?;
    let result = (|| {
        file.write_all(&bytes)?;
        drop(file);
        fs::rename(&tmp, path)
    })();
    if result.is_err()
        && let Err(error) = fs::remove_file(tmp)
    {
        eprintln!("Preference cleanup failed ({:?})", error.kind());
    }
    result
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
        self.restore_plans(path.with_file_name("desktop-filters.json"));
        let marks = path.with_file_name("desktop-favorites.json");
        self.favorites_path = match read_json::<HashSet<String>>(&marks, FAVORITE_BYTES) {
            Ok(ids) => {
                self.restore_favorites(ids, w, cx);
                Some(marks)
            }
            Err(error) => {
                // Never replace unreadable marks with the current window's subset.
                eprintln!("Favorites unavailable ({:?})", error.kind());
                None
            }
        };
        match Appearance::load(&path) {
            Ok(saved) => {
                self.chinese = !saved.english;
                self.sync_query_hint(w, cx);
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

    pub(super) fn save_favorites(
        &mut self,
        ids: Arc<HashSet<String>>,
        w: &mut Window,
        cx: &mut Cx,
    ) {
        if self.appearance_path.is_none() {
            return;
        }
        if let Some(path) = &self.favorites_path {
            match write_json(path, ids.as_ref(), FAVORITE_BYTES) {
                Ok(()) => return,
                Err(error) => eprintln!("Favorites not saved ({:?})", error.kind()),
            }
        }
        self.alert(
            self.t(
                "Favorites changed only in this window.",
                "收藏仅在本窗口生效，无法保存。",
            ),
            w,
            cx,
        )
    }

    pub(super) fn save_appearance(&mut self, w: &mut Window, cx: &mut Cx) {
        let Some(path) = &self.appearance_path else {
            return;
        };
        let value = Appearance {
            english: !self.chinese,
            dark: Some(cx.theme().is_dark()),
        };
        if let Err(error) = write_json(path, &value, 4096) {
            eprintln!("Appearance not saved ({:?})", error.kind());
            self.alert(
                self.t("Could not save language and theme.", "无法保存语言和主题。"),
                w,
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

    #[gpui_kit::test]
    fn saved_english_keeps_traffic_filter_locale_in_sync(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("appearance.json");
        std::fs::write(&path, r#"{"english":true}"#).unwrap();
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let backend = rt.block_on(async { Arc::new(Backend::for_ui_tests()) });
        cx.update(gpui_kit::init);

        let handle = cx.open_window(size(px(1220.), px(790.)), |w, cx| {
            let view = mount(
                backend.clone(),
                rt.handle().clone(),
                Default::default(),
                w,
                cx,
            );
            view.update(cx, |s, cx| s.load_appearance(path.clone(), w, cx));
            Root::new(view, w, cx)
        });
        cx.update_window(handle.into(), |_, w, cx| {
            w.render_frame(cx);
            let query = w.find("traffic-query");
            assert_eq!(query.label(), Some("Filter traffic"));
            assert_eq!(query.placeholder(), Some("Host, path, status or #tag"));
            assert_eq!(query.value(), Some(""));

            w.click("traffic-query", cx);
            w.input("status:200", cx);
            w.click("locale", cx);
            let query = w.find("traffic-query");
            assert_eq!(query.label(), Some("筛选流量"));
            assert_eq!(query.placeholder(), Some("主机、路径、状态或 #标签"));
            assert_eq!(query.value(), Some("status:200"));
            assert_eq!(query.focused(), Some(true));

            w.click("locale", cx);
            let query = w.find("traffic-query");
            assert_eq!(query.label(), Some("Filter traffic"));
            assert_eq!(query.placeholder(), Some("Host, path, status or #tag"));
            assert_eq!(query.value(), Some("status:200"));
            assert_eq!(query.focused(), Some(true));
            w.remove_window();
        })
        .unwrap();
    }
}
