//! Configuración persistente: cuentas (perfiles) y ajustes del launcher.
//!
//! Se guarda en `%APPDATA%\ClaudeSwitcher\config.json`.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

pub const APP_DIR_NAME: &str = "ClaudeSwitcher";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Profile {
    /// Identificador estable (se usa en nombres de carpeta y en `--launch`).
    pub id: String,
    /// Nombre visible.
    pub name: String,
    /// `true`: usa la carpeta de datos estándar de Claude Desktop (la que ya
    /// tienes con tu sesión iniciada). Solo una cuenta puede tenerlo.
    #[serde(default)]
    pub use_default_data: bool,
    /// Carpeta de datos personalizada. Si es `None` y no usa la estándar, se
    /// usa `%APPDATA%\ClaudeSwitcher\profiles\<id>\desktop`.
    #[serde(default)]
    pub data_dir: Option<PathBuf>,
    /// Si `true`, se exporta `CLAUDE_CONFIG_DIR` a una carpeta propia para que
    /// las sesiones de Claude Code que lanza Desktop no compartan `~/.claude`.
    #[serde(default)]
    pub isolate_claude_code: bool,
    /// Abrir esta cuenta al arrancar el PC (con `StartupMode::Open`).
    #[serde(default)]
    pub open_at_startup: bool,
}

impl Profile {
    pub fn initials(&self) -> String {
        let mut words = self.name.split_whitespace();
        let mut out = String::new();
        if let Some(w) = words.next() {
            out.extend(w.chars().next().map(|c| c.to_uppercase().next().unwrap_or(c)));
        }
        if let Some(w) = words.last() {
            out.extend(w.chars().next().map(|c| c.to_uppercase().next().unwrap_or(c)));
        }
        if out.is_empty() { "?".into() } else { out }
    }

    /// Carpeta que se pasa a `--user-data-dir`, o `None` si usa la estándar.
    pub fn desktop_data_dir(&self) -> Option<PathBuf> {
        if self.use_default_data {
            return None;
        }
        Some(
            self.data_dir
                .clone()
                .unwrap_or_else(|| profile_root(&self.id).join("desktop")),
        )
    }

    /// Carpeta para `CLAUDE_CONFIG_DIR`, si la cuenta aísla Claude Code.
    pub fn claude_code_dir(&self) -> Option<PathBuf> {
        self.isolate_claude_code
            .then(|| profile_root(&self.id).join("claude-code"))
    }
}

/// Qué hacer cuando el launcher arranca con Windows.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum StartupMode {
    /// Quedarse en la bandeja.
    #[default]
    Nothing,
    /// Mostrar el launcher para elegir cuenta.
    Ask,
    /// Abrir las cuentas marcadas con `open_at_startup`.
    Open,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Settings {
    pub startup: StartupMode,
    /// Al cambiar de cuenta, cerrar la(s) otra(s) instancia(s) de Claude.
    pub close_others_on_switch: bool,
    /// Ocultar el launcher después de abrir una cuenta.
    pub hide_after_launch: bool,
    /// Registrar el launcher como manejador de `claude://` para que el
    /// inicio de sesión vuelva a la cuenta activa.
    pub route_deep_links: bool,
    /// Ruta a `claude.exe` fijada a mano (si la autodetección falla).
    pub claude_exe_override: Option<PathBuf>,
    /// Comando original de `claude://` antes de que lo tomáramos, para
    /// restaurarlo al desactivar el enrutado.
    pub protocol_backup: Option<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            startup: StartupMode::Nothing,
            close_others_on_switch: true,
            hide_after_launch: true,
            route_deep_links: true,
            claude_exe_override: None,
            protocol_backup: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Config {
    pub profiles: Vec<Profile>,
    /// La cuenta "activa": la última que se ha abierto o usado.
    #[serde(default)]
    pub active: Option<String>,
    #[serde(default)]
    pub settings: Settings,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            profiles: vec![
                Profile {
                    id: "cuenta-1".into(),
                    name: "Cuenta principal".into(),
                    use_default_data: true,
                    data_dir: None,
                    isolate_claude_code: false,
                    open_at_startup: false,
                },
                Profile {
                    id: "cuenta-2".into(),
                    name: "Cuenta secundaria".into(),
                    use_default_data: false,
                    data_dir: None,
                    isolate_claude_code: false,
                    open_at_startup: false,
                },
            ],
            active: None,
            settings: Settings::default(),
        }
    }
}

