#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![deny(unsafe_op_in_unsafe_fn)]

//! Ultra-lightweight controller for ADATA XPG SPECTRIX D50 DDR4 RGB RAM.

mod assets;
mod autostart;
mod cli;
mod ipc;
mod tray;
mod window;

use clap::Parser;
use cli::{run_cli, CliArgs};
use d50_hal::BackendKind;
use ipc::{handle_ipc_message, AppRuntime, WindowAction};
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::Duration;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy};
use tray::{AppEvent, TrayController};
use tray_icon::{MouseButton, MouseButtonState, TrayIconEvent};
use window::UiSession;
use windows_sys::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE, WAIT_OBJECT_0,
};
use windows_sys::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
use windows_sys::Win32::System::Threading::{
    CreateEventW, CreateMutexW, SetEvent, WaitForSingleObject, INFINITE,
};

const INSTANCE_MUTEX_NAME: &str = "Local\\SpectrixD50Controller_SingleInstance\0";
const SHOW_EVENT_NAME: &str = "Local\\SpectrixD50Controller_ShowEvent\0";

struct HandleGuard(HANDLE);

// SAFETY: Win32 mutex/event handles may be closed safely on drop.
unsafe impl Send for HandleGuard {}

impl Drop for HandleGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: Valid Win32 kernel handle created in this process.
            unsafe { CloseHandle(self.0) };
        }
    }
}

fn main() -> ExitCode {
    if should_attach_parent_console() {
        // SAFETY: Best-effort attach to launching terminal console so `--help` / CLI output displays.
        unsafe {
            let _ = AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }

    init_logging();

    let args = CliArgs::parse();
    if args.is_headless_command() {
        return run_cli(&args);
    }

    run_desktop_app(&args)
}

fn should_attach_parent_console() -> bool {
    std::env::args_os()
        .skip(1)
        .any(|a| a.to_string_lossy() != "--minimized")
}

fn init_logging() {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("warn"));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .without_time()
        .try_init();
}

fn acquire_single_instance() -> Option<(HandleGuard, HandleGuard)> {
    let mutex_wide: Vec<u16> = INSTANCE_MUTEX_NAME.encode_utf16().collect();
    // SAFETY: `mutex_wide` is NUL-terminated UTF-16.
    let mutex = unsafe { CreateMutexW(std::ptr::null(), 0, mutex_wide.as_ptr()) };
    if mutex.is_null() {
        return None;
    }
    // SAFETY: Reads immediate error code of `CreateMutexW`.
    let already_exists = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;

    let event_wide: Vec<u16> = SHOW_EVENT_NAME.encode_utf16().collect();
    // SAFETY: Auto-reset unnamed-security event used to wake the running tray instance.
    let event = unsafe { CreateEventW(std::ptr::null(), 0, 0, event_wide.as_ptr()) };

    if already_exists {
        if !event.is_null() {
            // SAFETY: Wakes the already-running instance's listener thread to show its GUI.
            unsafe {
                let _ = SetEvent(event);
                CloseHandle(event);
            }
        }
        // SAFETY: Closing duplicate mutex reference before exiting cleanly.
        unsafe { CloseHandle(mutex) };
        return None;
    }

    Some((HandleGuard(mutex), HandleGuard(event)))
}

