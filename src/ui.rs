//! Interfaz: estética de launcher minimalista, oscura y monocroma.

use std::sync::Arc;

use eframe::egui::{
    self, Align2, Color32, CornerRadius, CursorIcon, FontData, FontDefinitions, FontFamily, FontId,
    Key, Margin, Pos2, Rect, Response, Sense, Stroke, StrokeKind, TextureOptions, Ui, UiBuilder,
    pos2, vec2,
};

use crate::app::{Cmd, SwitcherApp, View};
use crate::config::{Profile, StartupMode, app_dir};
use crate::icon_gen;

// ------------------------------------------------------------------ Paleta

const BG: Color32 = Color32::from_rgb(10, 10, 11);
const CARD: Color32 = Color32::from_rgb(20, 20, 22);
const CARD_HOVER: Color32 = Color32::from_rgb(27, 27, 30);
const CARD_ACTIVE: Color32 = Color32::from_rgb(24, 24, 27);
const BORDER: Color32 = Color32::from_rgb(34, 34, 38);
const BORDER_STRONG: Color32 = Color32::from_rgb(63, 63, 70);
const TEXT: Color32 = Color32::from_rgb(244, 244, 245);
const MUTED: Color32 = Color32::from_rgb(140, 140, 148);
const FAINT: Color32 = Color32::from_rgb(82, 82, 90);
const AVATAR: Color32 = Color32::from_rgb(32, 32, 36);

const PAD: f32 = 18.0;
const RADIUS: u8 = 10;

fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semibold".into()))
}

fn regular(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

// ------------------------------------------------------------------- Tema

pub fn install_theme(ctx: &egui::Context) {
    ctx.set_fonts(load_fonts());
    ctx.set_theme(egui::ThemePreference::Dark);

    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = BG;
    visuals.window_fill = BG;
    visuals.extreme_bg_color = CARD;
    visuals.faint_bg_color = CARD;
    visuals.override_text_color = None;
    visuals.hyperlink_color = TEXT;
    visuals.selection.bg_fill = BORDER_STRONG;
    visuals.selection.stroke = Stroke::new(1.0, TEXT);
    visuals.text_cursor.stroke = Stroke::new(1.5, TEXT);
    for w in [
        &mut visuals.widgets.noninteractive,
        &mut visuals.widgets.inactive,
        &mut visuals.widgets.hovered,
        &mut visuals.widgets.active,
        &mut visuals.widgets.open,
    ] {
        w.corner_radius = CornerRadius::same(8);
        w.bg_stroke = Stroke::new(1.0, BORDER);
        w.fg_stroke = Stroke::new(1.0, TEXT);
        w.bg_fill = CARD;
        w.weak_bg_fill = CARD;
    }
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, BORDER_STRONG);
    visuals.widgets.active.bg_stroke = Stroke::new(1.0, MUTED);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, MUTED);
    ctx.set_visuals_of(egui::Theme::Dark, visuals);

    ctx.all_styles_mut(|style| {
        use egui::TextStyle::*;
        style.text_styles = [
            (Heading, regular(17.0)),
            (Body, regular(13.5)),
            (Button, regular(13.5)),
            (Small, regular(11.5)),
            (Monospace, FontId::monospace(12.0)),
        ]
        .into();
        style.spacing.item_spacing = vec2(8.0, 8.0);
        style.spacing.button_padding = vec2(12.0, 7.0);
        style.interaction.selectable_labels = false;
    });
}

/// Usa Segoe UI (la fuente de Windows) si está disponible; si no, las de egui.
fn load_fonts() -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    let defaults = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();

    let font_dir = std::env::var_os("WINDIR")
        .map(|w| std::path::PathBuf::from(w).join("Fonts"))
        .unwrap_or_else(|| "C:\\Windows\\Fonts".into());
    let regular = std::fs::read(font_dir.join("segoeui.ttf")).ok();
    let semibold = std::fs::read(font_dir.join("seguisb.ttf"))
        .ok()
        .or_else(|| std::fs::read(font_dir.join("segoeuib.ttf")).ok());

    let mut proportional = defaults.clone();
    if let Some(bytes) = regular {
        fonts
            .font_data
            .insert("segoe".into(), Arc::new(FontData::from_owned(bytes)));
        proportional.insert(0, "segoe".into());
    }
    let mut semi = proportional.clone();
    if let Some(bytes) = semibold {
        fonts
            .font_data
            .insert("segoe-sb".into(), Arc::new(FontData::from_owned(bytes)));
        semi.insert(0, "segoe-sb".into());
    }
    fonts.families.insert(FontFamily::Proportional, proportional);
    fonts.families.insert(FontFamily::Name("semibold".into()), semi);
    fonts
}

// ------------------------------------------------------------- Ventana raíz

