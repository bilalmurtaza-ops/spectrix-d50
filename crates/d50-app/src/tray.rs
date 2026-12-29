//! Windows system tray icon and lightweight context menu.

use crate::assets;
use std::sync::Arc;
use tray_icon::menu::{Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder, TrayIconEvent};

/// Events routed into the `tao` main event loop from tray clicks, IPC, timers, or secondary launch.
#[derive(Debug)]
pub enum AppEvent {
    TrayIcon(TrayIconEvent),
    Menu(MenuEvent),
    Ipc(String),
    PreviewTick,
    ShowFromSecondaryLaunch,
}

/// Container holding the active tray icon and menu item IDs.
pub struct TrayController {
    _tray: TrayIcon,
    pub show_id: MenuId,
    pub off_id: MenuId,
    pub flash_id: MenuId,
    pub quit_id: MenuId,
}

impl TrayController {
    /// Creates the Windows notification area icon and menu, routing events to `proxy`.
    pub fn build(proxy: tao::event_loop::EventLoopProxy<AppEvent>) -> Result<Self, String> {
        let proxy_tray = proxy.clone();
        TrayIconEvent::set_event_handler(Some(move |evt| {
            let _ = proxy_tray.send_event(AppEvent::TrayIcon(evt));
        }));

        MenuEvent::set_event_handler(Some(Arc::new(move |evt| {
            let _ = proxy.send_event(AppEvent::Menu(evt));
        })));

        let menu = Menu::new();
        let show_item = MenuItem::new("Show SPECTRIX D50", true, None);
        let off_item = MenuItem::new("Turn LEDs Off", true, None);
        let flash_item = MenuItem::new("Save to RAM Flash", true, None);
        let quit_item = MenuItem::new("Quit", true, None);

        let show_id = show_item.id().clone();
        let off_id = off_item.id().clone();
        let flash_id = flash_item.id().clone();
        let quit_id = quit_item.id().clone();

        menu.append(&show_item).map_err(|e| e.to_string())?;
        menu.append(&PredefinedMenuItem::separator())
            .map_err(|e| e.to_string())?;
        menu.append(&off_item).map_err(|e| e.to_string())?;
        menu.append(&flash_item).map_err(|e| e.to_string())?;
        menu.append(&PredefinedMenuItem::separator())
            .map_err(|e| e.to_string())?;
        menu.append(&quit_item).map_err(|e| e.to_string())?;

        let rgba = assets::generate_app_icon_rgba(32);
        let icon = Icon::from_rgba(rgba, 32, 32).map_err(|e| e.to_string())?;

        let tray = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip("SPECTRIX D50 Controller")
            .with_icon(icon)
            .build()
            .map_err(|e| format!("TrayIconBuilder failed: {e}"))?;

        Ok(Self {
            _tray: tray,
            show_id,
            off_id,
            flash_id,
            quit_id,
        })
    }
}