impl Config {
    pub fn load() -> Self {
        let path = config_path();
        match std::fs::read_to_string(&path) {
            Ok(text) => match serde_json::from_str::<Config>(&text) {
                Ok(mut cfg) => {
                    cfg.normalize();
                    cfg
                }
                Err(_) => {
                    // Guardamos una copia del fichero roto y empezamos de cero.
                    let _ = std::fs::copy(&path, path.with_extension("json.bak"));
                    Config::default()
                }
            },
            Err(_) => Config::default(),
        }
    }

    pub fn save(&self) -> Result<()> {
        let path = config_path();
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_string_pretty(self)?)?;
        std::fs::rename(&tmp, &path).context("no se pudo guardar la configuración")?;
        Ok(())
    }

    fn normalize(&mut self) {
        // Como mucho una cuenta puede usar la carpeta estándar.
        let mut seen_default = false;
        for p in &mut self.profiles {
            if p.use_default_data {
                if seen_default {
                    p.use_default_data = false;
                }
                seen_default = true;
            }
        }
        if let Some(active) = &self.active
            && !self.profiles.iter().any(|p| &p.id == active)
        {
            self.active = None;
        }
    }

    pub fn profile(&self, id: &str) -> Option<&Profile> {
        self.profiles.iter().find(|p| p.id == id)
    }

    /// Busca por id, por nombre (sin distinguir mayúsculas) o por posición (1..).
    pub fn find(&self, key: &str) -> Option<&Profile> {
        let key = key.trim();
        self.profile(key)
            .or_else(|| {
                self.profiles
                    .iter()
                    .find(|p| p.name.eq_ignore_ascii_case(key))
            })
            .or_else(|| {
                key.parse::<usize>()
                    .ok()
                    .and_then(|n| n.checked_sub(1))
                    .and_then(|i| self.profiles.get(i))
            })
    }

    pub fn active_profile(&self) -> Option<&Profile> {
        self.active
            .as_deref()
            .and_then(|id| self.profile(id))
            .or_else(|| self.profiles.first())
    }

    pub fn startup_accounts(&self) -> Vec<String> {
        if self.settings.startup != StartupMode::Open {
            return Vec::new();
        }
        self.profiles
            .iter()
            .filter(|p| p.open_at_startup)
            .map(|p| p.id.clone())
            .collect()
    }

    /// Ajusta la cuenta activa a lo que hay abierto de verdad: si la activa
    /// está cerrada y hay otra abierta, manda la abierta. Devuelve si cambió.
    pub fn reconcile_active(&mut self, is_open: impl Fn(&str) -> bool) -> bool {
        if self.active_profile().is_some_and(|p| is_open(&p.id)) {
            return false;
        }
        match self.profiles.iter().find(|p| is_open(&p.id)) {
            Some(p) => {
                self.active = Some(p.id.clone());
                true
            }
            None => false,
        }
    }

    pub fn new_profile(&mut self) -> String {
        let mut n = self.profiles.len() + 1;
        let id = loop {
            let id = format!("cuenta-{n}");
            if self.profile(&id).is_none() {
                break id;
            }
            n += 1;
        };
        self.profiles.push(Profile {
            id: id.clone(),
            name: format!("Cuenta {n}"),
            use_default_data: false,
            data_dir: None,
            isolate_claude_code: false,
            open_at_startup: false,
        });
        id
    }

    /// Marca una cuenta como la que usa la carpeta estándar de Claude.
    pub fn set_default_data(&mut self, id: &str, value: bool) {
        for p in &mut self.profiles {
            if p.id == id {
                p.use_default_data = value;
            } else if value {
                p.use_default_data = false;
            }
        }
    }
}