pub fn draw(app: &mut SwitcherApp, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    app.take_pending_focus();
    handle_keys(app, &ctx);

    if app.logo.is_none() {
        let size = 64;
        let image = egui::ColorImage::from_rgba_unmultiplied(
            [size, size],
            &icon_gen::render_rgba(size as u32),
        );
        app.logo = Some(ctx.load_texture("logo", image, TextureOptions::LINEAR));
    }

    // La ventana se adapta a la vista: compacta en la lista, más alta al editar.
    let wanted = crate::app::view_height(&app.view, app.cfg.profiles.len());
    if (wanted - app.height).abs() > 0.5 {
        app.height = wanted;
        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(vec2(
            crate::app::WINDOW_W,
            wanted,
        )));
    }

    let full = ui.max_rect();
    ui.painter().rect(
        full.shrink(0.5),
        CornerRadius::same(14),
        BG,
        Stroke::new(1.0, BORDER),
        StrokeKind::Inside,
    );

    let header = Rect::from_min_size(full.min, vec2(full.width(), 78.0));
    let footer = Rect::from_min_max(pos2(full.left(), full.bottom() - 46.0), full.max);
    let body = Rect::from_min_max(
        pos2(full.left() + PAD, header.bottom() + 4.0),
        pos2(full.right() - PAD, footer.top() - 8.0),
    );

    let mut h = ui.new_child(UiBuilder::new().max_rect(header));
    title_bar(app, &mut h);

    let mut b = ui.new_child(UiBuilder::new().max_rect(body));
    match app.view.clone() {
        View::List => list_view(app, &mut b),
        View::Edit(id) => edit_view(app, &mut b, &id),
        View::Settings => settings_view(app, &mut b),
    }

    let mut f = ui.new_child(UiBuilder::new().max_rect(footer));
    footer_bar(app, &mut f);

    if app.busy.is_some() || app.toast.is_some() {
        ctx.request_repaint_after(std::time::Duration::from_millis(60));
    }
}

fn handle_keys(app: &mut SwitcherApp, ctx: &egui::Context) {
    let typing = ctx.memory(|m| m.focused().is_some());
    if ctx.input(|i| i.key_pressed(Key::Escape)) {
        if app.view == View::List {
            app.hide();
        } else {
            app.view = View::List;
            app.confirm_delete = false;
        }
        return;
    }
    if typing || app.view != View::List {
        return;
    }
    const KEYS: [Key; 9] = [
        Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7, Key::Num8,
        Key::Num9,
    ];
    for (i, key) in KEYS.iter().enumerate() {
        if ctx.input(|inp| inp.key_pressed(*key))
            && let Some(p) = app.cfg.profiles.get(i)
        {
            let id = p.id.clone();
            app.launch(&id);
            return;
        }
    }
}

// --------------------------------------------------------------- Cabecera

fn title_bar(app: &mut SwitcherApp, ui: &mut Ui) {
    let rect = ui.max_rect();
    let drag = ui.interact(rect, ui.scope_id().with("drag"), Sense::click_and_drag());
    if drag.drag_started() {
        ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
    }

    let painter = ui.painter().clone();
    let top = rect.top() + 28.0;

    if let Some(logo) = &app.logo {
        let r = Rect::from_center_size(pos2(rect.left() + PAD + 11.0, top), vec2(22.0, 22.0));
        painter.image(
            logo.id(),
            r,
            Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
            Color32::WHITE,
        );
    }
    painter.text(
        pos2(rect.left() + PAD + 32.0, top),
        Align2::LEFT_CENTER,
        "Claude Switcher",
        semibold(14.5),
        TEXT,
    );

    let subtitle = if app.detecting && app.install.is_none() {
        "Buscando Claude Desktop…".to_string()
    } else if let Some(inst) = &app.install {
        inst.describe()
    } else {
        "Claude Desktop no encontrado · revisa Ajustes".to_string()
    };
    painter.text(
        pos2(rect.left() + PAD, top + 28.0),
        Align2::LEFT_CENTER,
        subtitle,
        regular(11.5),
        MUTED,
    );

    // Botones de la derecha: ajustes · ocultar · cerrar (a la bandeja).
    let mut x = rect.right() - PAD - 12.0;
    let close = icon_button(ui, pos2(x, top), "close", Glyph::Close);
    x -= 32.0;
    let min = icon_button(ui, pos2(x, top), "min", Glyph::Minimize);
    x -= 32.0;
    let settings_active = app.view == View::Settings;
    let settings = icon_button(ui, pos2(x, top), "settings", Glyph::Gear);
    if settings_active {
        painter.circle_filled(pos2(x, top + 15.0), 1.6, TEXT);
    }

    if close.on_hover_text("Ocultar en la bandeja").clicked() || min.clicked() {
        app.minimize();
    }
    if settings.on_hover_text("Ajustes").clicked() {
        app.view = if settings_active { View::List } else { View::Settings };
        app.confirm_delete = false;
    }
}

// ------------------------------------------------------------------ Lista

