use gpui_kit::{
    App, Bounds, Global, Pixels, Size, Window, WindowBounds, WindowOptions, point, px, size,
};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

#[derive(Debug, Serialize, Deserialize)]
struct Placement {
    display: Option<String>,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    title_bar: f32,
}

impl Placement {
    fn centered(visible: Bounds<Pixels>, preferred: Size<Pixels>) -> Self {
        let origin = visible.center() - point(preferred.width / 2., preferred.height / 2.);
        Self {
            display: None,
            x: origin.x.as_f32(),
            y: origin.y.as_f32(),
            width: preferred.width.as_f32(),
            height: preferred.height.as_f32(),
            title_bar: 0.,
        }
    }

    fn fit(&self, mut visible: Bounds<Pixels>, minimum: Size<Pixels>) -> Option<Bounds<Pixels>> {
        // GPUI opens with a content size on macOS but reports an outer frame.
        // Reserve the measured decoration when clamping against the work area.
        visible.size.height -= px(self.title_bar);
        if ![self.x, self.y, self.width, self.height, self.title_bar]
            .into_iter()
            .all(f32::is_finite)
            || self.title_bar < 0.
            || self.width <= 0.
            || self.height <= 0.
            || visible.size.width <= px(0.)
            || visible.size.height <= px(0.)
        {
            return None;
        }
        // Keep the native content minimum on undersized displays too. Pin the
        // top left of an oversized frame so navigation and dragging stay reachable.
        let width = px(self.width).min(visible.size.width).max(minimum.width);
        let height = px(self.height).min(visible.size.height).max(minimum.height);
        let origin = point(
            px(self.x).clamp(
                visible.origin.x,
                visible.origin.x + (visible.size.width - width).max(px(0.)),
            ),
            px(self.y).clamp(
                visible.origin.y,
                visible.origin.y + (visible.size.height - height).max(px(0.)),
            ),
        );
        Some(Bounds::new(origin, size(width, height)))
    }
}

// Read once before opening. A main-window close and app termination can both fire.
// Consume the pending write on the first of those two events.
struct Storage {
    path: PathBuf,
    original: Option<Vec<u8>>,
    latest: Option<Placement>,
}
struct Pending(Option<Storage>);
impl Global for Pending {}

