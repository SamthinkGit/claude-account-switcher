//! Claude Switcher: launcher minimalista para usar Claude Desktop con varias
//! cuentas en Windows, con icono en la bandeja para cambiar rápido.
//!
//! Uso:
//!   claude-switcher                 abre el launcher
//!   claude-switcher --tray          arranca oculto en la bandeja
//!   claude-switcher --startup       arranque con Windows: abre las cuentas elegidas en Ajustes
//!   claude-switcher --launch <cuenta>   abre una cuenta (id, nombre o número)
//!   claude-switcher --open-url <url>    reenvía un enlace claude:// a la cuenta activa

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
#![cfg_attr(not(windows), allow(dead_code))]

mod app;
mod claude;
mod config;
mod icon_gen;
mod ui;

#[cfg(windows)]
mod registry;
#[cfg(windows)]
mod tray;
#[cfg(windows)]
mod winapi;

#[cfg(not(windows))]
mod stub;
#[cfg(not(windows))]
use stub::{registry, tray, winapi};

#[derive(Debug, PartialEq)]
enum Mode {
    Gui { hidden: bool },
    /// Lanzado por Windows al iniciar sesión.
    Startup,
    Launch(String),
    OpenUrl(String),
    Help,
}

fn parse_args(args: &[String]) -> Mode {
    let mut iter = args.iter();
    let mut hidden = false;
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--tray" | "--hidden" | "--minimized" => hidden = true,
            "--startup" => return Mode::Startup,
            "--launch" | "-l" => {
                return match iter.next() {
                    Some(v) => Mode::Launch(v.clone()),
                    None => Mode::Help,
                };
            }
            "--open-url" => {
                return match iter.next() {
                    Some(v) => Mode::OpenUrl(v.clone()),
                    None => Mode::Help,
                };
            }
            "--help" | "-h" | "/?" => return Mode::Help,
            // Windows puede pasarnos el enlace directamente.
            other if other.starts_with("claude://") => return Mode::OpenUrl(other.to_string()),
            _ => {}
        }
    }
    Mode::Gui { hidden }
}

const HELP: &str = "Claude Switcher\n\n\
claude-switcher                    Abre el launcher\n\
claude-switcher --tray             Arranca oculto en la bandeja\n\
claude-switcher --startup          Como al iniciar Windows: abre las cuentas elegidas\n\
claude-switcher --launch <cuenta>  Abre una cuenta (id, nombre o número)\n\
claude-switcher --open-url <url>   Reenvía un enlace claude:// a la cuenta activa";

/// Fuera de Windows solo se abre una vista previa de la interfaz (útil para
/// desarrollar el diseño); no controla Claude Desktop.
#[cfg(not(windows))]
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if parse_args(&args) == Mode::Help {
        println!("{HELP}");
        return;
    }
    eprintln!("Claude Switcher solo funciona en Windows: abriendo vista previa de la interfaz.");
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("Claude Switcher (vista previa)")
            .with_inner_size([app::WINDOW_W, app::list_height(2)])
            .with_resizable(false)
            .with_decorations(false)
            .with_transparent(true),
        ..Default::default()
    };
    let _ = eframe::run_native(
        "Claude Switcher",
        options,
        Box::new(|cc| Ok(Box::new(app::SwitcherApp::new(cc, false, false)))),
    );
}

#[cfg(windows)]
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match parse_args(&args) {
        Mode::Gui { hidden } => run_gui(hidden, false),
        Mode::Startup => {
            let ask = config::Config::load().settings.startup == config::StartupMode::Ask;
            run_gui(!ask, true);
        }
        Mode::Launch(key) => cli_launch(&key),
        Mode::OpenUrl(url) => open_url(&url),
        Mode::Help => winapi::message_box("Claude Switcher", HELP, false),
    }
}