fn list_view(app: &mut SwitcherApp, ui: &mut Ui) {
    section_label(ui, "CUENTAS");
    ui.add_space(2.0);

    let mut open: Option<String> = None;
    let mut edit: Option<String> = None;
    let mut close: Option<String> = None;

    egui::ScrollArea::vertical()
        .auto_shrink([false, true])
        .max_height(ui.available_height() - 52.0)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            let profiles = app.cfg.profiles.clone();
            let active = app.cfg.active_profile().map(|p| p.id.clone());
            for (i, p) in profiles.iter().enumerate() {
                let state = CardState {
                    index: i,
                    active: active.as_deref() == Some(p.id.as_str()),
                    running: app.running.is_open(&p.id),
                    busy: app.busy.as_ref().is_some_and(|b| *b == p.id),
                };
                match profile_card(ui, p, &state) {
                    CardAction::Open => open = Some(p.id.clone()),
                    CardAction::Edit => edit = Some(p.id.clone()),
                    CardAction::Close => close = Some(p.id.clone()),
                    CardAction::None => {}
                }
            }
        });

    ui.add_space(4.0);
    if dashed_button(ui, "Añadir cuenta").clicked() {
        app.add_profile();
    }

    if let Some(id) = open {
        app.launch(&id);
    }
    if let Some(id) = close {
        app.close_account(&id);
    }
    if let Some(id) = edit {
        app.confirm_delete = false;
        app.view = View::Edit(id);
    }
}

struct CardState {
    index: usize,
    active: bool,
    running: bool,
    busy: bool,
}

enum CardAction {
    None,
    Open,
    Edit,
    Close,
}

fn profile_card(ui: &mut Ui, p: &Profile, s: &CardState) -> CardAction {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 64.0), Sense::click());
    let edit_rect = Rect::from_center_size(pos2(rect.right() - 22.0, rect.center().y), vec2(28.0, 28.0));
    let edit = ui.interact(edit_rect, ui.scope_id().with(("edit", &p.id)), Sense::click());
    let close_rect = edit_rect.translate(vec2(-28.0, 0.0));
    let close = (s.running && !s.busy)
        .then(|| ui.interact(close_rect, ui.scope_id().with(("close", &p.id)), Sense::click()));
    let close_hovered = close.as_ref().is_some_and(|c| c.hovered());
    let hovered = resp.hovered() || edit.hovered() || close_hovered;
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);

    let painter = ui.painter_at(rect.expand(1.0));
    let fill = if hovered {
        CARD_HOVER
    } else if s.active {
        CARD_ACTIVE
    } else {
        CARD
    };
    let stroke = if s.active { BORDER_STRONG } else { BORDER };
    painter.rect(rect, CornerRadius::same(RADIUS), fill, Stroke::new(1.0, stroke), StrokeKind::Inside);

    // Marca lateral de la cuenta activa.
    if s.active {
        let bar = Rect::from_center_size(pos2(rect.left() + 1.5, rect.center().y), vec2(3.0, 22.0));
        painter.rect_filled(bar, CornerRadius::same(2), TEXT);
    }

    // Avatar con iniciales.
    let c = pos2(rect.left() + 16.0 + 18.0, rect.center().y);
    if s.active {
        painter.circle_filled(c, 18.0, TEXT);
        painter.text(c, Align2::CENTER_CENTER, p.initials(), semibold(13.0), BG);
    } else {
        painter.circle(c, 18.0, AVATAR, Stroke::new(1.0, BORDER_STRONG));
        painter.text(c, Align2::CENTER_CENTER, p.initials(), semibold(13.0), TEXT);
    }
    if s.running {
        let d = c + vec2(13.0, 13.0);
        painter.circle(d, 4.5, TEXT, Stroke::new(2.0, fill));
    }

    // Textos.
    let text_x = rect.left() + 66.0;
    let name = painter.layout_no_wrap(ellipsize(&p.name, 26), semibold(14.0), TEXT);
    painter.galley(pos2(text_x, rect.center().y - 19.0), name, TEXT);

    let mut sub = if p.use_default_data {
        "Datos estándar de Claude".to_string()
    } else {
        "Perfil aislado".to_string()
    };
    if p.isolate_claude_code {
        sub.push_str(" · Code aislado");
    }
    painter.text(
        pos2(text_x, rect.center().y + 10.0),
        Align2::LEFT_CENTER,
        sub,
        regular(11.5),
        MUTED,
    );

    // Estado a la derecha.
    let right = if hovered && close.is_some() { close_rect.left() } else { edit_rect.left() } - 6.0;
    let cy = rect.center().y;
    if s.busy {
        let r = Rect::from_center_size(pos2(right - 8.0, cy), vec2(14.0, 14.0));
        egui::Spinner::new().color(TEXT).paint_at(ui, r);
    } else if hovered {
        let label = if s.running { "Mostrar" } else { "Abrir" };
        let g = painter.layout_no_wrap(label.to_string(), semibold(12.0), TEXT);
        let w = g.size().x;
        painter.galley(pos2(right - 16.0 - w, cy - g.size().y / 2.0), g, TEXT);
        paint_glyph(&painter, pos2(right - 6.0, cy), Glyph::Arrow, TEXT);
    } else if s.running {
        let g = painter.layout_no_wrap("abierta".to_string(), regular(11.5), MUTED);
        let w = g.size().x;
        painter.galley(pos2(right - w, cy - g.size().y / 2.0), g, MUTED);
    } else if s.index < 9 {
        let k = Rect::from_center_size(pos2(right - 9.0, cy), vec2(18.0, 18.0));
        painter.rect_stroke(k, CornerRadius::same(5), Stroke::new(1.0, BORDER_STRONG), StrokeKind::Inside);
        painter.text(k.center(), Align2::CENTER_CENTER, (s.index + 1).to_string(), regular(10.5), FAINT);
    }

    // Cerrar solo esta cuenta.
    if hovered && close.is_some() {
        if close_hovered {
            painter.rect_filled(close_rect, CornerRadius::same(7), BORDER);
        }
        paint_glyph(&painter, close_rect.center(), Glyph::Close, TEXT);
    }

    // Botón "más".
    if edit.hovered() {
        painter.rect_filled(edit_rect, CornerRadius::same(7), BORDER);
    }
    paint_glyph(
        &painter,
        edit_rect.center(),
        Glyph::More,
        if hovered { TEXT } else { FAINT },
    );

    if edit.on_hover_text("Editar cuenta").clicked() {
        CardAction::Edit
    } else if close.is_some_and(|c| c.on_hover_text("Cerrar esta cuenta").clicked()) {
        CardAction::Close
    } else if resp.clicked() {
        CardAction::Open
    } else {
        CardAction::None
    }
}