fn run_desktop_app(args: &CliArgs) -> ExitCode {
    let Some((_instance_mutex, show_event)) = acquire_single_instance() else {
        return ExitCode::SUCCESS;
    };

    let backend_override = args.backend.map(BackendKind::from);
    let mut runtime = match AppRuntime::initialize(backend_override) {
        Ok(rt) => rt,
        Err(err) => {
            tracing::error!("initialization failed: {err}");
            return ExitCode::FAILURE;
        }
    };

    let event_loop = EventLoopBuilder::<AppEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();

    let tray = match TrayController::build(proxy.clone()) {
        Ok(t) => t,
        Err(err) => {
            tracing::error!("system tray initialization failed: {err}");
            return ExitCode::FAILURE;
        }
    };

    let app_running = Arc::new(AtomicBool::new(true));
    spawn_wakeup_listener(show_event, Arc::clone(&app_running), proxy.clone());

    let ui_visible = Arc::new(AtomicBool::new(false));
    let preview_wake = Arc::new((Mutex::new(()), Condvar::new()));
    spawn_preview_ticker(
        Arc::clone(&app_running),
        Arc::clone(&ui_visible),
        Arc::clone(&runtime.preview_active),
        Arc::clone(&preview_wake),
        proxy.clone(),
    );

    let start_hidden = args.minimized || runtime.settings.start_minimized;
    let mut ui_session: Option<UiSession> = if start_hidden {
        None
    } else {
        match UiSession::create(&event_loop, proxy.clone()) {
            Ok(session) => {
                ui_visible.store(true, Ordering::SeqCst);
                preview_wake.1.notify_all();
                Some(session)
            }
            Err(err) => {
                tracing::error!("WebView2 launch failed (continuing in tray): {err}");
                None
            }
        }
    };

    event_loop.run(move |event, target, control_flow| {
        *control_flow = ControlFlow::Wait;

        match event {
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                // Closing window destroys WebView2 completely while keeping lighting + tray running.
                ui_session = None;
                ui_visible.store(false, Ordering::SeqCst);
                preview_wake.1.notify_all();
            }
            Event::UserEvent(app_evt) => match app_evt {
                AppEvent::TrayIcon(evt) if is_tray_open_click(&evt) => {
                    show_or_create_ui(&mut ui_session, &ui_visible, &preview_wake, target, &proxy);
                }
                AppEvent::ShowFromSecondaryLaunch => {
                    show_or_create_ui(&mut ui_session, &ui_visible, &preview_wake, target, &proxy);
                }
                AppEvent::TrayIcon(_) => {}
                AppEvent::Menu(menu_evt) => {
                    if menu_evt.id == tray.show_id {
                        show_or_create_ui(
                            &mut ui_session,
                            &ui_visible,
                            &preview_wake,
                            target,
                            &proxy,
                        );
                    } else if menu_evt.id == tray.off_id {
                        if let Err(err) = runtime.turn_off() {
                            tracing::warn!("tray turn-off failed: {err}");
                        }
                        preview_wake.1.notify_all();
                    } else if menu_evt.id == tray.flash_id {
                        if let Err(err) = runtime.engine.save_flash() {
                            tracing::warn!("tray flash save failed: {err}");
                        }
                    } else if menu_evt.id == tray.quit_id {
                        app_running.store(false, Ordering::SeqCst);
                        ui_visible.store(false, Ordering::SeqCst);
                        preview_wake.1.notify_all();
                        ui_session = None;
                        *control_flow = ControlFlow::Exit;
                    }
                }
                AppEvent::Ipc(raw) => {
                    let (reply_js, win_action) = handle_ipc_message(&mut runtime, &raw);
                    preview_wake.1.notify_all();
                    if let (Some(js), Some(session)) = (reply_js, ui_session.as_ref()) {
                        session.eval_js(&js);
                    }
                    if let Some(action) = win_action {
                        match action {
                            WindowAction::StartDrag => {
                                if let Some(session) = ui_session.as_ref() {
                                    let _ = session.window.drag_window();
                                }
                            }
                            WindowAction::Minimize => {
                                if let Some(session) = ui_session.as_ref() {
                                    session.window.set_minimized(true);
                                }
                            }
                            WindowAction::CloseToTray => {
                                ui_session = None;
                                ui_visible.store(false, Ordering::SeqCst);
                                preview_wake.1.notify_all();
                            }
                        }
                    }
                }
                AppEvent::PreviewTick => {
                    if let Some(session) = ui_session.as_ref() {
                        if let Some(js) = runtime.preview_push_script() {
                            session.eval_js(&js);
                        }
                    }
                }
            },
            _ => {}
        }
    });
}

fn show_or_create_ui(
    ui_session: &mut Option<UiSession>,
    ui_visible: &AtomicBool,
    preview_wake: &(Mutex<()>, Condvar),
    target: &tao::event_loop::EventLoopWindowTarget<AppEvent>,
    proxy: &EventLoopProxy<AppEvent>,
) {
    if let Some(session) = ui_session.as_ref() {
        session.focus();
        return;
    }
    match UiSession::create(target, proxy.clone()) {
        Ok(session) => {
            ui_visible.store(true, Ordering::SeqCst);
            preview_wake.1.notify_all();
            *ui_session = Some(session);
        }
        Err(err) => {
            tracing::error!("failed to recreate WebView2 session: {err}");
        }
    }
}

fn spawn_wakeup_listener(
    show_event: HandleGuard,
    running: Arc<AtomicBool>,
    proxy: EventLoopProxy<AppEvent>,
) {
    if show_event.0.is_null() {
        return;
    }
    let _ = thread::Builder::new()
        .name("d50-wakeup".to_string())
        .spawn(move || {
            let guard = show_event;
            while running.load(Ordering::Relaxed) {
                // SAFETY: `guard.0` is an auto-reset Win32 event owned by this thread until exit.
                let wait = unsafe { WaitForSingleObject(guard.0, INFINITE) };
                if wait == WAIT_OBJECT_0 && running.load(Ordering::Relaxed) {
                    let _ = proxy.send_event(AppEvent::ShowFromSecondaryLaunch);
                } else {
                    break;
                }
            }
        });
}

fn spawn_preview_ticker(
    running: Arc<AtomicBool>,
    ui_visible: Arc<AtomicBool>,
    preview_active: Arc<AtomicBool>,
    wake: Arc<(Mutex<()>, Condvar)>,
    proxy: EventLoopProxy<AppEvent>,
) {
    let _ = thread::Builder::new()
        .name("d50-preview-tick".to_string())
        .spawn(move || {
            let (lock, cvar) = &*wake;
            let mut guard = match lock.lock() {
                Ok(g) => g,
                Err(e) => e.into_inner(),
            };
            while running.load(Ordering::Relaxed) {
                while running.load(Ordering::Relaxed)
                    && !(ui_visible.load(Ordering::Relaxed)
                        && preview_active.load(Ordering::Relaxed))
                {
                    guard = match cvar.wait(guard) {
                        Ok(g) => g,
                        Err(e) => e.into_inner(),
                    };
                }
                if !running.load(Ordering::Relaxed) {
                    break;
                }
                let _ = proxy.send_event(AppEvent::PreviewTick);
                let (next_g, _) = match cvar.wait_timeout(guard, Duration::from_millis(45)) {
                    Ok(res) => res,
                    Err(e) => e.into_inner(),
                };
                guard = next_g;
            }
        });
}

fn is_tray_open_click(evt: &TrayIconEvent) -> bool {
    matches!(
        evt,
        TrayIconEvent::Click {
            button: MouseButton::Left,
            button_state: MouseButtonState::Up,
            ..
        } | TrayIconEvent::DoubleClick {
            button: MouseButton::Left,
            ..
        }
    )
}
