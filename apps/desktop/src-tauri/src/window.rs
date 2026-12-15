//! The main window draws its own title bar. What stays native is per platform:
//! traffic lights on macOS, shadow and snapping on Windows, shadow and resize
//! borders on Linux with Wayland.

use serde::Serialize;
use tauri::{App, Manager, WebviewWindowBuilder};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
// macOS draws its own buttons, so only the tests build these there.
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub enum Control {
    Minimize,
    Maximize,
    Close,
}

/// What the title bar has to draw, and where.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Chrome {
    platform: &'static str,
    left: Vec<Control>,
    right: Vec<Control>,
    /// The window is transparent, so the page can round its own corners.
    rounded: bool,
}

pub fn open(app: &App) -> Result<(), Box<dyn std::error::Error>> {
    // First, so the page never asks for it before it exists.
    app.manage(chrome());
    let config = app.config().app.windows.first().ok_or("missing window")?;
    let builder = WebviewWindowBuilder::from_config(app.handle(), config)?;

    #[cfg(target_os = "macos")]
    builder
        .title_bar_style(tauri::TitleBarStyle::Overlay)
        .hidden_title(true)
        .traffic_light_position(tauri::LogicalPosition::new(14.0, 19.0))
        .build()?;

    #[cfg(windows)]
    builder.decorations(false).shadow(true).build()?;

    #[cfg(not(any(target_os = "macos", windows)))]
    {
        use gtk::prelude::*;

        let window = builder.decorations(false).transparent(true).build()?;
        let toplevel = window.gtk_window()?;
        if toplevel.display().backend().is_wayland() {
            // tao leaves an empty title bar here. Turning decorations back on
            // adds only the shadow and the resize borders around it.
            toplevel.set_decorated(true);
            // Themes round only the top corners; the page rounds all four.
            let style = gtk::CssProvider::new();
            style.load_from_data(
                b"window.csd:not(.maximized):not(.fullscreen) decoration { border-radius: 10px; }",
            )?;
            if let Some(screen) = GtkWindowExt::screen(&toplevel) {
                gtk::StyleContext::add_provider_for_screen(
                    &screen,
                    &style,
                    gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
                );
            }
        }
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn chrome() -> Chrome {
    Chrome {
        platform: "macos",
        left: Vec::new(),
        right: Vec::new(),
        rounded: false,
    }
}

#[cfg(windows)]
fn chrome() -> Chrome {
    Chrome {
        platform: "windows",
        left: Vec::new(),
        right: vec![Control::Minimize, Control::Maximize, Control::Close],
        rounded: false,
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
fn chrome() -> Chrome {
    use gtk::prelude::*;

    let layout = gtk::Settings::default()
        .and_then(|settings| settings.property::<Option<String>>("gtk-decoration-layout"));
    let (left, right) = parse_layout(layout.as_deref().unwrap_or(DEFAULT_LAYOUT));
    Chrome {
        platform: "linux",
        left,
        right,
        rounded: gtk::gdk::Screen::default().is_some_and(|screen| screen.is_composited()),
    }
}

#[cfg(any(test, not(any(target_os = "macos", windows))))]
const DEFAULT_LAYOUT: &str = "menu:minimize,maximize,close";

/// Reads GTK's `left:right` list of buttons. Close is always offered: a window
/// without any button would have no visible way out.
#[cfg(any(test, not(any(target_os = "macos", windows))))]
fn parse_layout(layout: &str) -> (Vec<Control>, Vec<Control>) {
    let side = |names: &str| -> Vec<Control> {
        names
            .split(',')
            .filter_map(|name| match name.trim() {
                "minimize" => Some(Control::Minimize),
                "maximize" => Some(Control::Maximize),
                "close" => Some(Control::Close),
                _ => None,
            })
            .collect()
    };
    let (left, right) = layout.split_once(':').unwrap_or((layout, ""));
    let (left, mut right) = (side(left), side(right));
    if !left.contains(&Control::Close) && !right.contains(&Control::Close) {
        right.push(Control::Close);
    }
    (left, right)
}

#[tauri::command]
pub fn window_chrome(chrome: tauri::State<'_, Chrome>) -> Chrome {
    chrome.inner().clone()
}

#[cfg(test)]
mod tests {
    use super::{Control::*, *};

    #[test]
    fn button_layouts() {
        assert_eq!(
            parse_layout(DEFAULT_LAYOUT),
            (vec![], vec![Minimize, Maximize, Close])
        );
        assert_eq!(
            parse_layout("close,minimize,maximize:"),
            (vec![Close, Minimize, Maximize], vec![])
        );
        assert_eq!(parse_layout("appmenu:"), (vec![], vec![Close]));
        assert_eq!(parse_layout(""), (vec![], vec![Close]));
    }
}
