//! Detección, lanzamiento y control de procesos de Claude Desktop.
//!
//! Claude Desktop es una app Electron. Chromium/Electron aceptan
//! `--user-data-dir=<carpeta>`: con una carpeta distinta por cuenta, cada
//! cuenta tiene su propia sesión, cookies, ajustes y bloqueo de instancia
//! única. La cuenta "por defecto" se lanza sin el flag, así conserva la sesión
//! que ya tenías iniciada.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use crate::config::{Profile, path_key};

#[derive(Debug, Clone, PartialEq)]
pub enum InstallKind {
    /// Instalador clásico (Squirrel) en `%LOCALAPPDATA%\AnthropicClaude`.
    Classic,
    /// Paquete MSIX / Microsoft Store.
    Msix { family: String, app_id: String },
    /// Ruta indicada a mano en los ajustes.
    Custom,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Install {
    pub kind: InstallKind,
    /// `claude.exe` real (no el stub de Squirrel).
    pub exe: PathBuf,
    /// Carpeta raíz de la instalación: cualquier proceso cuyo ejecutable
    /// esté dentro se considera parte de Claude Desktop.
    pub root: PathBuf,
    pub version: Option<String>,
}

impl Install {
    pub fn describe(&self) -> String {
        let kind = match self.kind {
            InstallKind::Classic => "instalador clásico",
            InstallKind::Msix { .. } => "Microsoft Store",
            InstallKind::Custom => "ruta manual",
        };
        match &self.version {
            Some(v) => format!("Claude Desktop {v} · {kind}"),
            None => format!("Claude Desktop · {kind}"),
        }
    }

    /// ¿Este ejecutable pertenece a la instalación de Claude Desktop?
    pub fn owns_exe(&self, exe: &Path) -> bool {
        let exe_key = path_key(exe);
        let root_key = path_key(&self.root);
        let file_ok = exe_key.rsplit('\\').next() == Some("claude.exe");
        file_ok && exe_key.starts_with(&format!("{root_key}\\"))
    }
}

/// Extrae el valor de `--user-data-dir` de una línea de comandos.
pub fn user_data_dir_arg<S: AsRef<OsStr>>(args: &[S]) -> Option<PathBuf> {
    let mut iter = args.iter().map(|a| a.as_ref().to_string_lossy().into_owned());
    while let Some(arg) = iter.next() {
        let arg = arg.trim_matches('"');
        if let Some(v) = arg.strip_prefix("--user-data-dir=") {
            return Some(PathBuf::from(v.trim_matches('"')));
        }
        if arg == "--user-data-dir" {
            return iter.next().map(|v| PathBuf::from(v.trim_matches('"')));
        }
    }
    None
}

/// ¿Es el proceso principal de Electron (y no un renderer/gpu/utility)?
pub fn is_main_process<S: AsRef<OsStr>>(args: &[S]) -> bool {
    !args
        .iter()
        .any(|a| a.as_ref().to_string_lossy().starts_with("--type="))
}

/// ¿A qué cuenta pertenece un proceso según su `--user-data-dir`?
pub fn profile_for_data_dir<'a>(
    profiles: &'a [Profile],
    data_dir: Option<&Path>,
) -> Option<&'a Profile> {
    match data_dir {
        None => profiles.iter().find(|p| p.use_default_data),
        Some(dir) => {
            let key = path_key(dir);
            profiles.iter().find(|p| {
                p.desktop_data_dir()
                    .is_some_and(|d| path_key(&d) == key)
            })
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct RawProcess {
    pub pid: u32,
    pub parent: Option<u32>,
    pub is_main: bool,
    pub profile_id: Option<String>,
}

/// Los procesos hijo de Electron (renderer, gpu...) no siempre repiten
/// `--user-data-dir`: heredan la cuenta de su proceso principal ascendiente.
pub fn inherit_profile_from_main(procs: &mut [RawProcess]) {
    use std::collections::HashMap;
    let by_pid: HashMap<u32, (Option<u32>, bool, Option<String>)> = procs
        .iter()
        .map(|p| (p.pid, (p.parent, p.is_main, p.profile_id.clone())))
        .collect();
    for p in procs.iter_mut().filter(|p| !p.is_main) {
        let mut cur = p.parent;
        for _ in 0..8 {
            let Some(pid) = cur else { break };
            let Some((parent, is_main, profile)) = by_pid.get(&pid) else { break };
            if *is_main {
                p.profile_id = profile.clone();
                break;
            }
            cur = *parent;
        }
    }
}

/// Compara versiones tipo `1.2.345` numéricamente.
pub fn version_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    let parse = |s: &str| -> Vec<u64> {
        s.split(['.', '-'])
            .map(|p| p.parse::<u64>().unwrap_or(0))
            .collect()
    };
    parse(a).cmp(&parse(b))
}

/// Dentro de una instalación Squirrel, elige `app-<última versión>\claude.exe`.
pub fn newest_squirrel_app(root: &Path) -> Option<(PathBuf, String)> {
    let entries = std::fs::read_dir(root).ok()?;
    entries
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let version = name.strip_prefix("app-")?.to_string();
            let exe = e.path().join("claude.exe");
            exe.is_file().then_some((exe, version))
        })
        .max_by(|a, b| version_cmp(&a.1, &b.1))
}

