# Claude Switcher

Launcher minimalista para **Windows** que permite usar **Claude Desktop con varias cuentas** y cambiar entre ellas en un clic, desde una ventana compacta o desde el icono de la bandeja del sistema. Está escrito en Rust (egui + tray-icon): un único `.exe` de ~6 MB, sin instalador ni dependencias.

![Claude Switcher: lista de cuentas, edición y ajustes](assets/screenshot.png)

## Cómo funciona

Claude Desktop es una app Electron. Si se lanza con `--user-data-dir=<carpeta>`, usa esa carpeta para todo su estado (sesión, cookies, ajustes, `claude_desktop_config.json`, MCP...). Claude Switcher le da a cada cuenta su propia carpeta:

| Cuenta | Cómo se lanza | Datos |
| --- | --- | --- |
| **Estándar** (una sola) | `claude.exe` normal | La carpeta de siempre (`%APPDATA%\Claude`), con la sesión que ya tengas |
| **Aislada** | `claude.exe --user-data-dir=…` | `%APPDATA%\ClaudeSwitcher\profiles\<id>\desktop` |

Al cambiar de cuenta, el launcher cierra la instancia abierta (primero de forma ordenada y, si no responde, forzando), abre la elegida y comprueba que su ventana aparece; si no, avisa. Si desactivas **Una cuenta a la vez**, puedes tener varias abiertas a la vez.

### Detección de lo que está abierto

El launcher vigila los procesos de Claude aunque no los haya abierto él (menú Inicio, barra de tareas, inicio automático, reinicio tras una actualización) y tanto si vienen del instalador clásico como de Microsoft Store. La **cuenta activa** (la resaltada, que recibe los enlaces `claude://`) es la de la última ventana de Claude que has usado, no solo la última abierta desde el launcher.

Cada instancia se identifica por su **carpeta de datos**, no por el correo con el que has iniciado sesión: si dentro de una cuenta entras con el usuario de la otra, el launcher no puede saberlo.

### Claude Code (opcional, por cuenta)

En cada cuenta puedes elegir **Claude Code: Compartido / Aislado**. Por defecto es *Compartido*, así que las sesiones de Claude Code que lanza Desktop usan tu `~/.claude`. Con *Aislado*, Desktop arranca con `CLAUDE_CONFIG_DIR=%APPDATA%\ClaudeSwitcher\profiles\<id>\claude-code`, así que credenciales y ajustes de Claude Code quedan separados por cuenta.

### Inicio de sesión (`claude://`)

Al iniciar sesión desde el navegador, Claude vuelve a la app con un enlace `claude://…`. Windows lo abriría siempre con la cuenta estándar. Con **Enrutar inicio de sesión** (activado por defecto), Claude Switcher se registra como manejador de `claude://` en `HKCU` y reenvía el enlace a la **cuenta activa**. Al desactivarlo se restaura el manejador original. Claude vuelve a registrarse al arrancar, así que, mientras el launcher está abierto, se vuelve a tomar el control cada pocos segundos.

## Uso

1. Descarga `claude-switcher.exe` (de *Actions → artifacts* o de *Releases*) o compílalo (ver abajo).
2. Ábrelo. Detecta Claude Desktop tanto con el **instalador clásico** (`%LOCALAPPDATA%\AnthropicClaude`) como en la versión de **Microsoft Store / MSIX**. Si no lo encuentra, en **Ajustes** puedes poner la ruta a `claude.exe` a mano.
3. Vienen dos cuentas creadas: **Cuenta principal** (datos estándar, tu sesión actual) y **Cuenta secundaria** (aislada). Abre la secundaria e inicia sesión con tu otra cuenta: solo hace falta la primera vez.
4. A partir de ahí, cambia de cuenta con:
   - un clic en la tarjeta, o las teclas **1–9** con el launcher abierto;
   - **clic izquierdo** en el icono de la bandeja para mostrar u ocultar el launcher;
   - **clic derecho** en el icono de la bandeja para ver el menú con todas las cuentas.

Al pasar el ratón por una cuenta abierta aparece **✕**, que cierra solo esa cuenta. Con varias abiertas, el menú de la bandeja también permite cerrarlas por separado.