// ------------------------------------------------------------------ Edición

fn edit_view(app: &mut SwitcherApp, ui: &mut Ui, id: &str) {
    let Some(idx) = app.cfg.profiles.iter().position(|p| p.id == id) else {
        app.view = View::List;
        return;
    };
    if back_header(ui, "Editar cuenta") {
        app.view = View::List;
        app.confirm_delete = false;
        return;
    }
    let running = app.running.is_open(id);
    let mut changed = false;

    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .max_height(ui.available_height() - 48.0)
        .show(ui, |ui| {
            section_label(ui, "NOMBRE");
            let name = &mut app.cfg.profiles[idx].name;
            let r = ui.add(
                egui::TextEdit::singleline(name)
                    .desired_width(f32::INFINITY)
                    .font(regular(14.0))
                    .margin(Margin::symmetric(10, 8))
                    .hint_text("Nombre de la cuenta"),
            );
            changed |= r.changed();
            ui.add_space(10.0);

            section_label(ui, "DATOS DE CLAUDE DESKTOP");
            let mut mode = if app.cfg.profiles[idx].use_default_data { 0 } else { 1 };
            if segmented(ui, "data", &["Estándar", "Aislados"], &mut mode) {
                app.cfg.set_default_data(id, mode == 0);
                changed = true;
            }
            let p = app.cfg.profiles[idx].clone();
            let help = if p.use_default_data {
                "Usa la carpeta normal de Claude, con la sesión que ya tengas iniciada. Solo una cuenta puede usarla.".to_string()
            } else {
                "Carpeta propia para esta cuenta: sesión, ajustes y MCP independientes.".to_string()
            };
            help_text(ui, &help);
            if let Some(dir) = p.desktop_data_dir() {
                path_row(app, ui, dir);
            }
            ui.add_space(10.0);

            section_label(ui, "CLAUDE CODE");
            let mut code = if app.cfg.profiles[idx].isolate_claude_code { 1 } else { 0 };
            if segmented(ui, "code", &["Compartido", "Aislado"], &mut code) {
                app.cfg.profiles[idx].isolate_claude_code = code == 1;
                changed = true;
            }
            let p = app.cfg.profiles[idx].clone();
            let msix_default = p.use_default_data
                && matches!(
                    app.install.as_ref().map(|i| &i.kind),
                    Some(crate::claude::InstallKind::Msix { .. })
                );
            let help = if !p.isolate_claude_code {
                "Las sesiones de Claude Code usan tu ~/.claude de siempre."
            } else if msix_default {
                "Aviso: con la versión de Microsoft Store, la cuenta estándar no puede recibir CLAUDE_CONFIG_DIR."
            } else {
                "Claude Code recibe CLAUDE_CONFIG_DIR propio: credenciales y ajustes separados."
            };
            help_text(ui, help);
            if let Some(dir) = p.claude_code_dir() {
                path_row(app, ui, dir);
            }

            if running && changed {
                ui.add_space(6.0);
                help_text(ui, "Cierra y vuelve a abrir esta cuenta para aplicar los cambios.");
            }
        });

    if changed {
        app.save();
    }

    // Botonera inferior.
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        let label = if app.confirm_delete {
            "¿Eliminar? Pulsa otra vez"
        } else {
            "Eliminar"
        };
        let can_delete = app.cfg.profiles.len() > 1;
        let del = ghost_button(ui, label, can_delete, app.confirm_delete);
        if del.clicked() {
            if app.confirm_delete {
                let id = id.to_string();
                app.delete_profile(&id);
                app.confirm_delete = false;
                return;
            }
            app.confirm_delete = true;
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if primary_button(ui, "Listo").clicked() {
                app.view = View::List;
                app.confirm_delete = false;
            }
        });
    });
}

