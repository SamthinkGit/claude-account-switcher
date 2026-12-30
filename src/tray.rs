//! Icono de bandeja con menú para cambiar de cuenta en un clic.

use std::sync::Arc;
use std::sync::mpsc::Sender;

use anyhow::Result;
use eframe::egui;
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

use crate::app::Cmd;
use crate::claude::Running;
use crate::config::Config;
use crate::icon_gen;

pub struct Tray {
    icon: TrayIcon,
    signature: String,
}

fn tray_icon_image() -> Icon {
    let size = 32;
    Icon::from_rgba(icon_gen::render_rgba(size), size, size).expect("icono válido")
}

impl Tray {
    pub fn new(tx: Sender<Cmd>, ctx: egui::Context) -> Result<Self> {
        {
            let tx = tx.clone();
            let ctx = ctx.clone();
            TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
                if let TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    rect,
                    ..
                } = event
                {
                    let anchor = (
                        rect.position.x + rect.size.width as f64 / 2.0,
                        rect.position.y + rect.size.height as f64 / 2.0,
                    );
                    let _ = tx.send(Cmd::Toggle { anchor: Some(anchor) });
                    ctx.request_repaint();
                }
            }));
        }
        {
            let ctx = ctx.clone();
            MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
                let id = event.id.0.as_str();
                let cmd = match id {
                    "show" => Some(Cmd::Show { anchor: None }),
                    "close" => Some(Cmd::CloseClaude),
                    "quit" => Some(Cmd::Quit),
                    other => other
                        .strip_prefix("p:")
                        .map(|pid| Cmd::Launch(pid.to_string()))
                        .or_else(|| other.strip_prefix("c:").map(|pid| Cmd::CloseAccount(pid.to_string()))),
                };
                if let Some(cmd) = cmd {
                    let _ = tx.send(cmd);
                    ctx.request_repaint();
                }
            })));
        }

        let icon = TrayIconBuilder::new()
            .with_icon(tray_icon_image())
            .with_tooltip("Claude Switcher")
            .with_menu_on_left_click(false)
            .build()?;
        Ok(Self {
            icon,
            signature: String::new(),
        })
    }

    /// Fuerza la reconstrucción del menú en la próxima llamada a `update`.
    pub fn invalidate(&mut self) {
        self.signature.clear();
    }

    /// Reconstruye el menú si cambió algo (cuentas, activa o abiertas).
    pub fn update(&mut self, cfg: &Config, running: &Running) {
        let active = cfg.active_profile().map(|p| p.id.clone());
        let mut signature = format!("{active:?}|{}|", running.unknown);
        for p in &cfg.profiles {
            signature.push_str(&format!("{}:{}:{};", p.id, p.name, running.is_open(&p.id)));
        }
        if signature == self.signature {
            return;
        }
        self.signature = signature;

        let menu = Menu::new();
        let header = MenuItem::with_id("header", "Claude Switcher", false, None);
        let _ = menu.append(&header);
        let _ = menu.append(&PredefinedMenuItem::separator());

        for (i, p) in cfg.profiles.iter().enumerate() {
            let mut label = if i < 9 {
                format!("&{}  {}", i + 1, p.name.replace('&', "&&"))
            } else {
                p.name.replace('&', "&&")
            };
            if running.is_open(&p.id) {
                label.push_str("   · abierta");
            }
            let checked = active.as_deref() == Some(p.id.as_str());
            let item = CheckMenuItem::with_id(format!("p:{}", p.id), label, true, checked, None);
            let _ = menu.append(&item);
        }

        let _ = menu.append(&PredefinedMenuItem::separator());
        let _ = menu.append(&MenuItem::with_id("show", "Abrir launcher", true, None));
        // Con varias abiertas se puede cerrar solo una.
        if running.accounts.len() + running.unknown > 1 {
            for p in cfg.profiles.iter().filter(|p| running.is_open(&p.id)) {
                let label = format!("Cerrar {}", p.name.replace('&', "&&"));
                let _ = menu.append(&MenuItem::with_id(format!("c:{}", p.id), label, true, None));
            }
            let _ = menu.append(&MenuItem::with_id("close", "Cerrar todo", true, None));
        } else {
            let _ = menu.append(&MenuItem::with_id("close", "Cerrar Claude", !running.is_empty(), None));
        }
        let _ = menu.append(&PredefinedMenuItem::separator());
        let _ = menu.append(&MenuItem::with_id("quit", "Salir", true, None));

        self.icon.set_menu(Some(Box::new(menu)));

        let open: Vec<&str> = cfg
            .profiles
            .iter()
            .filter(|p| running.is_open(&p.id))
            .map(|p| p.name.as_str())
            .collect();
        let tooltip = match cfg.active_profile() {
            _ if open.len() > 1 => format!("Claude Switcher — {} (abiertas)", open.join(", ")),
            Some(p) if running.is_open(&p.id) => format!("Claude Switcher — {} (abierta)", p.name),
            Some(p) => format!("Claude Switcher — {}", p.name),
            None => "Claude Switcher".to_string(),
        };
        let _ = self.icon.set_tooltip(Some(tooltip));
    }
}