#[cfg(windows)]
pub use win::*;

#[cfg(windows)]
mod win {
    use super::*;
    use std::collections::HashMap;
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    use anyhow::{Context, Result, bail};
    use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

    use crate::config::Config;

    pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const DETACHED_PROCESS: u32 = 0x0000_0008;
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;

    /// Autodetecta Claude Desktop. Puede tardar ~1 s (consulta a PowerShell
    /// para MSIX), así que conviene llamarla fuera del hilo de la UI.
    pub fn detect(override_exe: Option<&Path>) -> Option<Install> {
        if let Some(exe) = override_exe
            && exe.is_file()
        {
            return Some(Install {
                kind: InstallKind::Custom,
                exe: exe.to_path_buf(),
                root: exe.parent().unwrap_or(exe).to_path_buf(),
                version: None,
            });
        }
        detect_classic().or_else(detect_msix)
    }

    fn detect_classic() -> Option<Install> {
        let root = dirs::data_local_dir()?.join("AnthropicClaude");
        if let Some((exe, version)) = newest_squirrel_app(&root) {
            return Some(Install {
                kind: InstallKind::Classic,
                exe,
                root,
                version: Some(version),
            });
        }
        let stub = root.join("claude.exe");
        stub.is_file().then_some(Install {
            kind: InstallKind::Classic,
            exe: stub,
            root,
            version: None,
        })
    }

    fn detect_msix() -> Option<Install> {
        let script = r#"
$ErrorActionPreference = 'SilentlyContinue'
$p = Get-AppxPackage | Where-Object { $_.Name -eq 'Claude' -or $_.PackageFamilyName -like 'Claude_*' -or ($_.Name -like '*Claude*' -and $_.Publisher -like '*Anthropic*') } | Sort-Object Version -Descending | Select-Object -First 1
if ($p) {
  $id = ($p | Get-AppxPackageManifest).Package.Applications.Application | Select-Object -First 1 -ExpandProperty Id
  Write-Output "$($p.InstallLocation)|$($p.PackageFamilyName)|$id|$($p.Version)"
}
"#;
        let out = Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", script])
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .ok()?;
        let text = String::from_utf8_lossy(&out.stdout);
        let line = text.lines().map(str::trim).find(|l| l.contains('|'))?;
        let mut parts = line.split('|');
        let location = PathBuf::from(parts.next()?.trim());
        let family = parts.next()?.trim().to_string();
        let app_id = parts.next().unwrap_or("Claude").trim().to_string();
        let version = parts.next().map(|v| v.trim().to_string()).filter(|v| !v.is_empty());
        let exe = find_exe(&location, 3)?;
        Some(Install {
            kind: InstallKind::Msix {
                family,
                app_id: if app_id.is_empty() { "Claude".into() } else { app_id },
            },
            exe,
            root: location,
            version,
        })
    }

    /// Busca `claude.exe` en una carpeta (anchura primero, profundidad limitada).
    fn find_exe(dir: &Path, depth: usize) -> Option<PathBuf> {
        let direct = dir.join("claude.exe");
        if direct.is_file() {
            return Some(direct);
        }
        for sub in ["app", "Claude", "claude"] {
            let p = dir.join(sub).join("claude.exe");
            if p.is_file() {
                return Some(p);
            }
        }
        if depth == 0 {
            return None;
        }
        let mut subdirs: Vec<PathBuf> = std::fs::read_dir(dir)
            .ok()?
            .filter_map(|e| e.ok())
            .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
            .map(|e| e.path())
            .collect();
        subdirs.sort();
        subdirs.into_iter().find_map(|d| find_exe(&d, depth - 1))
    }

