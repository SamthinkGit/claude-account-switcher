//! Sustitutos de la capa de Windows para previsualizar la interfaz en otros
//! sistemas durante el desarrollo. No controlan Claude de verdad.

pub mod winapi {
    pub const SHOW_EVENT: &str = "show";
    pub const RELOAD_EVENT: &str = "reload";

    pub fn listen_event(_name: &str, _f: impl Fn() + Send + 'static) {}
    pub fn focus_window(_hwnd: isize) {}
    pub fn foreground_pid() -> Option<u32> {
        None
    }
}

pub mod registry {
    use std::path::Path;

    use anyhow::Result;

    pub fn route_protocol(_exe: &Path) -> Result<Option<String>> {
        Ok(None)
    }
    pub fn restore_protocol(_exe: &Path, _backup: Option<&str>) -> Result<()> {
        Ok(())
    }
    pub fn is_routed(_exe: &Path) -> bool {
        true
    }
    pub fn autostart_enabled() -> bool {
        std::env::var_os("CS_PREVIEW_AUTOSTART").is_some()
    }
    pub fn upgrade_autostart(_exe: &Path) {}
    pub fn set_autostart(_exe: &Path, _enabled: bool) -> Result<()> {
        Ok(())
    }
}

pub mod tray {
    use std::sync::mpsc::Sender;

    use anyhow::{Result, bail};
    use eframe::egui;

    use crate::app::Cmd;
    use crate::claude::Running;
    use crate::config::Config;

    pub struct Tray;

    impl Tray {
        pub fn new(_tx: Sender<Cmd>, _ctx: egui::Context) -> Result<Self> {
            bail!("no disponible fuera de Windows")
        }
        pub fn invalidate(&mut self) {}
        pub fn update(&mut self, _cfg: &Config, _running: &Running) {}
    }
}
