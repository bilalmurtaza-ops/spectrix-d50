//! On-demand WebView2 GUI session (`1200x768` frameless dark window).
//!
//! Dropping `UiSession` when closed to the tray completely tears down the WebView2
//! child processes so idle RAM remains in single-digit megabytes.

use crate::assets;
use crate::tray::AppEvent;
use std::borrow::Cow;
use std::path::PathBuf;
use tao::dpi::LogicalSize;
use tao::event_loop::{EventLoopProxy, EventLoopWindowTarget};
use tao::window::{Icon, Window, WindowBuilder};
use wry::http::{header::CONTENT_TYPE, Response};
use wry::{WebContext, WebView, WebViewBuilder};

/// Live GUI window + embedded WebView2 controller.
pub struct UiSession {
    pub window: Window,
    pub webview: WebView,
    _web_context: WebContext,
}

impl UiSession {
    /// Creates and presents the frameless `1200x768` SPECTRIX D50 interface.
    pub fn create(
        target: &EventLoopWindowTarget<AppEvent>,
        proxy: EventLoopProxy<AppEvent>,
    ) -> Result<Self, String> {
        let rgba = assets::generate_app_icon_rgba(32);
        let icon = Icon::from_rgba(rgba, 32, 32).map_err(|e| e.to_string())?;

        let window = WindowBuilder::new()
            .with_title("SPECTRIX D50 Controller")
            .with_inner_size(LogicalSize::new(1200.0_f64, 768.0_f64))
            .with_resizable(false)
            .with_decorations(false)
            .with_window_icon(Some(icon))
            .build(target)
            .map_err(|e| format!("failed to build window: {e}"))?;

        let data_dir = webview_data_dir();
        let _ = std::fs::create_dir_all(&data_dir);
        let mut web_context = WebContext::new(Some(data_dir));

        let webview = WebViewBuilder::new_with_web_context(&mut web_context)
            .with_background_color((0, 0, 0, 255))
            .with_devtools(cfg!(debug_assertions))
            .with_custom_protocol("d50".into(), |_id, req| {
                let path = req.uri().path();
                let (mime, body, status) = assets::serve_asset(path);
                Response::builder()
                    .status(status)
                    .header(CONTENT_TYPE, mime)
                    .body(Cow::Borrowed(body))
                    .unwrap_or_else(|_| Response::new(Cow::Borrowed(b"" as &[u8])))
            })
            .with_ipc_handler(move |req| {
                let _ = proxy.send_event(AppEvent::Ipc(req.into_body()));
            })
            .with_url("d50://localhost/")
            .build(&window)
            .map_err(|e| format!("failed to initialize WebView2: {e}"))?;

        Ok(Self {
            window,
            webview,
            _web_context: web_context,
        })
    }

    /// Evaluates a safe host-generated JavaScript snippet inside the WebView.
    pub fn eval_js(&self, js: &str) {
        if let Err(err) = self.webview.evaluate_script(js) {
            tracing::warn!("WebView2 evaluate_script failed: {err}");
        }
    }

    /// Brings an existing minimized/unfocused window back to the foreground.
    pub fn focus(&self) {
        self.window.set_minimized(false);
        self.window.set_visible(true);
        self.window.set_focus();
    }
}

fn webview_data_dir() -> PathBuf {
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        return PathBuf::from(local)
            .join("SpectrixD50")
            .join("webview2");
    }
    std::env::temp_dir().join("SpectrixD50-webview2")
}