    /// Abre Claude Desktop con la cuenta indicada. `url` se reenvía (p. ej.
    /// el `claude://` de vuelta del inicio de sesión).
    pub fn launch(install: &Install, profile: &Profile, url: Option<&str>) -> Result<()> {
        let data_dir = profile.desktop_data_dir();
        let code_dir = profile.claude_code_dir();

        // Cuenta por defecto en MSIX: se activa por AppUserModelID para que
        // conserve la identidad del paquete (y por tanto su carpeta de datos
        // virtualizada con tu sesión actual). Por esta vía no se pueden pasar
        // variables de entorno, así que CLAUDE_CONFIG_DIR no aplica aquí.
        if let (None, InstallKind::Msix { family, app_id }) = (&data_dir, &install.kind) {
            let aumid = format!("{family}!{app_id}");
            let args = url.map(|u| format!("\"{u}\"")).unwrap_or_default();
            crate::winapi::activate_packaged(&aumid, &args)
                .context("no se pudo activar Claude (Microsoft Store)")?;
            return Ok(());
        }

        if !install.exe.is_file() {
            bail!("no se encuentra {}", install.exe.display());
        }

        let mut cmd = Command::new(&install.exe);
        if let Some(dir) = &data_dir {
            std::fs::create_dir_all(dir)
                .with_context(|| format!("no se pudo crear {}", dir.display()))?;
            cmd.arg(format!("--user-data-dir={}", dir.display()));
        }
        if let Some(dir) = &code_dir {
            std::fs::create_dir_all(dir)
                .with_context(|| format!("no se pudo crear {}", dir.display()))?;
            cmd.env("CLAUDE_CONFIG_DIR", dir);
        }
        if let Some(u) = url {
            cmd.arg(u);
        }
        if let Some(dir) = install.exe.parent() {
            cmd.current_dir(dir);
        }
        cmd.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .with_context(|| format!("no se pudo lanzar {}", install.exe.display()))?;
        Ok(())
    }

    #[derive(Debug, Clone)]
    pub struct ClaudeProcess {
        pub pid: u32,
        pub is_main: bool,
        /// Id de la cuenta a la que pertenece (si se reconoce).
        pub profile_id: Option<String>,
    }

    /// Lista los procesos de Claude Desktop y los asocia a cuentas.
    pub struct ProcessScanner {
        sys: Option<System>,
    }

    impl ProcessScanner {
        pub fn new() -> Self {
            Self { sys: System::new().ok() }
        }

        pub fn scan(&mut self, install: &Install, cfg: &Config) -> Vec<ClaudeProcess> {
            let Some(sys) = self.sys.as_mut() else {
                return Vec::new();
            };
            sys.refresh_processes_specifics(
                ProcessesToUpdate::All,
                true,
                ProcessRefreshKind::nothing()
                    .with_exe(UpdateKind::OnlyIfNotSet)
                    .with_cmd(UpdateKind::OnlyIfNotSet),
            );
            let mut raw: Vec<RawProcess> = Vec::new();
            for (pid, proc_) in sys.processes() {
                let Some(exe) = proc_.exe() else { continue };
                if !install.owns_exe(exe) {
                    continue;
                }
                let args = proc_.cmd();
                let dir = user_data_dir_arg(args);
                raw.push(RawProcess {
                    pid: pid.as_u32(),
                    parent: proc_.parent().map(|p| p.as_u32()),
                    is_main: is_main_process(args),
                    profile_id: profile_for_data_dir(&cfg.profiles, dir.as_deref())
                        .map(|p| p.id.clone()),
                });
            }
            inherit_profile_from_main(&mut raw);
            raw.into_iter()
                .map(|r| ClaudeProcess {
                    pid: r.pid,
                    is_main: r.is_main,
                    profile_id: r.profile_id,
                })
                .collect()
        }

        /// Ids de cuentas con al menos un proceso principal vivo.
        pub fn running_profiles(procs: &[ClaudeProcess]) -> HashMap<String, u32> {
            let mut map = HashMap::new();
            for p in procs.iter().filter(|p| p.is_main) {
                if let Some(id) = &p.profile_id {
                    map.entry(id.clone()).or_insert(p.pid);
                }
            }
            map
        }

        fn alive(&mut self, pids: &[u32]) -> bool {
            let Some(sys) = self.sys.as_mut() else { return false };
            let list: Vec<Pid> = pids.iter().map(|p| Pid::from_u32(*p)).collect();
            sys.refresh_processes(ProcessesToUpdate::Some(&list), true);
            list.iter().any(|p| sys.process(*p).is_some())
        }

        fn kill(&mut self, pids: &[u32]) {
            let Some(sys) = self.sys.as_mut() else { return };
            for pid in pids {
                if let Some(p) = sys.process(Pid::from_u32(*pid)) {
                    p.kill();
                }
            }
        }

