//! Estado de la aplicación, comandos y lógica (independiente del dibujado).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui;

use crate::claude::{self, Install, ProcessScanner};
use crate::config::Config;
use crate::registry;
use crate::tray::Tray;
use crate::winapi;

pub const WINDOW_W: f32 = 380.0;
const EDIT_H: f32 = 560.0;
const SETTINGS_H: f32 = 600.0;

/// Altura de la ventana en la vista de lista: compacta, crece con las cuentas.
pub fn list_height(profiles: usize) -> f32 {
    (210.0 + 72.0 * profiles.max(1) as f32).clamp(330.0, 600.0)
}

pub fn view_height(view: &View, profiles: usize) -> f32 {
    match view {
        View::List => list_height(profiles),
        View::Edit(_) => EDIT_H,
        View::Settings => SETTINGS_H,
    }
}

/// Mensajes hacia el hilo principal (desde la bandeja, hilos de trabajo y
/// otras instancias).
pub enum Cmd {
    /// Mostrar la ventana; `anchor` es la posición (px físicos) del icono
    /// de la bandeja para colocar la ventana encima.
    Show { anchor: Option<(f64, f64)> },
    Toggle { anchor: Option<(f64, f64)> },
    Launch(String),
    CloseClaude,
    Quit,
    Reload,
    Detected(Option<Install>),
    Running(HashMap<String, u32>),
    Toast(String, bool),
    LaunchFinished(String),
    ProtocolBackup(String),
}

#[derive(Clone, PartialEq)]
pub enum View {
    List,
    Edit(String),
    Settings,
}

pub struct Toast {
    pub text: String,
    pub error: bool,
    pub until: Instant,
}

/// Estado compartido con el hilo monitor.
pub struct Shared {
    pub cfg: Config,
    pub install: Option<Install>,
}

pub struct SwitcherApp {
    pub cfg: Config,
    pub install: Option<Install>,
    pub detecting: bool,
    pub running: HashMap<String, u32>,
    pub view: View,
    pub toast: Option<Toast>,
    /// Cuenta que se está abriendo ahora mismo (para mostrar actividad).
    pub busy: Option<(String, Instant)>,
    pub autostart: bool,
    pub confirm_delete: bool,
    pub override_buf: String,
    pub logo: Option<egui::TextureHandle>,
    /// Altura actual de la ventana (cambia según la vista).
    pub height: f32,
    pub self_exe: PathBuf,

    shared: Arc<Mutex<Shared>>,
    tx: Sender<Cmd>,
    rx: Receiver<Cmd>,
    tray: Option<Tray>,
    hwnd: isize,
    visible: bool,
    pending_focus: bool,
    quitting: bool,
    ctx: egui::Context,
}

impl SwitcherApp {
    pub fn new(cc: &eframe::CreationContext<'_>, start_hidden: bool) -> Self {
        let ctx = cc.egui_ctx.clone();
        crate::ui::install_theme(&ctx);

        let hwnd = window_hwnd(cc);
        let cfg = Config::load();
        let (tx, rx) = channel();
        let self_exe = std::env::current_exe().unwrap_or_default();

        let tray = match Tray::new(tx.clone(), ctx.clone()) {
            Ok(t) => Some(t),
            Err(e) => {
                if cfg!(windows) {
                    let _ = tx.send(Cmd::Toast(format!("Sin icono de bandeja: {e}"), true));
                }
                None
            }
        };

        let shared = Arc::new(Mutex::new(Shared {
            cfg: cfg.clone(),
            install: None,
        }));

        // Otras instancias pueden pedirnos mostrarnos o recargar la config.
        {
            let tx = tx.clone();
            let ctx = ctx.clone();
            winapi::listen_event(winapi::SHOW_EVENT, move || {
                let _ = tx.send(Cmd::Show { anchor: None });
                ctx.request_repaint();
            });
        }
        {
            let tx = tx.clone();
            let ctx = ctx.clone();
            winapi::listen_event(winapi::RELOAD_EVENT, move || {
                let _ = tx.send(Cmd::Reload);
                ctx.request_repaint();
            });
        }

        spawn_monitor(shared.clone(), tx.clone(), ctx.clone(), self_exe.clone());

        let cfg_len = cfg.profiles.len();
        let mut app = Self {
            override_buf: cfg
                .settings
                .claude_exe_override
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_default(),
            cfg,
            install: None,
            detecting: false,
            running: HashMap::new(),
            view: View::List,
            toast: None,
            busy: None,
            autostart: registry::autostart_enabled(),
            confirm_delete: false,
            logo: None,
            height: list_height(cfg_len),
            self_exe,
            shared,
            tx,
            rx,
            tray,
            hwnd,
            visible: !start_hidden,
            pending_focus: !start_hidden,
            quitting: false,
            ctx,
        };
        app.redetect();
        app.sync();
        #[cfg(not(windows))]
        match std::env::var("CS_PREVIEW_VIEW").as_deref() {
            Ok("settings") => app.view = View::Settings,
            Ok("edit") => app.view = View::Edit(app.cfg.profiles[1].id.clone()),
            _ => {}
        }
        app
    }