fn read(path: &Path) -> io::Result<Option<Vec<u8>>> {
    match fs::symlink_metadata(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
        Ok(meta) if !meta.is_file() || meta.len() > 4096 => {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(_) => {}
    }
    let mut bytes = Vec::new();
    fs::File::open(path)?.take(4097).read_to_end(&mut bytes)?;
    Ok(Some(bytes))
}

impl Storage {
    fn load(path: PathBuf) -> io::Result<Self> {
        Ok(Self {
            original: read(&path)?,
            path,
            latest: None,
        })
    }

    fn save(self) -> io::Result<()> {
        let Some(value) = self.latest else {
            return Ok(());
        };
        let bytes = serde_json::to_vec(&value)?;
        if self.original.as_ref() == Some(&bytes) {
            return Ok(());
        }
        if let Some(dir) = self.path.parent() {
            fs::create_dir_all(dir)?;
        }
        let tmp = self
            .path
            .with_extension(format!("{}.tmp", std::process::id()));
        let mut file = fs::File::create_new(&tmp)?;
        let result = (|| {
            file.write_all(&bytes)?;
            file.sync_all()?;
            if read(&self.path)? != self.original {
                return Err(io::ErrorKind::AlreadyExists.into());
            }
            fs::rename(&tmp, self.path)
        })();
        if result.is_err()
            && let Err(error) = fs::remove_file(tmp)
        {
            eprintln!("Window temporary file cleanup failed ({:?})", error.kind());
        }
        result
    }
}

pub(crate) fn window_options(defaults: WindowOptions, cx: &mut App) -> WindowOptions {
    let path = qianlier::settings::config_dir().join("desktop-window.json");
    restore(path, defaults, cx)
}

pub(super) fn restore(path: PathBuf, mut defaults: WindowOptions, cx: &mut App) -> WindowOptions {
    let storage = match Storage::load(path) {
        Ok(storage) => Some(storage),
        Err(error) => {
            eprintln!("Window position unavailable ({:?})", error.kind());
            None
        }
    };
    let minimum = crate::minimum_window_size();
    defaults.window_min_size = Some(minimum);
    let saved = storage
        .as_ref()
        .and_then(|s| s.original.as_deref())
        .and_then(|bytes| serde_json::from_slice::<Placement>(bytes).ok());
    // Both GPUI's viewport and the visible work area use logical points.
    let display = saved
        .as_ref()
        .and_then(|p| p.display.as_ref())
        .and_then(|uuid| {
            cx.displays()
                .into_iter()
                .find(|d| d.uuid().is_ok_and(|id| id.to_string() == *uuid))
        })
        .or_else(|| cx.primary_display());
    let fits = |area: Bounds<Pixels>| {
        area.size.width >= minimum.width
            && area.size.height >= minimum.height + px(saved.as_ref().map_or(0., |s| s.title_bar))
    };
    let display = display
        .filter(|d| fits(d.visible_bounds()))
        .or_else(|| cx.displays().into_iter().find(|d| fits(d.visible_bounds())))
        .or_else(|| cx.primary_display());
    if let Some(display) = display {
        let visible = display.visible_bounds();
        let bounds = saved.and_then(|p| p.fit(visible, minimum)).or_else(|| {
            Placement::centered(visible, crate::default_window_size()).fit(visible, minimum)
        });
        if let Some(bounds) = bounds {
            defaults.display_id = Some(display.id());
            defaults.window_bounds = Some(WindowBounds::Windowed(bounds));
        }
    }
    cx.set_global(Pending(storage));
    defaults
}

pub(super) fn remember(window: &mut Window, cx: &mut App) {
    let WindowBounds::Windowed(bounds) = window.window_bounds() else {
        return;
    };
    // A display migration or fullscreen exit can bypass a platform's drag clamp.
    let content = window.viewport_size();
    let minimum = crate::minimum_window_size();
    if !window.is_fullscreen() && (content.width < minimum.width || content.height < minimum.height)
    {
        window.resize(size(
            content.width.max(minimum.width),
            content.height.max(minimum.height),
        ));
        return;
    }
    let display = window
        .display(cx)
        .and_then(|d| d.uuid().ok())
        .map(|id| id.to_string());
    if let Some(storage) = &mut cx.global_mut::<Pending>().0 {
        let content_height = if cfg!(target_os = "macos") {
            window.viewport_size().height
        } else {
            bounds.size.height
        };
        storage.latest = Some(Placement {
            display,
            x: bounds.origin.x.as_f32(),
            y: bounds.origin.y.as_f32(),
            width: bounds.size.width.as_f32(),
            height: content_height.as_f32(),
            title_bar: (bounds.size.height - content_height).max(px(0.)).as_f32(),
        });
    }
}

pub(super) fn flush(cx: &mut App) {
    if let Some(storage) = cx.global_mut::<Pending>().0.take()
        && let Err(error) = storage.save()
    {
        eprintln!("Window position not saved ({:?})", error.kind());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Placement {
        Placement {
            display: Some("lost-screen".into()),
            x: 8000.,
            y: -100.,
            width: 1700.,
            height: 100.,
            title_bar: 32.,
        }
    }

    #[test]
    fn screen_removal_respects_visible_area_and_minimum() {
        let area = Bounds::new(point(px(5.), px(30.)), size(px(1000.), px(700.)));
        let min = crate::minimum_window_size();
        let bounds = sample().fit(area, min).unwrap();
        assert_eq!(bounds.origin, area.origin);
        let large = Placement {
            height: 900.,
            ..sample()
        };
        assert_eq!(large.fit(area, min).unwrap().size.height, px(668.));
        assert_eq!(bounds.size, size(px(1000.), px(540.)));
        assert!(
            Placement {
                x: f32::NAN,
                ..sample()
            }
            .fit(area, min)
            .is_none()
        );
    }

    #[test]
    fn logical_points_preserve_valid_frames_and_bound_default_to_visible_area() {
        let minimum = crate::minimum_window_size();
        let area = Bounds::new(point(px(40.), px(24.)), size(px(1440.), px(900.)));
        let initial = Placement::centered(area, crate::default_window_size())
            .fit(area, minimum)
            .unwrap();
        assert_eq!(initial.size, size(px(1220.), px(790.)));
        assert_eq!(initial.center(), area.center());
        let previous = Placement {
            x: 100.5,
            y: 49.5,
            width: 1040.5,
            height: 722.5,
            ..sample()
        };
        let restored = previous.fit(area, minimum).unwrap();
        assert_eq!(
            restored,
            Bounds::new(point(px(100.5), px(49.5)), size(px(1040.5), px(722.5)))
        );
        let smaller = Bounds::new(area.origin, size(px(1100.), px(690.)));
        assert_eq!(
            Placement::centered(smaller, crate::default_window_size()).fit(smaller, minimum),
            Some(smaller)
        );
        let tiny = Bounds::new(area.origin, size(px(800.), px(520.)));
        assert_eq!(
            previous.fit(tiny, minimum),
            Some(Bounds::new(area.origin, minimum))
        );
    }

    #[gpui_kit::test]
    fn lost_display_restores_small_frame_and_flushes_once(cx: &mut gpui_kit::TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bounds.json");
        let old = Placement {
            width: 460.,
            height: 260.,
            ..sample()
        };
        fs::write(&path, serde_json::to_vec(&old).unwrap()).unwrap();
        cx.update(|cx| {
            let display = cx.primary_display().unwrap();
            let visible = display.visible_bounds();
            let options = restore(
                path.clone(),
                WindowOptions {
                    window_min_size: Some(crate::minimum_window_size()),
                    ..Default::default()
                },
                cx,
            );
            assert_eq!(options.display_id, Some(display.id()));
            let Some(WindowBounds::Windowed(bounds)) = options.window_bounds else {
                panic!("missing fallback frame")
            };
            assert_eq!(bounds.size, size(px(880.), px(540.)));
            assert!(bounds.left() >= visible.left() && bounds.right() <= visible.right());
            assert!(
                bounds.top() >= visible.top()
                    && bounds.bottom() + px(old.title_bar) <= visible.bottom()
            );
            cx.global_mut::<Pending>().0.as_mut().unwrap().latest = Some(Placement {
                width: 880.,
                height: 540.,
                ..old
            });
            flush(cx);
            assert!(cx.global::<Pending>().0.is_none());
            assert_eq!(
                serde_json::from_slice::<Placement>(&fs::read(&path).unwrap())
                    .unwrap()
                    .width,
                880.
            );
            fs::write(&path, b"later edit").unwrap();
            flush(cx);
            assert_eq!(fs::read(path).unwrap(), b"later edit");
        });
    }

    #[test]
    fn save_round_trip_preserves_external_edits() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("窗口 位置.json");
        let mut state = Storage::load(path.clone()).unwrap();
        state.latest = Some(sample());
        state.save().unwrap();
        let mut state = Storage::load(path.clone()).unwrap();
        let saved: Placement = serde_json::from_slice(state.original.as_ref().unwrap()).unwrap();
        assert_eq!(saved.display, sample().display);
        state.latest = Some(Placement { x: 4., ..sample() });
        fs::write(&path, b"external").unwrap();
        assert_eq!(
            state.save().unwrap_err().kind(),
            io::ErrorKind::AlreadyExists
        );
        assert_eq!(fs::read(&path).unwrap(), b"external");
    }
}