fn path_row(app: &mut SwitcherApp, ui: &mut Ui, dir: std::path::PathBuf) {
    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new(ellipsize_middle(&dir.display().to_string(), 44))
                .font(FontId::monospace(11.0))
                .color(FAINT),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if link(ui, "Abrir").clicked() {
                app.open_folder(dir.clone());
            }
        });
    });
}

// ----------------------------------------------------------------- Ajustes

/// Qué abrir al arrancar el PC.
fn startup_section(app: &mut SwitcherApp, ui: &mut Ui) {
    const MODES: [StartupMode; 3] = [StartupMode::Nothing, StartupMode::Ask, StartupMode::Open];
    ui.add_space(8.0);
    section_label(ui, "AL ARRANCAR EL PC");
    let mut selected = MODES
        .iter()
        .position(|m| *m == app.cfg.settings.startup)
        .unwrap_or(0);
    if segmented(ui, "startup", &["Nada", "Preguntar", "Abrir cuentas"], &mut selected) {
        app.cfg.settings.startup = MODES[selected];
        app.save();
    }
    match app.cfg.settings.startup {
        StartupMode::Nothing => help_text(ui, "El launcher espera oculto en la bandeja."),
        StartupMode::Ask => help_text(ui, "Se muestra el launcher para que elijas la cuenta."),
        StartupMode::Open => {
            for i in 0..app.cfg.profiles.len() {
                let p = &app.cfg.profiles[i];
                let desc = if p.open_at_startup { "Se abre al arrancar" } else { "No se abre" };
                if let Some(v) = setting_row(ui, &ellipsize(&p.name, 32), desc, p.open_at_startup) {
                    app.cfg.profiles[i].open_at_startup = v;
                    app.save();
                }
            }
        }
    }
    help_text(
        ui,
        "Si Claude también se inicia solo con Windows, desactívalo en sus propios ajustes para que no abra la cuenta estándar por su cuenta.",
    );
    ui.add_space(8.0);
}

fn settings_view(app: &mut SwitcherApp, ui: &mut Ui) {
    if back_header(ui, "Ajustes") {
        app.view = View::List;
        return;
    }
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            section_label(ui, "COMPORTAMIENTO");
            if let Some(v) = setting_row(
                ui,
                "Una cuenta a la vez",
                "Al cambiar de cuenta se cierra la otra. Desactívalo para tener varias abiertas.",
                app.cfg.settings.close_others_on_switch,
            ) {
                app.cfg.settings.close_others_on_switch = v;
                app.save();
            }
            if let Some(v) = setting_row(
                ui,
                "Ocultar al abrir",
                "El launcher vuelve a la bandeja tras abrir una cuenta.",
                app.cfg.settings.hide_after_launch,
            ) {
                app.cfg.settings.hide_after_launch = v;
                app.save();
            }
            if let Some(v) = setting_row(
                ui,
                "Iniciar con Windows",
                "El launcher arranca con el PC. Elige debajo qué abrir.",
                app.autostart,
            ) {
                app.set_autostart(v);
            }
            if app.autostart {
                startup_section(app, ui);
            }
            if let Some(v) = setting_row(
                ui,
                "Enrutar inicio de sesión",
                "Los enlaces claude:// (login desde el navegador) se abren en la cuenta activa y no en la estándar.",
                app.cfg.settings.route_deep_links,
            ) {
                app.set_route_deep_links(v);
            }

            ui.add_space(8.0);
            section_label(ui, "CLAUDE DESKTOP");
            let detected = match &app.install {
                Some(i) => i.exe.display().to_string(),
                None if app.detecting => "Buscando…".into(),
                None => "No encontrado".into(),
            };
            ui.label(
                egui::RichText::new(ellipsize_middle(&detected, 52))
                    .font(FontId::monospace(11.0))
                    .color(MUTED),
            );
            ui.add_space(2.0);
            ui.add(
                egui::TextEdit::singleline(&mut app.override_buf)
                    .desired_width(f32::INFINITY)
                    .font(regular(12.5))
                    .margin(Margin::symmetric(10, 7))
                    .hint_text("Ruta manual a claude.exe (opcional)"),
            );
            ui.horizontal(|ui| {
                if ghost_button(ui, "Aplicar ruta", true, false).clicked() {
                    app.apply_override();
                }
                if ghost_button(ui, "Detectar de nuevo", !app.detecting, false).clicked() {
                    app.redetect();
                }
            });

            ui.add_space(8.0);
            section_label(ui, "DATOS");
            ui.horizontal(|ui| {
                if ghost_button(ui, "Carpeta de perfiles", true, false).clicked() {
                    app.open_folder(app_dir());
                }
            });
            ui.add_space(10.0);
            help_text(
                ui,
                &format!(
                    "v{} · Atajos: 1–9 abrir cuenta · Esc ocultar",
                    env!("CARGO_PKG_VERSION")
                ),
            );
        });
}