    // ------------------------------------------------------------------
    // Acciones
    // ------------------------------------------------------------------

    pub fn redetect(&mut self) {
        self.detecting = true;
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        let override_exe = self.cfg.settings.claude_exe_override.clone();
        std::thread::spawn(move || {
            let found = claude::detect(override_exe.as_deref());
            let _ = tx.send(Cmd::Detected(found));
            ctx.request_repaint();
        });
    }

    pub fn launch(&mut self, id: &str) {
        let Some(profile) = self.cfg.profile(id).cloned() else {
            return;
        };
        let Some(install) = self.install.clone() else {
            self.notify(
                if self.detecting {
                    "Aún buscando Claude Desktop…"
                } else {
                    "No se encontró Claude Desktop. Indica la ruta en Ajustes."
                },
                true,
            );
            return;
        };
        if self.busy.is_some() {
            return;
        }

        self.cfg.active = Some(profile.id.clone());
        self.save();
        self.busy = Some((profile.id.clone(), Instant::now()));

        let cfg = self.cfg.clone();
        let close_others = self.cfg.settings.close_others_on_switch;
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let msg = match claude::switch_to(&install, &cfg, &profile, close_others) {
                Ok(text) => Cmd::Toast(text, false),
                Err(e) => Cmd::Toast(format!("Error: {e:#}"), true),
            };
            let _ = tx.send(msg);
            let _ = tx.send(Cmd::LaunchFinished(profile.id.clone()));
            ctx.request_repaint();
        });

        if self.cfg.settings.hide_after_launch {
            self.hide();
        }
    }

    pub fn close_claude(&mut self) {
        let Some(install) = self.install.clone() else { return };
        let cfg = self.cfg.clone();
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let n = claude::close_all(&install, &cfg);
            let text = if n == 0 {
                "Claude no estaba abierto".to_string()
            } else {
                "Claude cerrado".to_string()
            };
            let _ = tx.send(Cmd::Toast(text, false));
            ctx.request_repaint();
        });
    }

    pub fn add_profile(&mut self) {
        let id = self.cfg.new_profile();
        self.save();
        self.view = View::Edit(id);
    }

    pub fn delete_profile(&mut self, id: &str) {
        self.cfg.profiles.retain(|p| p.id != id);
        if self.cfg.active.as_deref() == Some(id) {
            self.cfg.active = None;
        }
        self.save();
        self.view = View::List;
        self.notify("Cuenta eliminada (sus datos siguen en disco)", false);
    }

    pub fn set_route_deep_links(&mut self, enabled: bool) {
        let result = if enabled {
            registry::route_protocol(&self.self_exe).map(|prev| {
                if prev.is_some() {
                    self.cfg.settings.protocol_backup = prev;
                }
            })
        } else {
            registry::restore_protocol(&self.self_exe, self.cfg.settings.protocol_backup.as_deref())
        };
        match result {
            Ok(()) => {
                self.cfg.settings.route_deep_links = enabled;
                self.save();
            }
            Err(e) => self.notify(&format!("No se pudo cambiar claude://: {e:#}"), true),
        }
    }

    pub fn set_autostart(&mut self, enabled: bool) {
        match registry::set_autostart(&self.self_exe, enabled) {
            Ok(()) => self.autostart = enabled,
            Err(e) => self.notify(&format!("No se pudo cambiar el inicio: {e:#}"), true),
        }
    }

    pub fn apply_override(&mut self) {
        let text = self.override_buf.trim().trim_matches('"');
        self.cfg.settings.claude_exe_override = if text.is_empty() {
            None
        } else {
            let p = PathBuf::from(text);
            if !p.is_file() {
                self.notify("Esa ruta no existe", true);
                return;
            }
            Some(p)
        };
        self.save();
        self.redetect();
    }

    pub fn open_folder(&mut self, path: PathBuf) {
        let _ = std::fs::create_dir_all(&path);
        let _ = std::process::Command::new("explorer.exe").arg(&path).spawn();
    }

    pub fn notify(&mut self, text: &str, error: bool) {
        self.toast = Some(Toast {
            text: text.to_string(),
            error,
            until: Instant::now() + Duration::from_secs(if error { 6 } else { 3 }),
        });
        self.ctx.request_repaint_after(Duration::from_secs(if error { 6 } else { 3 }));
    }

    /// Guarda la configuración y la propaga al monitor y a la bandeja.
    pub fn save(&mut self) {
        if let Err(e) = self.cfg.save() {
            self.notify(&format!("No se pudo guardar: {e:#}"), true);
        }
        self.sync();
    }

    fn sync(&mut self) {
        if let Ok(mut s) = self.shared.lock() {
            s.cfg = self.cfg.clone();
            s.install = self.install.clone();
        }
        if let Some(t) = &mut self.tray {
            t.update(&self.cfg, &self.running);
        }
    }

    // ------------------------------------------------------------------
    // Ventana
    // ------------------------------------------------------------------

    pub fn show(&mut self, anchor: Option<(f64, f64)>) {
        if let Some((x, y)) = anchor {
            let ppp = self.ctx.pixels_per_point().max(0.5) as f64;
            let (x, y) = (x / ppp, y / ppp);
            let w = WINDOW_W as f64;
            let h = self.height as f64;
            let px = (x - w / 2.0).max(8.0);
            // Encima de la barra de tareas; si no cabe (barra arriba), debajo.
            let py = if y - h - 24.0 > 0.0 { y - h - 24.0 } else { y + 24.0 };
            self.ctx
                .send_viewport_cmd(egui::ViewportCommand::OuterPosition(egui::pos2(px as f32, py as f32)));
        }
        self.ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
        self.ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        self.visible = true;
        self.pending_focus = true;
        self.ctx.request_repaint();
    }

    pub fn hide(&mut self) {
        self.ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
        self.visible = false;
        self.confirm_delete = false;
        if matches!(self.view, View::Edit(_)) {
            self.view = View::List;
        }
    }

    pub fn quit(&mut self) {
        self.quitting = true;
        self.ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
        self.ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    pub fn minimize(&mut self) {
        // Un launcher de bandeja se "minimiza" ocultándose.
        self.hide();
    }

    // ------------------------------------------------------------------
    // Bucle de lógica (también corre con la ventana oculta)
    // ------------------------------------------------------------------

    fn process_commands(&mut self) {
        while let Ok(cmd) = self.rx.try_recv() {
            match cmd {
                Cmd::Show { anchor } => self.show(anchor),
                Cmd::Toggle { anchor } => {
                    if self.visible {
                        self.hide();
                    } else {
                        self.show(anchor);
                    }
                }
                Cmd::Launch(id) => {
                    if let Some(t) = &mut self.tray {
                        t.invalidate();
                    }
                    self.launch(&id);
                }
                Cmd::CloseClaude => self.close_claude(),
                Cmd::Quit => self.quit(),
                Cmd::Reload => {
                    let fresh = Config::load();
                    if fresh != self.cfg {
                        self.cfg = fresh;
                        self.sync();
                    }
                }
                Cmd::Detected(found) => {
                    self.detecting = false;
                    if found.is_none() {
                        self.notify("No se encontró Claude Desktop", true);
                    }
                    self.install = found;
                    self.sync();
                }
                Cmd::Running(map) => {
                    self.running = map;
                    self.sync();
                }
                Cmd::Toast(text, error) => self.notify(&text, error),
                Cmd::LaunchFinished(id) => {
                    if self.busy.as_ref().is_some_and(|(b, _)| *b == id) {
                        self.busy = None;
                    }
                }
                Cmd::ProtocolBackup(prev) => {
                    if self.cfg.settings.protocol_backup.as_deref() != Some(prev.as_str()) {
                        self.cfg.settings.protocol_backup = Some(prev);
                        self.save();
                    }
                }
            }
        }
    }

    pub fn take_pending_focus(&mut self) {
        if self.pending_focus {
            self.pending_focus = false;
            winapi::focus_window(self.hwnd);
        }
    }

    pub fn tx(&self) -> &Sender<Cmd> {
        &self.tx
    }
}