pub fn app_dir() -> PathBuf {
    dirs::data_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join(APP_DIR_NAME)
}

pub fn config_path() -> PathBuf {
    app_dir().join("config.json")
}

pub fn profile_root(id: &str) -> PathBuf {
    app_dir().join("profiles").join(sanitize(id))
}

fn sanitize(id: &str) -> String {
    let s: String = id
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '-' })
        .collect();
    if s.is_empty() { "perfil".into() } else { s }
}

/// Normaliza una ruta para compararla (Windows no distingue mayúsculas).
pub fn path_key(p: &Path) -> String {
    let s = p.to_string_lossy().replace('/', "\\");
    s.trim_matches('"')
        .trim_end_matches('\\')
        .to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_has_two_accounts_one_default() {
        let cfg = Config::default();
        assert_eq!(cfg.profiles.len(), 2);
        assert_eq!(cfg.profiles.iter().filter(|p| p.use_default_data).count(), 1);
    }

    #[test]
    fn find_by_id_name_and_index() {
        let cfg = Config::default();
        assert_eq!(cfg.find("cuenta-2").unwrap().id, "cuenta-2");
        assert_eq!(cfg.find("cuenta principal").unwrap().id, "cuenta-1");
        assert_eq!(cfg.find("2").unwrap().id, "cuenta-2");
        assert!(cfg.find("9").is_none());
    }

    #[test]
    fn only_one_default_data() {
        let mut cfg = Config::default();
        cfg.set_default_data("cuenta-2", true);
        assert!(!cfg.profile("cuenta-1").unwrap().use_default_data);
        assert!(cfg.profile("cuenta-2").unwrap().use_default_data);
        assert!(cfg.profile("cuenta-2").unwrap().desktop_data_dir().is_none());
        assert!(cfg.profile("cuenta-1").unwrap().desktop_data_dir().is_some());
    }

    #[test]
    fn active_follows_what_is_open() {
        let mut cfg = Config { active: Some("cuenta-2".into()), ..Default::default() };
        // Nada abierto: se conserva la última usada.
        assert!(!cfg.reconcile_active(|_| false));
        assert_eq!(cfg.active.as_deref(), Some("cuenta-2"));
        // Las dos abiertas: también.
        assert!(!cfg.reconcile_active(|_| true));
        // Marcada la 2 pero solo está abierta la 1.
        assert!(cfg.reconcile_active(|id| id == "cuenta-1"));
        assert_eq!(cfg.active.as_deref(), Some("cuenta-1"));
    }

    #[test]
    fn startup_accounts_need_open_mode() {
        let mut cfg = Config::default();
        cfg.profiles[1].open_at_startup = true;
        assert!(cfg.startup_accounts().is_empty());
        cfg.settings.startup = StartupMode::Open;
        assert_eq!(cfg.startup_accounts(), ["cuenta-2"]);
        // Las configuraciones antiguas no traen estos campos.
        let old: Config =
            serde_json::from_str(r#"{"profiles":[{"id":"a","name":"A"}],"settings":{"hide_after_launch":false}}"#).unwrap();
        assert_eq!(old.settings.startup, StartupMode::Nothing);
        assert!(!old.settings.hide_after_launch);
    }

    #[test]
    fn initials() {
        let mut p = Config::default().profiles[0].clone();
        assert_eq!(p.initials(), "CP");
        p.name = "trabajo".into();
        assert_eq!(p.initials(), "T");
    }

    #[test]
    fn roundtrip_and_normalize() {
        let mut cfg = Config::default();
        cfg.profiles[1].use_default_data = true; // dos por defecto: inválido
        cfg.active = Some("no-existe".into());
        let json = serde_json::to_string(&cfg).unwrap();
        let mut back: Config = serde_json::from_str(&json).unwrap();
        back.normalize();
        assert_eq!(back.profiles.iter().filter(|p| p.use_default_data).count(), 1);
        assert!(back.active.is_none());
    }
}