// ----------------------------------------------------------------- Pie

fn footer_bar(app: &mut SwitcherApp, ui: &mut Ui) {
    let rect = ui.max_rect();
    let painter = ui.painter().clone();
    painter.line_segment(
        [pos2(rect.left() + 1.0, rect.top()), pos2(rect.right() - 1.0, rect.top())],
        Stroke::new(1.0, BORDER),
    );
    let cy = rect.center().y;

    let (text, color) = if let Some(t) = &app.toast {
        (t.text.clone(), if t.error { TEXT } else { MUTED })
    } else if app.running.accounts.len() > 1 {
        (format!("{} cuentas abiertas", app.running.accounts.len()), MUTED)
    } else if app.running.unknown > 0 && app.running.accounts.is_empty() {
        ("Claude abierto con otra carpeta de datos".to_string(), MUTED)
    } else if let Some(p) = app.cfg.active_profile() {
        let state = if app.running.is_open(&p.id) { "abierta" } else { "última usada" };
        let extra = if app.running.unknown > 0 { " · y otra sin identificar" } else { "" };
        (format!("{} · {}{}", p.name, state, extra), MUTED)
    } else {
        ("Elige una cuenta".to_string(), MUTED)
    };
    let error = app.toast.as_ref().is_some_and(|t| t.error);
    let mut x = rect.left() + PAD;
    if error {
        paint_glyph(&painter, pos2(x + 5.0, cy), Glyph::Alert, TEXT);
        x += 16.0;
    } else {
        let dot = if app.running.is_empty() { FAINT } else { TEXT };
        painter.circle_filled(pos2(x + 3.0, cy), 3.0, dot);
        x += 13.0;
    }
    painter.text(pos2(x, cy), Align2::LEFT_CENTER, ellipsize(&text, 40), regular(11.5), color);

    if !app.running.is_empty() {
        let r = Rect::from_min_size(pos2(rect.right() - PAD - 96.0, cy - 13.0), vec2(96.0, 26.0));
        let resp = ui.interact(r, ui.scope_id().with("close-claude"), Sense::click());
        let hovered = resp.hovered();
        painter.rect(
            r,
            CornerRadius::same(7),
            if hovered { CARD_HOVER } else { BG },
            Stroke::new(1.0, if hovered { BORDER_STRONG } else { BORDER }),
            StrokeKind::Inside,
        );
        painter.text(r.center(), Align2::CENTER_CENTER, if app.running.accounts.len() + app.running.unknown > 1 { "Cerrar todo" } else { "Cerrar Claude" }, regular(12.0), TEXT);
        if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            let _ = app.tx().send(Cmd::CloseClaude);
            ui.ctx().request_repaint();
        }
    }
}

// --------------------------------------------------------------- Widgets

fn section_label(ui: &mut Ui, text: &str) {
    let mut job = egui::text::LayoutJob::default();
    job.append(
        text,
        0.0,
        egui::TextFormat {
            font_id: semibold(10.5),
            color: FAINT,
            extra_letter_spacing: 1.2,
            ..Default::default()
        },
    );
    ui.label(job);
}

fn help_text(ui: &mut Ui, text: &str) {
    ui.label(egui::RichText::new(text).font(regular(11.5)).color(MUTED));
}

fn back_header(ui: &mut Ui, title: &str) -> bool {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
    let b = Rect::from_center_size(pos2(rect.left() + 12.0, rect.center().y), vec2(26.0, 26.0));
    let resp = ui.interact(b, ui.scope_id().with(("back", title)), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(b, CornerRadius::same(7), CARD_HOVER);
    }
    paint_glyph(ui.painter(), b.center(), Glyph::Back, TEXT);
    ui.painter().text(
        pos2(b.right() + 8.0, rect.center().y),
        Align2::LEFT_CENTER,
        title,
        semibold(15.0),
        TEXT,
    );
    ui.add_space(4.0);
    resp.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

fn setting_row(ui: &mut Ui, title: &str, desc: &str, value: bool) -> Option<bool> {
    let width = ui.available_width();
    let desc_galley = ui.painter().layout(
        desc.to_string(),
        regular(11.5),
        MUTED,
        width - 70.0,
    );
    let height = 22.0 + desc_galley.size().y + 14.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    let painter = ui.painter();
    let hovered = resp.hovered();
    painter.rect(
        rect,
        CornerRadius::same(RADIUS),
        if hovered { CARD_HOVER } else { CARD },
        Stroke::new(1.0, BORDER),
        StrokeKind::Inside,
    );
    painter.text(
        pos2(rect.left() + 14.0, rect.top() + 18.0),
        Align2::LEFT_CENTER,
        title,
        semibold(13.0),
        TEXT,
    );
    painter.galley(pos2(rect.left() + 14.0, rect.top() + 29.0), desc_galley, MUTED);

    let sw = Rect::from_center_size(pos2(rect.right() - 30.0, rect.center().y), vec2(34.0, 20.0));
    let t = ui.ctx().animate_bool(resp.id, value);
    let track = Color32::from_rgb(
        lerp(AVATAR.r(), TEXT.r(), t),
        lerp(AVATAR.g(), TEXT.g(), t),
        lerp(AVATAR.b(), TEXT.b(), t),
    );
    painter.rect(sw, CornerRadius::same(10), track, Stroke::new(1.0, if value { TEXT } else { BORDER_STRONG }), StrokeKind::Inside);
    let knob_x = sw.left() + 10.0 + t * 14.0;
    painter.circle_filled(pos2(knob_x, sw.center().y), 7.0, if value { BG } else { MUTED });

    if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
        Some(!value)
    } else {
        None
    }
}

