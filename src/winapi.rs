//! Utilidades Win32 de bajo nivel: instancia única, eventos con nombre,
//! activación de apps empaquetadas (MSIX) y diálogos.

use std::ffi::c_void;

use anyhow::{Result, bail};
use windows_sys::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HWND, LPARAM, WAIT_OBJECT_0};
use windows_sys::Win32::System::Com::{CLSCTX_LOCAL_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx};
use windows_sys::Win32::System::Threading::{
    CreateEventW, CreateMutexW, EVENT_MODIFY_STATE, INFINITE, OpenEventW, SetEvent, WaitForSingleObject,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    ASFW_ANY, AllowSetForegroundWindow, EnumWindows, GetForegroundWindow, GetWindowTextLengthW,
    GetWindowThreadProcessId, IsIconic, IsWindowVisible, MB_ICONERROR, MB_ICONINFORMATION, MB_OK,
    MessageBoxW, SW_RESTORE, SetForegroundWindow, ShowWindow,
};
use windows_sys::core::{BOOL, GUID, HRESULT, PCWSTR};

pub const SHOW_EVENT: &str = "Local\\ClaudeSwitcher.Show";
pub const RELOAD_EVENT: &str = "Local\\ClaudeSwitcher.Reload";
const MUTEX_NAME: &str = "Local\\ClaudeSwitcher.Singleton";

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Mantiene el mutex de instancia única mientras viva.
pub struct SingleInstance(HANDLE);

impl SingleInstance {
    /// `None` si ya hay otra instancia del launcher abierta.
    pub fn acquire() -> Option<Self> {
        let name = wide(MUTEX_NAME);
        unsafe {
            let h = CreateMutexW(std::ptr::null(), 0, name.as_ptr());
            if h.is_null() {
                return None;
            }
            if GetLastError() == ERROR_ALREADY_EXISTS {
                CloseHandle(h);
                return None;
            }
            Some(Self(h))
        }
    }
}

impl Drop for SingleInstance {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

/// Crea un evento con nombre (auto-reset) y llama a `f` cada vez que otro
/// proceso lo señala. El hilo vive lo que viva el proceso.
pub fn listen_event(name: &str, f: impl Fn() + Send + 'static) {
    let name = wide(name);
    let handle = unsafe { CreateEventW(std::ptr::null(), 0, 0, name.as_ptr()) };
    if handle.is_null() {
        return;
    }
    let raw = handle as usize;
    std::thread::Builder::new()
        .name("event-listener".into())
        .spawn(move || {
            let handle = raw as HANDLE;
            loop {
                let r = unsafe { WaitForSingleObject(handle, INFINITE) };
                if r != WAIT_OBJECT_0 {
                    break;
                }
                f();
            }
        })
        .ok();
}

/// Señala un evento creado por otra instancia. Devuelve `false` si no existe.
pub fn signal_event(name: &str) -> bool {
    let name = wide(name);
    unsafe {
        let h = OpenEventW(EVENT_MODIFY_STATE, 0, name.as_ptr());
        if h.is_null() {
            return false;
        }
        // Dejamos que la otra instancia pueda traer su ventana al frente.
        AllowSetForegroundWindow(ASFW_ANY);
        let ok = SetEvent(h) != 0;
        CloseHandle(h);
        ok
    }
}

pub fn focus_window(hwnd: isize) {
    if hwnd == 0 {
        return;
    }
    unsafe {
        let h = hwnd as *mut c_void;
        ShowWindow(h, SW_RESTORE);
        SetForegroundWindow(h);
    }
}

/// PID del proceso cuya ventana está en primer plano.
pub fn foreground_pid() -> Option<u32> {
    let mut pid = 0u32;
    unsafe {
        let h = GetForegroundWindow();
        if h.is_null() {
            return None;
        }
        GetWindowThreadProcessId(h, &mut pid);
    }
    (pid != 0).then_some(pid)
}

/// Primera ventana visible y con título de alguno de esos procesos.
pub fn visible_window(pids: &[u32]) -> Option<isize> {
    struct Search<'a> {
        pids: &'a [u32],
        found: Option<isize>,
    }
    unsafe extern "system" fn check(h: HWND, param: LPARAM) -> BOOL {
        let search = unsafe { &mut *(param as *mut Search) };
        let mut pid = 0u32;
        let matches = unsafe {
            GetWindowThreadProcessId(h, &mut pid);
            search.pids.contains(&pid) && IsWindowVisible(h) != 0 && GetWindowTextLengthW(h) > 0
        };
        if matches {
            search.found = Some(h as isize);
        }
        // 0 detiene la enumeración.
        (!matches) as BOOL
    }
    if pids.is_empty() {
        return None;
    }
    let mut search = Search { pids, found: None };
    unsafe { EnumWindows(Some(check), &mut search as *mut Search as LPARAM) };
    search.found
}

