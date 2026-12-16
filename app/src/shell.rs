//! Desktop host for SolidCraft's ribbon, cards, icons and text styles.
use super::{ACCENT, DANGER, Studio, View, art, fonts, glyphs, ui};
use solidcraft_theme::{AccentRamp, TabAccent, Tokens};
use solidcraft_ui_kit::{CardSurface, icons, ribbon as r, type_face};
use solidcraft_ui_text::Catalog;
use ui::{Align2, Color32, FontId, Rect, Sense, Ui, pos2, vec2};

pub fn install(ctx: &ui::Context) {
    static EN: Catalog = Catalog::new("en", "English", solidcraft_ui_text::SHARED_ENGLISH);
    static IT: Catalog = Catalog::new(
        "it",
        "Italiano",
        r#"{"ui.view_compass_tip":"Vista {axis}"}"#,
    );
    static LANGUAGES: &[&Catalog] = &[&EN, &IT];
    solidcraft_ui_text::install(LANGUAGES);
    icons::install(&art::ICONS);
    glyphs::install();
    ctx.set_theme(ui::Theme::Dark);
    solidcraft_theme::set_dark(true);
    solidcraft_theme::apply(ctx);
    fonts::install(ctx);
}

#[derive(Default)]
pub struct LayoutState {
    hidden: bool,
    dialog: Option<Dialog>,
    reports: Option<crate::comparison::Reports>,
    query: String,
    path: String,
    a1: crate::a1::Export,
    sample: orca_rust_core::models::Sample,
}
#[derive(Clone, Copy, PartialEq)]
enum Dialog {
    Process,
    Open,
    Save,
    Commands(Option<usize>),
    Help,
    A1,
    Library,
    Compare,
}