#[cfg(windows)]
fn run_gui(hidden: bool, at_startup: bool) {
    use eframe::egui;

    let Some(_guard) = winapi::SingleInstance::acquire() else {
        // Ya hay un launcher abierto: le pedimos que se muestre.
        if !hidden {
            winapi::signal_event(winapi::SHOW_EVENT);
        }
        return;
    };

    let icon_size = 64u32;
    let icon = egui::IconData {
        rgba: icon_gen::render_rgba(icon_size),
        width: icon_size,
        height: icon_size,
    };
    let viewport = egui::ViewportBuilder::default()
        .with_title("Claude Switcher")
        .with_app_id("ClaudeSwitcher")
        .with_inner_size([app::WINDOW_W, app::list_height(config::Config::load().profiles.len())])
        .with_resizable(false)
        .with_maximize_button(false)
        .with_decorations(false)
        .with_transparent(true)
        .with_visible(!hidden)
        .with_icon(std::sync::Arc::new(icon));

    let options = eframe::NativeOptions {
        viewport,
        centered: true,
        ..Default::default()
    };

    if let Err(e) = eframe::run_native(
        "Claude Switcher",
        options,
        Box::new(move |cc| Ok(Box::new(app::SwitcherApp::new(cc, hidden, at_startup)))),
    ) {
        winapi::message_box("Claude Switcher", &format!("No se pudo iniciar la interfaz:\n{e}"), true);
    }
}

#[cfg(windows)]
fn cli_launch(key: &str) {
    let cfg = config::Config::load();
    let Some(profile) = cfg.find(key).cloned() else {
        winapi::message_box("Claude Switcher", &format!("No existe la cuenta «{key}»."), true);
        return;
    };
    let Some(install) = claude::detect(cfg.settings.claude_exe_override.as_deref()) else {
        winapi::message_box("Claude Switcher", "No se encontró Claude Desktop.", true);
        return;
    };
    let keep: Option<&[String]> = cfg.settings.close_others_on_switch.then_some(&[]);
    match claude::switch_to(&install, &cfg, &profile, keep) {
        Ok(_) => {
            // El launcher puede haber guardado cambios mientras se abría.
            let mut cfg = config::Config::load();
            cfg.active = Some(profile.id.clone());
            let _ = cfg.save();
            winapi::signal_event(winapi::RELOAD_EVENT);
        }
        Err(e) => winapi::message_box("Claude Switcher", &format!("{e:#}"), true),
    }
}

#[cfg(windows)]
fn open_url(url: &str) {
    let mut cfg = config::Config::load();
    let Some(install) = claude::detect(cfg.settings.claude_exe_override.as_deref()) else {
        winapi::message_box("Claude Switcher", "No se encontró Claude Desktop.", true);
        return;
    };
    // Si la cuenta activa está cerrada pero hay otra abierta, el enlace es suyo.
    let procs = claude::ProcessScanner::new().scan(&install, &cfg);
    let running = claude::Running::from_processes(&procs);
    cfg.reconcile_active(|id| running.is_open(id));
    let Some(profile) = cfg.active_profile().cloned() else {
        return;
    };
    if let Err(e) = claude::launch(&install, &profile, Some(url)) {
        winapi::message_box("Claude Switcher", &format!("{e:#}"), true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn parses_modes() {
        assert_eq!(parse_args(&s(&[])), Mode::Gui { hidden: false });
        assert_eq!(parse_args(&s(&["--tray"])), Mode::Gui { hidden: true });
        assert_eq!(parse_args(&s(&["--startup"])), Mode::Startup);
        assert_eq!(parse_args(&s(&["--launch", "2"])), Mode::Launch("2".into()));
        assert_eq!(parse_args(&s(&["--launch"])), Mode::Help);
        assert_eq!(
            parse_args(&s(&["--open-url", "claude://login?x=1"])),
            Mode::OpenUrl("claude://login?x=1".into())
        );
        assert_eq!(parse_args(&s(&["claude://a"])), Mode::OpenUrl("claude://a".into()));
    }
}