fn lerp(a: u8, b: u8, t: f32) -> u8 {
    (a as f32 + (b as f32 - a as f32) * t).round() as u8
}

fn segmented(ui: &mut Ui, id: &str, options: &[&str], selected: &mut usize) -> bool {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(width, 34.0), Sense::hover());
    ui.painter().rect(
        rect,
        CornerRadius::same(9),
        CARD,
        Stroke::new(1.0, BORDER),
        StrokeKind::Inside,
    );
    let seg_w = (rect.width() - 6.0) / options.len() as f32;
    let mut changed = false;
    for (i, label) in options.iter().enumerate() {
        let r = Rect::from_min_size(
            pos2(rect.left() + 3.0 + i as f32 * seg_w, rect.top() + 3.0),
            vec2(seg_w, rect.height() - 6.0),
        );
        let resp = ui.interact(r, ui.scope_id().with((id, i)), Sense::click());
        let is_sel = *selected == i;
        if is_sel {
            ui.painter().rect_filled(r, CornerRadius::same(7), TEXT);
        } else if resp.hovered() {
            ui.painter().rect_filled(r, CornerRadius::same(7), CARD_HOVER);
        }
        ui.painter().text(
            r.center(),
            Align2::CENTER_CENTER,
            *label,
            if is_sel { semibold(12.5) } else { regular(12.5) },
            if is_sel { BG } else { MUTED },
        );
        if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() && !is_sel {
            *selected = i;
            changed = true;
        }
    }
    changed
}