const VIEWS: [(View, &str); 3] = [
    (View::Prepare, "Prepara"),
    (View::Layers, "Anteprima"),
    (View::Simulation, "Simulazione"),
];
type Command = (&'static str, &'static str, &'static str);
const GROUPS: &[(&str, &[Command])] = &[
    (
        "Modello",
        &[
            ("open", "Apri file", "Apri un file locale"),
            (
                "model",
                "Demo A1",
                "Carica l'esempio non planare e avvia la simulazione in pausa",
            ),
        ],
    ),
    (
        "Processo",
        &[
            ("flat", "Planare", "Usa strati orizzontali"),
            (
                "curve",
                "Non planare",
                "Segui la superficie con una transizione graduale",
            ),
            (
                "layers",
                "Affetta",
                "Calcola i percorsi e verifica le collisioni",
            ),
        ],
    ),
    (
        "Ispezione",
        &[
            ("simulate", "Simula", "Apri la simulazione della stampa"),
            (
                "head",
                "Testina",
                "Mostra gli ingombri stimati sulla traiettoria",
            ),
            (
                "travel",
                "Viaggi",
                "Mostra gli spostamenti senza estrusione",
            ),
        ],
    ),
    (
        "Vista",
        &[
            ("fit", "Adatta", "Centra il modello"),
            ("top", "Dall’alto", "Guarda lungo l’asse Z"),
            ("grid", "Griglia", "Mostra la griglia del piatto"),
        ],
    ),
    (
        "Esporta",
        &[(
            "save",
            "G-code sim.",
            "Salva il G-code per la sola simulazione",
        )],
    ),
];

fn child(u: &mut Ui, id: &str, rect: Rect) -> Ui {
    let mut c = u.new_child(
        ui::UiBuilder::new()
            .id_salt(id)
            .max_rect(rect)
            .layout(ui::Layout::top_down(ui::Align::Min)),
    );
    c.set_clip_rect(rect.intersect(u.clip_rect()));
    c
}
fn card(u: &Ui, rect: Rect, fill: Color32) {
    let t = Tokens::get();
    t.container_rect(u.painter(), rect, t.radius_lg, fill, t.border);
}
pub fn icon(u: &mut Ui, name: &str) {
    let (rect, _) = u.allocate_exact_size(vec2(19., 19.), Sense::hover());
    icons::paint_icon(u.painter(), rect, name, 1.);
}
pub fn section(u: &mut Ui, name: &str, title: &str) {
    u.add_space(3.);
    u.separator();
    u.horizontal(|u| {
        icon(u, name);
        u.label(ui::RichText::new(title).font(type_face::semibold(14.)));
    });
}
pub fn tool(u: &mut Ui, id: &str, label: &str) -> bool {
    let (rect, resp) = u.allocate_exact_size(vec2(28., 26.), Sense::click());
    if resp.hovered() {
        u.painter().rect_filled(rect, 4., Tokens::get().hover);
    }
    icons::paint_icon(
        u.painter(),
        Rect::from_center_size(rect.center(), vec2(18., 18.)),
        id,
        1.,
    );
    resp.on_hover_text(label).clicked()
}

impl Studio {
    pub(super) fn filename(&self) -> &str {
        if self.session.mesh().is_none() && !self.session.is_replay() {
            "Nessun modello"
        } else if self.input.is_empty() {
            "ridge.stl"
        } else {
            self.input
                .trim()
                .rsplit(['/', '\\'])
                .next()
                .unwrap_or("STL")
        }
    }
    fn enabled(&self, id: &str) -> bool {
        if self.session.is_replay() {
            return !matches!(id, "save" | "a1" | "layers" | "flat" | "curve" | "compare");
        }
        match id {
            "a1" => self.session.job().is_some_and(|j| j.cad_layers().is_some()),
            "save" => self.session.job().is_some(),
            "layers" | "simulate" | "head" | "travel" => self.session.mesh().is_some(),
            _ => true,
        }
    }
    fn selected(&self, id: &str) -> bool {
        match id {
            "flat" => !self.session.non_planar(),
            "curve" => self.session.non_planar(),
            "head" => self.show_head,
            "travel" => self.show_travel,
            "grid" => self.camera.grid,
            _ => false,
        }
    }
    fn select_view(&mut self, view: View) {
        if self.session.is_replay() {
            return;
        }
        if view != View::Prepare && self.session.simulation().is_none() {
            self.slice();
        }
        if view == View::Layers && self.session.job().is_none() {
            if self.session.simulation().is_some() {
                self.view = View::Simulation;
            }
            return;
        }
        if view == View::Simulation && self.session.simulation().is_none() {
            return;
        }
        self.view = view;
        self.player.pause();
    }
    pub(super) fn command(&mut self, id: &str) {
        if !self.enabled(id) {
            return;
        }
        match id {
            "process" => {
                self.player.pause();
                self.layout.dialog = Some(Dialog::Process);
            }
            "library" => self.layout.dialog = Some(Dialog::Library),
            "a1" => {
                self.layout.a1 = crate::a1::Export::new(&self.session);
                self.layout.dialog = Some(Dialog::A1);
            }
            "open" => {
                self.layout.path = self.input.clone();
                self.layout.dialog = Some(Dialog::Open);
            }
            "save" => {
                self.layout.path = self.output.clone();
                self.layout.dialog = Some(Dialog::Save);
            }
            "compare" => {
                self.player.pause();
                self.layout.reports = Some(self.session.compare_a1());
                self.layout.dialog = Some(Dialog::Compare);
            }
            "cad_demo" => match Self::cad_demo() {
                Ok(demo) => *self = demo,
                Err(e) => self.status = Some((e, true)),
            },
            "model" => match Self::demo() {
                Ok(demo) => *self = demo,
                Err(e) => self.status = Some((e, true)),
            },
            "flat" | "curve" if !self.selected(id) => {
                self.session.set_non_planar(id == "curve");
                self.view = View::Prepare;
                self.player.pause();
                self.layer = 0;
                self.movement = 0;
                self.status = None;
            }
            "layers" => self.slice(),
            "simulate" => self.select_view(View::Simulation),
            "head" | "travel" => {
                if self.view == View::Prepare
                    || (id == "head" && self.view == View::Layers && !self.session.non_planar())
                {
                    self.select_view(View::Simulation);
                }
                if id == "head" {
                    self.show_head = !self.show_head;
                } else {
                    self.show_travel = !self.show_travel;
                }
            }
            "panel" => self.layout.hidden = !self.layout.hidden,
            "help" => self.layout.dialog = Some(Dialog::Help),
            "grid" => self.camera.grid = !self.camera.grid,
            "fit" | "home" => {
                self.camera.pan = ui::Vec2::ZERO;
                self.zoom = 1.;
                self.sim_zoom = 1.;
                if id == "home" {
                    self.camera.reset_angles();
                }
            }
            "top" => self.camera.snap([0., 0., 1.]),
            "minus" | "plus" => {
                let zoom = if self.view == View::Simulation {
                    &mut self.sim_zoom
                } else {
                    &mut self.zoom
                };
                *zoom = (*zoom * if id == "plus" { 1.25 } else { 0.8 }).clamp(0.1, 12.);
            }
            _ => {}
        }
        if self.layout.dialog.is_some() {
            self.player.pause();
        }
    }

    fn header(&mut self, u: &mut Ui, rect: Rect) {
        let t = Tokens::get();
        u.painter().rect_filled(rect, 0., t.app_bar);
        let mut bar = child(u, "application", rect.shrink2(vec2(12., 3.)));
        bar.horizontal_centered(|u| {
            icon(u, "layers");
            u.label(ui::RichText::new("Orca Rust").font(type_face::bold(15.)));
            u.separator();
            for (id, label) in [
                ("panel", "Pannello progetto"),
                ("open", "Apri file"),
                ("home", "Vista iniziale"),
            ] {
                if tool(u, id, label) {
                    self.command(id);
                }
            }
            u.separator();
            ui::Frame::NONE
                .fill(t.app_bar_tab_active)
                .corner_radius(5.)
                .inner_margin(ui::Margin::symmetric(10, 3))
                .show(u, |u| {
                    u.set_max_width(206.);
                    u.add(
                        ui::Label::new(
                            ui::RichText::new(self.filename()).font(type_face::semibold(13.)),
                        )
                        .truncate(),
                    );
                });
            u.with_layout(ui::Layout::right_to_left(ui::Align::Center), |u| {
                u.small(format!("A1 · {}", orca_rust_core::cad::label()));
                if u.button("Guida").clicked() {
                    self.command("help");
                }
                u.separator();
                u.label(ui::RichText::new("A1 sperimentale").color(t.text_dim));
            });
        });
    }

    fn ribbon(&mut self, u: &mut Ui, rect: Rect, labels: bool) {
        let t = Tokens::get();
        let accent = TabAccent::for_ramp(&t, AccentRamp::Main);
        let badge = rect.with_max_x(rect.left() + 82.);
        card(u, badge, t.toolbar);
        let c = badge.center();
        u.painter().rect_filled(
            Rect::from_center_size(pos2(c.x, badge.top() + 2.), vec2(66., 3.)),
            2.,
            t.accent,
        );
        icons::paint_icon(
            u.painter(),
            Rect::from_center_size(c - vec2(0., 15.), vec2(29., 29.)),
            "head",
            1.,
        );
        u.painter().text(
            c + vec2(0., 10.),
            Align2::CENTER_CENTER,
            "Slicing",
            type_face::semibold(14.),
            t.text,
        );
        u.painter().text(
            c + vec2(0., 29.),
            Align2::CENTER_CENTER,
            "FDM",
            FontId::proportional(12.),
            t.text_dim,
        );
        let strip = rect.with_min_x(badge.right() + 6.);
        card(u, strip, t.toolbar);
        let top = strip.with_max_y(strip.top() + r::TAB_ROW_HEIGHT);
        let tabs = r::Tabs {
            tabs: VIEWS
                .iter()
                .map(|&(_, label)| r::Tab {
                    id: label,
                    label,
                    accent,
                    contextual: false,
                    aliases: &[],
                })
                .collect(),
            active: VIEWS.iter().find(|v| v.0 == self.view).unwrap().1,
            add: None,
            menu_open_from: &|_| false,
            search_width: 177.,
            buttons: vec![],
            floating: true,
            underline: None,
            handles: r::TabHandles {
                tab: "tab",
                tab_rect: "tab_rect",
                add: "add",
                action: "action",
            },
        };
        let out = r::tabs(u, &tabs, top);
        for action in out.actions {
            if let r::TabAction::Select { index, .. } = action {
                self.select_view(VIEWS[index].0);
            }
        }
        let sr = out.search;
        u.painter().rect(
            sr,
            4.,
            t.app_bar,
            t.container_border(t.border),
            ui::StrokeKind::Inside,
        );
        icons::paint_icon(
            u.painter(),
            Rect::from_center_size(sr.left_center() + vec2(13., 0.), vec2(15., 15.)),
            "search",
            1.,
        );
        u.painter().text(
            sr.left_center() + vec2(27., 0.),
            Align2::LEFT_CENTER,
            "Cerca comandi",
            FontId::proportional(13.),
            t.text_dim,
        );
        if u.interact(sr, u.scope_id().with("search"), Sense::click())
            .clicked()
        {
            self.layout.dialog = Some(Dialog::Commands(None));
            self.layout.query.clear();
            self.player.pause();
        }
        u.painter()
            .hline(strip.x_range(), top.bottom(), t.secondary_border(t.border));
        let groups = GROUPS
            .iter()
            .map(|&(name, tools)| {
                let buttons = tools
                    .iter()
                    .map(|&(id, label, tip)| {
                        let width = if labels {
                            r::button_width(u.painter(), label).max(64.)
                        } else {
                            42.
                        };
                        r::Button {
                            id,
                            run: id,
                            label,
                            name: tip,
                            icon: id,
                            size: r::ButtonSize {
                                width,
                                min_width: if labels { 51. } else { 34. },
                            },
                            enabled: self.enabled(id),
                            planned: false,
                            pressed: self.selected(id),
                            exit: false,
                            split: None,
                            app_paints: false,
                            covers: &[],
                        }
                    })
                    .collect();
                r::Group {
                    key: name,
                    name,
                    label: name,
                    tip: name,
                    buttons,
                    cells: vec![],
                    commands: tools.iter().map(|c| c.0).collect(),
                    icon: Some(tools[0].0),
                    enabled: true,
                    open: false,
                    running: None,
                    more: vec![],
                }
            })
            .collect();
        let row = r::Row {
            groups,
            labels,
            small_icons: false,
            accent,
            exit: false,
            reveal: None,
            more_tip: "Altri comandi",
            handles: r::Handles {
                button: &["command"],
                button_rect: "button",
                split: "split",
                cell: &[],
                collapsed: "collapsed",
                section: "section",
                section_target: "section_target",
                group: "group",
                running: "running",
                reveal: "reveal",
                more: "more",
                more_row: "more_row",
                collapsed_count: "collapsed_count",
                more_count: "more_count",
                trimmed_count: "trimmed_count",
                drag: "drag",
                drag_remove: "remove",
            },
        };
        let out = r::show(u, &row, strip.with_min_y(top.bottom() + 1.), &mut |g| {
            Some(
                GROUPS[g]
                    .1
                    .iter()
                    .map(|&(id, label, _)| solidcraft_ui_kit::Item {
                        id: id.into(),
                        label: label.into(),
                        enabled: self.enabled(id),
                        ..Default::default()
                    })
                    .collect(),
            )
        });
        for b in out.buttons {
            b.response.on_hover_text(GROUPS[b.group].1[b.index].2);
        }
        for action in out.actions {
            match action {
                r::Action::Run { id, .. } => self.command(&id),
                r::Action::Section { group } | r::Action::Open { group } => {
                    self.layout.query.clear();
                    self.layout.dialog = Some(Dialog::Commands(Some(group)));
                    self.player.pause();
                }
                _ => {}
            }
        }
    }
    fn file_dialog(&mut self, u: &mut Ui, save: bool) -> bool {
        let (heading, instructions, command) = if save {
            (
                "Esporta G-code",
                "Solo simulazione. Non inviare il file alla stampante.",
                "Salva G-code",
            )
        } else {
            (
                "Apri file",
                "STL oppure .gcode e .gcode.3mf A1 creati da Orca Rust.",
                "Apri file",
            )
        };
        u.heading(heading);
        u.label(instructions);
        let path = &mut self.layout.path;
        let response = u.add(ui::TextEdit::singleline(path).desired_width(f32::INFINITY));
        if !response.has_focus() && !response.lost_focus() {
            response.request_focus();
        }
        let enter = response.lost_focus() && u.input(|i| i.key_pressed(ui::Key::Enter));
        let valid = !path.trim().is_empty();
        if u.add_enabled(valid, ui::Button::new(command)).clicked() || (enter && valid) {
            if save {
                self.output = path.clone();
                self.export();
            } else {
                self.input = path.clone();
                self.open_input();
            }
            return true;
        }
        false
    }

    fn command_dialog(&mut self, u: &mut Ui, group: Option<usize>) -> Option<&'static str> {
        u.heading(group.map_or("Cerca comandi", |g| GROUPS[g].0));
        if group.is_none() {
            u.add(ui::TextEdit::singleline(&mut self.layout.query).desired_width(f32::INFINITY))
                .request_focus();
        }
        let q = self.layout.query.to_lowercase();
        let mut action = None;
        ui::ScrollArea::vertical().max_height(310.).show(u, |u| {
            let mut found = false;
            for (g, &(name, cmds)) in GROUPS.iter().enumerate() {
                if group.is_some_and(|i| g != i) {
                    continue;
                }
                for &(id, label, tip) in cmds {
                    if !format!("{name} {label} {tip}").to_lowercase().contains(&q) {
                        continue;
                    }
                    found = true;
                    u.horizontal(|u| {
                        icon(u, id);
                        let button = ui::Button::selectable(
                            self.selected(id),
                            format!("{name}   /   {label}"),
                        );
                        if u.add_enabled(self.enabled(id), button)
                            .on_hover_text(tip)
                            .clicked()
                        {
                            action = Some(id);
                        }
                    });
                }
            }
            if !found {
                u.label("Nessun comando trovato");
            }
        });
        action
    }

    fn dialog(&mut self, ctx: &ui::Context) {
        let Some(dialog) = self.layout.dialog else {
            return;
        };
        let mut action = None;
        let mut close = false;
        let response=ui::Modal::new(ui::Id::unique("tools")).show(ctx,|u|{
            u.set_width(if dialog==Dialog::Process {(ctx.content_rect().width()-60.).min(1090.)}else if dialog==Dialog::Compare {590.} else {410.});
            match dialog {
                Dialog::Process=>{let name=self.filename().to_owned();if let Some(session)=self.workshop.show(u,&self.session,&name){
                    self.session = *session;
                    self.finish_slice(Ok(()));
                    self.view=View::Simulation;
                    self.show_head=true;
                    close=true;
                }},
                Dialog::Library=>{
                    if crate::a1::library(u,&mut self.layout.sample){
                        let sample=self.layout.sample;
                        if let Err(e)=self.generate_sample(sample){self.status=Some((e,true));}
                        self.layout.sample=sample;
                        close=true;
                    }
                }
                Dialog::A1=>{
                    if let Some(reopen)=self.layout.a1.show(u,&self.session){
                        close=true;
                        self.status=Some(("File A1 salvato e verificato.".into(),false));
                        if let Some(path)=reopen{self.input=path;self.open_input();}
                    }
                }
                Dialog::Open|Dialog::Save=>close=self.file_dialog(u,dialog==Dialog::Save),
                Dialog::Commands(group)=>{
                    action=self.command_dialog(u,group);
                    close=action.is_some();
                }
                Dialog::Compare=>{
                    if let Some(reports)=&self.layout.reports {
                        ui::ScrollArea::vertical().max_height((ctx.content_rect().height()-110.).max(150.)).show(u,|u|crate::comparison::show(u,reports));
                    }
                }
                Dialog::Help=>{
                    u.heading("Orca Rust");
                    u.label("Apri uno STL o scegli Demo A1. Imposta il processo e premi Affetta.");
                    u.label("La scheda Simulazione mostra la deposizione progressiva.");
                    u.separator();
                    u.label("Trascina per ruotare. Usa il tasto destro per spostare la vista e la rotellina per lo zoom.");
                    u.label("Seleziona un asse della bussola per allineare la vista.");
                    u.label("Spazio per riprodurre o mettere in pausa. Frecce sinistra e destra per avanzare di un fotogramma.");
                    u.separator();
                    u.label("Demo CAD A1 abilita l’esportazione sperimentale. Nessun invio alla stampante.");
                    u.small("Interfaccia basata su SolidCraft UI Kit · IBM Plex");
                }
            }
            if u.button("Chiudi").clicked(){close=true;}
        });
        if close || response.should_close() {
            if dialog == Dialog::Process {
                self.workshop.cancel_task();
            }
            self.layout.dialog = None;
            self.layout.a1 = Default::default();
            self.layout.reports = None;
        }
        if let Some(id) = action {
            self.command(id);
        }
    }

    pub(super) fn render(&mut self, u: &mut Ui) {
        let _it = solidcraft_ui_text::scope("it");
        let ctx = u.ctx().clone();
        if let Some(path) = ctx.input(|i| i.raw.dropped_files.first().map(|d| d.path().to_owned()))
        {
            if self.layout.dialog != Some(Dialog::Process) {
                self.layout.dialog = None;
            }
            self.layout.a1 = Default::default();
            self.layout.reports = None;
            self.input = path.to_string_lossy().into_owned();
            self.open_input();
        }
        let t = Tokens::get();
        let screen = u.available_rect_before_wrap();
        let labels = screen.width() >= 980. && screen.height() >= 630.;
        let rh = if labels {
            r::GROUP_HEIGHT
        } else {
            r::ICON_GROUP_HEIGHT
        };
        u.painter()
            .rect_filled(screen, 0., Color32::from_rgb(46, 52, 63));
        self.header(u, screen.with_max_y(screen.top() + 34.));
        let content = screen.shrink(7.);
        let strip = content
            .with_min_y(screen.top() + 40.)
            .with_max_y(screen.top() + 42. + rh + r::TAB_ROW_HEIGHT);
        self.ribbon(u, strip, labels);
        let alert = self
            .session
            .simulation()
            .is_some_and(|s| !s.alerts().is_empty());
        let bottom = match self.view {
            View::Prepare => 67.,
            View::Layers => {
                if screen.width() < 1050. {
                    135.
                } else {
                    106.
                }
            }
            View::Simulation => {
                119. + if alert { 61. } else { 0. } + if screen.width() < 930. { 28. } else { 0. }
            }
        };
        let foot = content.with_min_y(content.bottom() - bottom);
        let body = content
            .with_min_y(strip.bottom() + 6.)
            .with_max_y(foot.top() - 6.);
        let mut canvas = body;
        if !self.layout.hidden {
            let panel = body.with_max_x(body.left() + if labels { 268. } else { 248. });
            canvas = body.with_min_x(panel.right() + 5.);
            card(u, panel, t.panel);
            let head = panel.shrink(1.).with_max_y(panel.top() + 31.);
            u.painter().add(CardSurface(t).band(head, true));
            u.painter().text(
                head.left_center() + vec2(12., 0.),
                Align2::LEFT_CENTER,
                "Progetto",
                type_face::semibold(15.),
                t.text,
            );
            let mut toggle = child(u, "hide", head.with_min_x(head.right() - 31.).shrink(2.));
            if tool(&mut toggle, "panel", "Nascondi progetto") {
                self.layout.hidden = true;
            }
            let mut settings = child(
                u,
                "project",
                panel.shrink(11.).with_min_y(head.bottom() + 7.),
            );
            settings.spacing_mut().item_spacing.y = 5.;
            ui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(&mut settings, |u| self.settings_panel(u));
        }
        card(u, foot, t.panel);
        let mut timeline = child(u, "timeline", foot.shrink2(vec2(13., 6.)));
        ui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(&mut timeline, |u| {
                u.horizontal(|u| {
                    let (name, title) = match self.view {
                        View::Prepare => ("model", "Modello"),
                        View::Layers => ("layers", "Strati"),
                        View::Simulation => ("simulate", "Cronologia di stampa"),
                    };
                    icon(u, name);
                    u.label(ui::RichText::new(title).font(type_face::semibold(14.)));
                    if let Some((msg, error)) = &self.status {
                        u.separator();
                        u.colored_label(if *error { DANGER } else { ACCENT }, msg);
                    }
                });
                u.separator();
                if self.view == View::Simulation
                    && let Some(sim) = self.session.simulation()
                {
                    self.player.controls(u, sim);
                } else {
                    self.layer_controls(u);
                }
            });
        self.viewport(&mut child(u, "scene", canvas));
        self.dialog(&ctx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toolbar_preserves_collision_and_invalidation_guards() {
        let mut studio = Studio::new();
        studio.command("model");
        assert!(studio.enabled("save"));
        studio.command("flat");
        assert!(studio.view == View::Prepare);
        assert!(studio.session.simulation().is_none());
        assert!(!studio.enabled("save"));
        studio.command("curve");
        studio.command("layers");
        assert!(studio.view == View::Layers);
        let mut machine = studio.session.machine();
        machine.head.nozzle_height = 0.65;
        studio.session.set_machine(machine);
        studio.command("simulate");
        assert!(studio.view == View::Simulation);
        assert!(!studio.session.simulation().unwrap().alerts().is_empty());
        studio.select_view(View::Layers);
        assert!(studio.view == View::Simulation);
        studio.command("save");
        assert!(studio.layout.dialog.is_none());
        assert!(!studio.enabled("save"));
    }

    #[test]
    fn compact_ribbon_and_dialogs_render_with_original_artwork() {
        let ctx = ui::Context::default();
        install(&ctx);
        for &(_, commands) in GROUPS {
            for &(id, _, _) in commands {
                assert!(icons::doc_for(id, 24).is_some(), "{id}");
            }
        }
        let mut studio = Studio::demo().unwrap();
        for dialog in [
            None,
            Some(Dialog::Open),
            Some(Dialog::Save),
            Some(Dialog::Commands(None)),
            Some(Dialog::Help),
            Some(Dialog::Library),
            Some(Dialog::Process),
        ] {
            studio.layout.dialog = dialog;
            let input = ui::RawInput {
                screen_rect: Some(Rect::from_min_size(ui::Pos2::ZERO, vec2(800., 540.))),
                ..Default::default()
            };
            let mut result = ctx.run_ui(input, |u| studio.render(u));
            result.textures_delta.clear();
            assert!(
                !ctx.tessellate(result.shapes, result.pixels_per_point)
                    .is_empty()
            );
        }
    }
}