        /// Cierra los procesos de Claude que cumplan `filter`. Primero lo pide
        /// con educación (`taskkill` sin /F, como al cerrar la ventana) y, si
        /// no terminan en unos segundos, los fuerza.
        pub fn close_where(
            &mut self,
            install: &Install,
            cfg: &Config,
            filter: impl Fn(&ClaudeProcess) -> bool,
        ) -> usize {
            let procs: Vec<ClaudeProcess> = self
                .scan(install, cfg)
                .into_iter()
                .filter(|p| filter(p))
                .collect();
            if procs.is_empty() {
                return 0;
            }
            let mains: Vec<u32> = procs.iter().filter(|p| p.is_main).map(|p| p.pid).collect();
            for pid in &mains {
                let _ = Command::new("taskkill.exe")
                    .args(["/PID", &pid.to_string(), "/T"])
                    .creation_flags(CREATE_NO_WINDOW)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status();
            }
            let all: Vec<u32> = procs.iter().map(|p| p.pid).collect();
            let deadline = Instant::now() + Duration::from_millis(3500);
            while Instant::now() < deadline {
                if !self.alive(&all) {
                    return mains.len();
                }
                std::thread::sleep(Duration::from_millis(150));
            }
            self.kill(&all);
            // Margen para que el SO libere los bloqueos de la carpeta de datos.
            let deadline = Instant::now() + Duration::from_millis(2000);
            while Instant::now() < deadline && self.alive(&all) {
                std::thread::sleep(Duration::from_millis(100));
            }
            mains.len()
        }
    }

    /// Cambia a una cuenta: opcionalmente cierra las demás y abre la elegida.
    pub fn switch_to(
        install: &Install,
        cfg: &Config,
        profile: &Profile,
        close_others: bool,
    ) -> Result<String> {
        let mut scanner = ProcessScanner::new();
        let mut closed = 0;
        if close_others {
            let target = profile.id.clone();
            closed = scanner.close_where(install, cfg, |p| {
                p.profile_id.as_deref() != Some(target.as_str())
            });
        }
        launch(install, profile, None)?;
        Ok(if closed > 0 {
            format!("Cambiado a {}", profile.name)
        } else {
            format!("Abriendo {}", profile.name)
        })
    }

    pub fn close_all(install: &Install, cfg: &Config) -> usize {
        ProcessScanner::new().close_where(install, cfg, |_| true)
    }
}

/// Vista previa fuera de Windows: una instalación ficticia y sin procesos
/// reales. `CS_PREVIEW_RUNNING=cuenta-1,cuenta-2` simula cuentas abiertas.
#[cfg(not(windows))]
pub use preview::*;

#[cfg(not(windows))]
mod preview {
    use super::*;
    use std::collections::HashMap;

    use anyhow::Result;

    use crate::config::Config;

    pub fn detect(_override_exe: Option<&Path>) -> Option<Install> {
        std::thread::sleep(std::time::Duration::from_millis(300));
        Some(Install {
            kind: InstallKind::Classic,
            exe: PathBuf::from(r"C:\Users\tu\AppData\Local\AnthropicClaude\app-1.4.2\claude.exe"),
            root: PathBuf::from(r"C:\Users\tu\AppData\Local\AnthropicClaude"),
            version: Some("1.4.2".into()),
        })
    }

    pub fn launch(_install: &Install, _profile: &Profile, _url: Option<&str>) -> Result<()> {
        Ok(())
    }

    #[derive(Debug, Clone)]
    pub struct ClaudeProcess {
        pub pid: u32,
        pub is_main: bool,
        pub profile_id: Option<String>,
    }

    pub struct ProcessScanner;

    impl ProcessScanner {
        pub fn new() -> Self {
            Self
        }
        pub fn scan(&mut self, _install: &Install, _cfg: &Config) -> Vec<ClaudeProcess> {
            std::env::var("CS_PREVIEW_RUNNING")
                .unwrap_or_default()
                .split(',')
                .filter(|s| !s.is_empty())
                .enumerate()
                .map(|(i, id)| ClaudeProcess {
                    pid: 1000 + i as u32,
                    is_main: true,
                    profile_id: Some(id.to_string()),
                })
                .collect()
        }
        pub fn running_profiles(procs: &[ClaudeProcess]) -> HashMap<String, u32> {
            procs
                .iter()
                .filter(|p| p.is_main)
                .filter_map(|p| p.profile_id.clone().map(|id| (id, p.pid)))
                .collect()
        }
    }

    pub fn switch_to(_i: &Install, _c: &Config, p: &Profile, _close: bool) -> Result<String> {
        Ok(format!("Abriendo {}", p.name))
    }