fn primary_button(ui: &mut Ui, text: &str) -> Response {
    let g = ui.painter().layout_no_wrap(text.to_string(), semibold(13.0), BG);
    let size = vec2(g.size().x + 32.0, 32.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let fill = if resp.hovered() { Color32::WHITE } else { TEXT };
    ui.painter().rect_filled(rect, CornerRadius::same(8), fill);
    ui.painter().galley(rect.center() - g.size() / 2.0, g, BG);
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

fn ghost_button(ui: &mut Ui, text: &str, enabled: bool, emphasized: bool) -> Response {
    let color = if !enabled {
        FAINT
    } else if emphasized {
        BG
    } else {
        TEXT
    };
    let g = ui.painter().layout_no_wrap(text.to_string(), regular(12.5), color);
    let size = vec2(g.size().x + 26.0, 30.0);
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(size, sense);
    let hovered = enabled && resp.hovered();
    let (fill, stroke) = if emphasized {
        (TEXT, TEXT)
    } else if hovered {
        (CARD_HOVER, BORDER_STRONG)
    } else {
        (BG, BORDER)
    };
    ui.painter().rect(rect, CornerRadius::same(8), fill, Stroke::new(1.0, stroke), StrokeKind::Inside);
    ui.painter().galley(rect.center() - g.size() / 2.0, g, color);
    if enabled {
        resp.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        resp
    }
}

fn dashed_button(ui: &mut Ui, text: &str) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::click());
    let hovered = resp.hovered();
    let color = if hovered { TEXT } else { BORDER_STRONG };
    let painter = ui.painter();
    if hovered {
        painter.rect_filled(rect, CornerRadius::same(RADIUS), CARD);
    }
    // Borde discontinuo.
    let r = rect.shrink(0.5);
    let dash = 5.0;
    let gap = 4.0;
    let stroke = Stroke::new(1.0, color);
    let rad = RADIUS as f32;
    let mut segs: Vec<[Pos2; 2]> = Vec::new();
    let mut x = r.left() + rad;
    while x < r.right() - rad {
        let e = (x + dash).min(r.right() - rad);
        segs.push([pos2(x, r.top()), pos2(e, r.top())]);
        segs.push([pos2(x, r.bottom()), pos2(e, r.bottom())]);
        x += dash + gap;
    }
    let mut y = r.top() + rad;
    while y < r.bottom() - rad {
        let e = (y + dash).min(r.bottom() - rad);
        segs.push([pos2(r.left(), y), pos2(r.left(), e)]);
        segs.push([pos2(r.right(), y), pos2(r.right(), e)]);
        y += dash + gap;
    }
    for s in segs {
        painter.line_segment(s, stroke);
    }
    // Esquinas redondeadas (arcos aproximados).
    for (cx, cy, a0) in [
        (r.left() + rad, r.top() + rad, 180.0_f32),
        (r.right() - rad, r.top() + rad, 270.0),
        (r.right() - rad, r.bottom() - rad, 0.0),
        (r.left() + rad, r.bottom() - rad, 90.0),
    ] {
        let pts: Vec<Pos2> = (0..=6)
            .map(|i| {
                let a = (a0 + i as f32 * 15.0).to_radians();
                pos2(cx + rad * a.cos(), cy + rad * a.sin())
            })
            .collect();
        painter.add(egui::Shape::line(pts, stroke));
    }

    let text_color = if hovered { TEXT } else { MUTED };
    let g = painter.layout_no_wrap(text.to_string(), regular(13.0), text_color);
    let total = g.size().x + 18.0;
    let start = rect.center().x - total / 2.0;
    paint_glyph(painter, pos2(start + 6.0, rect.center().y), Glyph::Plus, text_color);
    painter.galley(pos2(start + 18.0, rect.center().y - g.size().y / 2.0), g, text_color);
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

fn link(ui: &mut Ui, text: &str) -> Response {
    let g = ui.painter().layout_no_wrap(text.to_string(), regular(11.5), MUTED);
    let (rect, resp) = ui.allocate_exact_size(g.size(), Sense::click());
    let color = if resp.hovered() { TEXT } else { MUTED };
    ui.painter().galley(rect.min, g, color);
    if resp.hovered() {
        ui.painter().line_segment(
            [pos2(rect.left(), rect.bottom()), pos2(rect.right(), rect.bottom())],
            Stroke::new(1.0, TEXT),
        );
    }
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

fn icon_button(ui: &mut Ui, center: Pos2, id: &str, glyph: Glyph) -> Response {
    let rect = Rect::from_center_size(center, vec2(28.0, 28.0));
    let resp = ui.interact(rect, ui.scope_id().with(("icon", id)), Sense::click());
    let hovered = resp.hovered();
    if hovered {
        ui.painter().rect_filled(rect, CornerRadius::same(7), CARD_HOVER);
    }
    paint_glyph(ui.painter(), center, glyph, if hovered { TEXT } else { MUTED });
    resp
}

#[derive(Clone, Copy)]
enum Glyph {
    Close,
    Minimize,
    Gear,
    Back,
    Arrow,
    More,
    Plus,
    Alert,
}

fn paint_glyph(p: &egui::Painter, c: Pos2, g: Glyph, color: Color32) {
    let s = Stroke::new(1.4, color);
    match g {
        Glyph::Close => {
            let d = 4.5;
            p.line_segment([c + vec2(-d, -d), c + vec2(d, d)], s);
            p.line_segment([c + vec2(-d, d), c + vec2(d, -d)], s);
        }
        Glyph::Minimize => {
            p.line_segment([c + vec2(-5.0, 0.0), c + vec2(5.0, 0.0)], s);
        }
        Glyph::Gear => {
            p.circle_stroke(c, 3.6, s);
            for i in 0..8 {
                let a = (i as f32 * 45.0 + 22.5).to_radians();
                let d = vec2(a.cos(), a.sin());
                p.line_segment([c + d * 4.6, c + d * 6.6], Stroke::new(1.8, color));
            }
            p.circle_stroke(c, 5.0, Stroke::new(1.2, color));
        }
        Glyph::Back => {
            p.line_segment([c + vec2(2.5, -5.0), c + vec2(-2.5, 0.0)], s);
            p.line_segment([c + vec2(-2.5, 0.0), c + vec2(2.5, 5.0)], s);
        }
        Glyph::Arrow => {
            p.line_segment([c + vec2(-5.0, 0.0), c + vec2(4.0, 0.0)], s);
            p.line_segment([c + vec2(0.5, -3.5), c + vec2(4.0, 0.0)], s);
            p.line_segment([c + vec2(0.5, 3.5), c + vec2(4.0, 0.0)], s);
        }
        Glyph::More => {
            for dx in [-5.0, 0.0, 5.0] {
                p.circle_filled(c + vec2(dx, 0.0), 1.5, color);
            }
        }
        Glyph::Plus => {
            p.line_segment([c + vec2(-5.0, 0.0), c + vec2(5.0, 0.0)], s);
            p.line_segment([c + vec2(0.0, -5.0), c + vec2(0.0, 5.0)], s);
        }
        Glyph::Alert => {
            p.circle_stroke(c, 5.5, s);
            p.line_segment([c + vec2(0.0, -2.8), c + vec2(0.0, 0.8)], s);
            p.circle_filled(c + vec2(0.0, 2.8), 0.8, color);
        }
    }
}

// --------------------------------------------------------------- Texto

fn ellipsize(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

fn ellipsize_middle(s: &str, max: usize) -> String {
    let n = s.chars().count();
    if n <= max {
        return s.to_string();
    }
    let keep = max.saturating_sub(1);
    let head = keep / 3;
    let tail = keep - head;
    let a: String = s.chars().take(head).collect();
    let b: String = s.chars().skip(n - tail).collect();
    format!("{a}…{b}")
}