El botón `···` de cada tarjeta sirve para renombrarla, cambiar sus datos (Estándar/Aislados), aislar Claude Code o eliminarla. Al eliminar una cuenta, su carpeta **no** se borra.

### Ajustes

- **Una cuenta a la vez**: cierra la otra instancia al cambiar de cuenta. Desactívalo para tener varias abiertas.
- **Ocultar al abrir**: el launcher vuelve a la bandeja después de abrir una cuenta.
- **Iniciar con Windows**: el launcher arranca con el PC (`HKCU\…\Run`). Al activarlo puedes elegir qué pasa **al arrancar el PC**:
  - *Nada*: espera oculto en la bandeja.
  - *Preguntar*: muestra el launcher para que elijas.
  - *Abrir cuentas*: abre las que marques, una o varias (aunque esté activado *Una cuenta a la vez*).

  Si Claude también se inicia solo con Windows, desactívalo en sus propios ajustes: siempre abre la cuenta estándar.
- **Enrutar inicio de sesión**: ver la sección anterior.

### Línea de comandos

```
claude-switcher.exe                     abre el launcher (o trae al frente el que ya esté abierto)
claude-switcher.exe --tray              arranca oculto en la bandeja
claude-switcher.exe --startup           como al iniciar Windows: abre las cuentas elegidas en Ajustes
claude-switcher.exe --launch 2          abre una cuenta por número, id o nombre
claude-switcher.exe --open-url <url>    reenvía un enlace claude:// a la cuenta activa
```

Puedes crear accesos directos del escritorio con `--launch "Cuenta secundaria"`, por ejemplo.

La configuración se guarda en `%APPDATA%\ClaudeSwitcher\config.json`.

## Compilar

Con Rust estable en Windows:

```powershell
cargo build --release
# target\release\claude-switcher.exe
```

Desde Linux (compilación cruzada con MinGW):

```bash
rustup target add x86_64-pc-windows-gnu
sudo apt install mingw-w64
cargo build --release --target x86_64-pc-windows-gnu
```

En Linux, `cargo run` abre solo una **vista previa** de la interfaz con datos ficticios, pensada para trabajar el diseño. No controla Claude. `CS_PREVIEW_VIEW=edit|settings`, `CS_PREVIEW_RUNNING=cuenta-1` y `CS_PREVIEW_AUTOSTART=1` cambian lo que muestra.

El CI (`.github/workflows/build.yml`) ejecuta los tests, clippy y la compilación en `windows-latest`. Sube el `.exe` como artefacto y lo publica como release cuando se hace push de una etiqueta `v*`.

## Limitaciones conocidas

- Anthropic no da soporte oficial a este método: es un uso de la opción estándar de Electron `--user-data-dir`, y una actualización de Claude Desktop podría cambiar su comportamiento.
- **Versión de Microsoft Store**: la cuenta estándar se activa como app empaquetada (con su identidad y sus datos virtualizados), así que *Claude Code aislado* no se aplica a esa cuenta. Las cuentas aisladas se lanzan ejecutando `claude.exe` del paquete directamente. Con el enrutado de `claude://` activo, Windows puede preguntar una vez con qué app abrir esos enlaces; elige *Claude Switcher*.
- Si dos cuentas están abiertas a la vez, las notificaciones y el icono de bandeja de Claude se duplican.
- Antes de borrar `claude-switcher.exe`, desactiva **Enrutar inicio de sesión** para devolver `claude://` a Claude.

## Estructura

```
src/
  main.rs       argumentos, instancia única y arranque
  app.rs        estado, comandos y monitor de procesos
  ui.rs         interfaz (tema monocromo, tarjetas, vistas)
  tray.rs       icono y menú de la bandeja
  claude.rs     detección (clásico/MSIX), lanzamiento y cierre de Claude
  config.rs     cuentas y ajustes (JSON)
  registry.rs   claude:// e inicio con Windows (HKCU)
  winapi.rs     mutex, eventos con nombre, activación MSIX
  icon_gen.rs   icono procedural (bandeja, ventana y .exe)
  stub.rs       sustitutos para la vista previa fuera de Windows
```
