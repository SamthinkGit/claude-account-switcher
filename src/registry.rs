//! Integración con el registro de Windows (HKCU): manejador del protocolo
//! `claude://` e inicio automático.

use std::path::Path;

use anyhow::{Context, Result};
use winreg::RegKey;
use winreg::enums::{HKEY_CURRENT_USER, KEY_READ};

const PROTOCOL_KEY: &str = r"Software\Classes\claude";
const COMMAND_KEY: &str = r"Software\Classes\claude\shell\open\command";
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_VALUE: &str = "ClaudeSwitcher";

fn hkcu() -> RegKey {
    RegKey::predef(HKEY_CURRENT_USER)
}

// ------------------------------- claude:// --------------------------------

/// Comando que abre los enlaces `claude://` ahora mismo (si lo hay en HKCU).
pub fn protocol_command() -> Option<String> {
    hkcu()
        .open_subkey_with_flags(COMMAND_KEY, KEY_READ)
        .ok()?
        .get_value::<String, _>("")
        .ok()
}

pub fn router_command(self_exe: &Path) -> String {
    format!("\"{}\" --open-url \"%1\"", self_exe.display())
}

pub fn is_routed(self_exe: &Path) -> bool {
    protocol_command()
        .is_some_and(|c| c.eq_ignore_ascii_case(&router_command(self_exe)))
}

/// Registra el launcher como manejador de `claude://`. Devuelve el comando
/// anterior (si era de otro programa) para poder restaurarlo luego.
pub fn route_protocol(self_exe: &Path) -> Result<Option<String>> {
    let previous = protocol_command().filter(|c| !c.eq_ignore_ascii_case(&router_command(self_exe)));
    let (key, _) = hkcu().create_subkey(PROTOCOL_KEY).context("no se pudo abrir HKCU\\Software\\Classes\\claude")?;
    key.set_value("", &"URL:claude")?;
    key.set_value("URL Protocol", &"")?;
    let (cmd, _) = hkcu().create_subkey(COMMAND_KEY)?;
    cmd.set_value("", &router_command(self_exe))?;
    Ok(previous)
}

/// Deja `claude://` como estaba antes de activar el enrutado.
pub fn restore_protocol(self_exe: &Path, backup: Option<&str>) -> Result<()> {
    if !is_routed(self_exe) {
        return Ok(());
    }
    match backup {
        Some(previous) => {
            let (cmd, _) = hkcu().create_subkey(COMMAND_KEY)?;
            cmd.set_value("", &previous.to_string())?;
        }
        None => {
            // No había nada en HKCU (p. ej. instalación MSIX): lo quitamos.
            hkcu().delete_subkey_all(PROTOCOL_KEY)?;
        }
    }
    Ok(())
}

// ----------------------------- Inicio con Windows ---------------------------

pub fn autostart_enabled() -> bool {
    hkcu()
        .open_subkey_with_flags(RUN_KEY, KEY_READ)
        .and_then(|k| k.get_value::<String, _>(RUN_VALUE))
        .is_ok()
}

fn autostart_command(self_exe: &Path, flag: &str) -> String {
    format!("\"{}\" {flag}", self_exe.display())
}

/// Las versiones anteriores se registraban con `--tray`, que no distingue el
/// arranque del PC de abrir el launcher oculto a mano.
pub fn upgrade_autostart(self_exe: &Path) {
    let current = hkcu()
        .open_subkey_with_flags(RUN_KEY, KEY_READ)
        .and_then(|k| k.get_value::<String, _>(RUN_VALUE));
    if current.is_ok_and(|c| c.eq_ignore_ascii_case(&autostart_command(self_exe, "--tray"))) {
        let _ = set_autostart(self_exe, true);
    }
}

pub fn set_autostart(self_exe: &Path, enabled: bool) -> Result<()> {
    let (key, _) = hkcu().create_subkey(RUN_KEY)?;
    if enabled {
        key.set_value(RUN_VALUE, &autostart_command(self_exe, "--startup"))?;
    } else {
        let _ = key.delete_value(RUN_VALUE);
    }
    Ok(())
}