/// Trae al frente la ventana de otro programa sin desmaximizarla.
pub fn bring_to_front(hwnd: isize) {
    unsafe {
        let h = hwnd as HWND;
        if IsIconic(h) != 0 {
            ShowWindow(h, SW_RESTORE);
        }
        SetForegroundWindow(h);
    }
}

pub fn message_box(title: &str, text: &str, error: bool) {
    let t = wide(title);
    let m = wide(text);
    let icon = if error { MB_ICONERROR } else { MB_ICONINFORMATION };
    unsafe {
        MessageBoxW(std::ptr::null_mut(), m.as_ptr(), t.as_ptr(), MB_OK | icon);
    }
}

// --- IApplicationActivationManager (activar apps MSIX con argumentos) ---

const CLSID_APPLICATION_ACTIVATION_MANAGER: GUID =
    GUID::from_u128(0x45ba127d_10a8_46ea_8ab7_56ea9078943c);
const IID_IAPPLICATION_ACTIVATION_MANAGER: GUID =
    GUID::from_u128(0x2e941141_7f97_4756_ba1d_9decde894a3d);

#[repr(C)]
struct ActivationManagerVtbl {
    query_interface: usize,
    add_ref: usize,
    release: unsafe extern "system" fn(this: *mut c_void) -> u32,
    activate_application: unsafe extern "system" fn(
        this: *mut c_void,
        app_user_model_id: PCWSTR,
        arguments: PCWSTR,
        options: i32,
        process_id: *mut u32,
    ) -> HRESULT,
}

/// Activa una app empaquetada por su AppUserModelID pasándole argumentos,
/// conservando la identidad del paquete. Devuelve el PID.
pub fn activate_packaged(aumid: &str, args: &str) -> Result<u32> {
    let aumid_w = wide(aumid);
    let args_w = wide(args);
    unsafe {
        // Puede devolver S_FALSE o RPC_E_CHANGED_MODE si ya estaba
        // inicializado: en ambos casos COM es usable.
        let _ = CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32);
        let mut obj: *mut c_void = std::ptr::null_mut();
        let hr = CoCreateInstance(
            &CLSID_APPLICATION_ACTIVATION_MANAGER,
            std::ptr::null_mut(),
            CLSCTX_LOCAL_SERVER,
            &IID_IAPPLICATION_ACTIVATION_MANAGER,
            &mut obj,
        );
        if hr < 0 || obj.is_null() {
            bail!("CoCreateInstance(ApplicationActivationManager) falló: 0x{hr:08X}");
        }
        let vtbl = *(obj as *const *const ActivationManagerVtbl);
        let mut pid = 0u32;
        let hr = ((*vtbl).activate_application)(obj, aumid_w.as_ptr(), args_w.as_ptr(), 0, &mut pid);
        ((*vtbl).release)(obj);
        if hr < 0 {
            bail!("ActivateApplication({aumid}) falló: 0x{hr:08X}");
        }
        Ok(pid)
    }
}