impl eframe::App for SwitcherApp {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.process_commands();

        if ctx.input(|i| i.viewport().close_requested()) && !self.quitting {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.hide();
        }

        if let Some(t) = &self.toast
            && Instant::now() > t.until
        {
            self.toast = None;
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        crate::ui::draw(self, ui);
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0]
    }

    fn persist_egui_memory(&self) -> bool {
        false
    }
}

fn window_hwnd(cc: &eframe::CreationContext<'_>) -> isize {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match cc.window_handle().map(|h| h.as_raw()) {
        Ok(RawWindowHandle::Win32(h)) => h.hwnd.get(),
        _ => 0,
    }
}

/// Hilo que vigila qué cuentas tienen Claude abierto y mantiene el
/// enrutado de `claude://` (Claude lo reescribe al arrancar).
fn spawn_monitor(shared: Arc<Mutex<Shared>>, tx: Sender<Cmd>, ctx: egui::Context, self_exe: PathBuf) {
    std::thread::Builder::new()
        .name("monitor".into())
        .spawn(move || {
            let mut scanner = ProcessScanner::new();
            let mut last: Option<HashMap<String, u32>> = None;
            loop {
                let snapshot = shared
                    .lock()
                    .ok()
                    .map(|s| (s.cfg.clone(), s.install.clone()));
                if let Some((cfg, install)) = snapshot {
                    if let Some(install) = &install {
                        let procs = scanner.scan(install, &cfg);
                        let map = ProcessScanner::running_profiles(&procs);
                        if last.as_ref() != Some(&map) {
                            last = Some(map.clone());
                            let _ = tx.send(Cmd::Running(map));
                            ctx.request_repaint();
                        }
                    }
                    if cfg.settings.route_deep_links
                        && !registry::is_routed(&self_exe)
                        && let Ok(Some(prev)) = registry::route_protocol(&self_exe)
                    {
                        let _ = tx.send(Cmd::ProtocolBackup(prev));
                        ctx.request_repaint();
                    }
                }
                std::thread::sleep(Duration::from_millis(1500));
            }
        })
        .ok();
}