    pub fn close_all(_i: &Install, _c: &Config) -> usize {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    #[test]
    fn parses_user_data_dir_variants() {
        let a = ["claude.exe", "--user-data-dir=C:\\Users\\x\\p1", "--foo"];
        assert_eq!(user_data_dir_arg(&a), Some(PathBuf::from("C:\\Users\\x\\p1")));
        let b = ["claude.exe", "--user-data-dir", "\"C:\\a b\\p2\""];
        assert_eq!(user_data_dir_arg(&b), Some(PathBuf::from("C:\\a b\\p2")));
        let c = ["claude.exe"];
        assert_eq!(user_data_dir_arg(&c), None);
    }

    #[test]
    fn main_vs_child_processes() {
        assert!(is_main_process(&["claude.exe", "--user-data-dir=x"]));
        assert!(!is_main_process(&["claude.exe", "--type=renderer"]));
    }

    #[test]
    fn maps_processes_to_profiles() {
        let cfg = Config::default();
        let p = profile_for_data_dir(&cfg.profiles, None).unwrap();
        assert_eq!(p.id, "cuenta-1");
        let dir = cfg.profile("cuenta-2").unwrap().desktop_data_dir().unwrap();
        let upper = PathBuf::from(dir.to_string_lossy().to_uppercase() + "\\");
        assert_eq!(profile_for_data_dir(&cfg.profiles, Some(&upper)).unwrap().id, "cuenta-2");
        assert!(profile_for_data_dir(&cfg.profiles, Some(Path::new("C:\\otra"))).is_none());
    }

    #[test]
    fn children_inherit_profile_from_main() {
        let raw = |pid, parent, is_main, prof: Option<&str>| RawProcess {
            pid,
            parent,
            is_main,
            profile_id: prof.map(String::from),
        };
        let mut procs = vec![
            raw(10, Some(1), true, Some("cuenta-2")),
            // Hijo sin --user-data-dir: se habría tomado por la cuenta estándar.
            raw(11, Some(10), false, Some("cuenta-1")),
            raw(12, Some(11), false, None),
            raw(20, Some(1), true, Some("cuenta-1")),
            raw(21, Some(20), false, Some("cuenta-1")),
            // Huérfano: conserva lo que tenía.
            raw(30, Some(999), false, None),
        ];
        inherit_profile_from_main(&mut procs);
        let get = |pid| procs.iter().find(|p| p.pid == pid).unwrap().profile_id.clone();
        assert_eq!(get(11).as_deref(), Some("cuenta-2"));
        assert_eq!(get(12).as_deref(), Some("cuenta-2"));
        assert_eq!(get(21).as_deref(), Some("cuenta-1"));
        assert_eq!(get(30), None);
    }

    #[test]
    fn versions_compare_numerically() {
        use std::cmp::Ordering::*;
        assert_eq!(version_cmp("0.10.2", "0.9.9"), Greater);
        assert_eq!(version_cmp("1.2.3", "1.2.3"), Equal);
        assert_eq!(version_cmp("1.2", "1.2.1"), Less);
    }

    #[test]
    fn owns_exe_is_scoped_to_root() {
        let inst = Install {
            kind: InstallKind::Classic,
            exe: PathBuf::from("C:\\Users\\x\\AppData\\Local\\AnthropicClaude\\app-1.0.0\\claude.exe"),
            root: PathBuf::from("C:\\Users\\x\\AppData\\Local\\AnthropicClaude"),
            version: None,
        };
        assert!(inst.owns_exe(Path::new(
            "c:\\users\\x\\appdata\\local\\anthropicclaude\\app-1.0.0\\Claude.exe"
        )));
        // Claude Code CLI no debe confundirse con Desktop.
        assert!(!inst.owns_exe(Path::new("C:\\Users\\x\\.local\\bin\\claude.exe")));
        assert!(!inst.owns_exe(Path::new(
            "C:\\Users\\x\\AppData\\Local\\AnthropicClaudeX\\claude.exe"
        )));
    }

    #[test]
    fn newest_squirrel_version_is_picked() {
        let tmp = std::env::temp_dir().join(format!("cs-test-{}", std::process::id()));
        for v in ["app-0.9.3", "app-0.10.1", "app-0.10.0", "packages"] {
            std::fs::create_dir_all(tmp.join(v)).unwrap();
            std::fs::write(tmp.join(v).join("claude.exe"), b"").unwrap();
        }
        let (exe, ver) = newest_squirrel_app(&tmp).unwrap();
        assert_eq!(ver, "0.10.1");
        assert!(exe.ends_with("app-0.10.1/claude.exe") || exe.ends_with("app-0.10.1\\claude.exe"));
        std::fs::remove_dir_all(tmp).unwrap();
    }
}
