use eframe::egui as ui;
use orca_rust_core::job::gcode::LayerChanges;
use orca_rust_core::profile::presets::PresetMatch;
use orca_rust_core::profile::{CATALOG, Details, PresetLibrary, Profile, integrations, supported};
use orca_rust_desktop::Session;
use std::{io::Write, sync::Arc, thread::JoinHandle, time::Duration};

struct Suggestions {
    target: usize,
    rows: Vec<PresetMatch>,
    filter: String,
}

enum LibraryResult {
    Vendor(PresetLibrary),
    Matches(usize, Vec<PresetMatch>),
    Printer(PresetMatch),
}

#[derive(Default)]
pub(super) struct Editor {
    pub open: bool,
    draft: Profile,
    resin: super::resin::Preview,
    filename: String,
    copies: usize,
    step: [f64; 2],
    plate_path: String,
    mix_layer: usize,
    directory: std::path::PathBuf,
    library: Arc<PresetLibrary>,
    pending: Option<JoinHandle<Result<LibraryResult, String>>>,
    suggestions: Option<Suggestions>,
    sources: usize,
    selected: [String; 3],
    selected_tool: Option<usize>,
    tool_printer: String,
    tool_count: usize,
    preset_filter: String,
    filter: String,
    only_native: bool,
    key: String,
    value: String,
    message: String,
}

impl Suggestions {
    fn show(&mut self, u: &mut ui::Ui, label: &str, selected: &mut [String; 3]) -> bool {
        let mut close = false;
        u.group(|u| {
            u.horizontal(|u| {
                u.strong(format!("{label} · {} risultati", self.rows.len()));
                let search = ui::TextEdit::singleline(&mut self.filter)
                    .hint_text("Filtra per nome…")
                    .desired_width(170.);
                u.add(search);
                close = u.small_button("Chiudi").clicked();
            });
            if self.rows.is_empty() {
                u.small("Nessuna combinazione valida. Controlla le basi e le altre scelte.");
                return;
            }
            u.small("Valori iniziali del simulatore. Passa sul nome per vedere gli avvisi.");
            let needle = self.filter.to_lowercase();
            let rows: Vec<_> = self
                .rows
                .iter()
                .filter(|r| {
                    needle.is_empty()
                        || r.name.to_lowercase().contains(&needle)
                        || r.filament
                            .as_ref()
                            .is_some_and(|f| f.to_lowercase().contains(&needle))
                })
                .collect();
            if rows.is_empty() {
                u.small("Nessun nome corrispondente al filtro.");
            }
            ui::ScrollArea::vertical()
                .id_salt(("preset_matches", self.target))
                .max_height(122.)
                .show_rows(u, 21., rows.len(), |u, range| {
                    for row in &rows[range] {
                        u.horizontal(|u| {
                            u.label(format!("Ø {} · Z {} mm", row.nozzle, row.height));
                            if !row.warnings.is_empty() {
                                u.colored_label(ui::Color32::YELLOW, "Da verificare");
                            }
                            let label = if let Some(material) = &row.filament {
                                format!("{} · {material}", row.name)
                            } else {
                                row.name.clone()
                            };
                            let button = ui::Button::selectable(
                                selected[self.target] == row.name
                                    && row.filament.as_ref().is_none_or(|f| &selected[2] == f),
                                label,
                            );
                            let response = u.add(button.truncate()).on_hover_ui(|u| {
                                u.label(&row.name);
                                if let Some(material) = &row.filament {
                                    u.label(format!("Seleziona anche {material}"));
                                }
                                u.small(format!("Opzioni inattive: {}", row.inactive));
                                for warning in &row.warnings {
                                    u.label(warning);
                                }
                            });
                            if response.clicked() {
                                selected[self.target].clone_from(&row.name);
                                if let Some(material) = &row.filament {
                                    selected[2].clone_from(material);
                                }
                                close = true;
                            }
                        });
                    }
                });
        });
        close
    }
}

impl Editor {
    pub fn edit_plate(&mut self) {
        self.open = true;
        self.filter = "bed_custom_".into();
        self.key = "bed_custom_texture".into();
        self.value = self.draft.value(&self.key).unwrap_or_default();
    }

    pub fn bed_paths(&self, data: &Details) -> [Option<std::path::PathBuf>; 2] {
        self.library.bed_paths(data, &self.directory)
    }

    fn load(&mut self) -> Result<(), String> {
        let path = self.filename.trim();
        let data = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        self.draft = Profile::from_json(&data)?;
        self.directory = std::path::Path::new(path)
            .parent()
            .unwrap_or(std::path::Path::new(""))
            .to_owned();
        self.key.clear();
        self.value.clear();
        Ok(())
    }
    fn presets(&mut self, u: &mut ui::Ui) {
        u.collapsing("Libreria di preset locali", |u| self.library_controls(u));
    }

    fn load_a1(&mut self) -> Result<(), String> {
        let library = PresetLibrary::bambu_a1()?;
        self.selected = [
            PresetLibrary::A1_STANDARD.into(),
            String::new(),
            String::new(),
        ];
        self.library = Arc::new(library);
        self.sources = 1;
        self.suggestions = None;
        self.preset_filter.clear();
        self.message =
            "Bambu Lab A1 con ugello da 0,4 mm. Scegli i preset e sostituisci la bozza per usarli."
                .into();
        Ok(())
    }

    fn library_controls(&mut self, u: &mut ui::Ui) {
        u.small("Indica sopra un preset JSON, una lista o il catalogo JSON di un produttore. Il catalogo usa anche OrcaFilamentLibrary.json se presente nella stessa cartella.");
        self.finish_library_task();
        let busy = self.pending.is_some();
        if busy {
            u.ctx().request_repaint_after(Duration::from_millis(80));
            u.horizontal(|u| {
                u.spinner();
                u.label("Verifica dei preset in corso…");
            });
        }
        u.add_enabled_ui(!busy, |u| {
            if self.sources == 0 {
                u.horizontal_wrapped(|u| {
                    if u.button("Carica Bambu Lab A1").clicked()
                        && let Err(error) = self.load_a1()
                    {
                        self.message = error;
                    }
                    u.small("Profili integrati per ugelli da 0,2 a 0,8 mm. Solo simulazione.");
                });
            }
            u.horizontal(|u| {
                if u.add_enabled(
                    self.sources == 0,
                    ui::Button::new("Carica catalogo produttore"),
                )
                .on_disabled_hover_text("Svuota prima la libreria locale.")
                .clicked()
                {
                    let path = self.filename.trim().to_owned();
                    self.pending = Some(std::thread::spawn(move || {
                        PresetLibrary::from_vendor(path).map(LibraryResult::Vendor)
                    }));
                    u.ctx().request_repaint();
                }
                if u.button("Aggiungi alla libreria").clicked() {
                    let result = std::fs::read_to_string(self.filename.trim())
                        .map_err(|e| e.to_string())
                        .and_then(|data| Arc::make_mut(&mut self.library).add_json(&data));
                    self.message = match result {
                        Ok(()) => {
                            self.sources += 1;
                            self.suggestions = None;
                            format!("Fonti caricate nella libreria: {}", self.sources)
                        }
                        Err(e) => e,
                    };
                }
                if u.button("Svuota libreria").clicked() {
                    self.library = Default::default();
                    self.suggestions = None;
                    self.sources = 0;
                    self.selected = Default::default();
                    self.preset_filter.clear();
                    self.message = "Libreria svuotata. Bozza invariata.".into();
                }
            })
        });
        if self.sources == 0 {
            return;
        }
        if self.library.has_shared_filaments() {
            let mut enabled = self.library.shared_filaments();
            if u.add_enabled(!busy,ui::Checkbox::new(&mut enabled,"Includi i filamenti di OrcaFilamentLibrary"))
                .on_hover_text("I profili specifici per questa stampante hanno la precedenza sui generici con lo stesso alias.")
                .changed(){
                if let Err(e)=Arc::make_mut(&mut self.library).set_shared_filaments(enabled){
                    self.message=e;
                }
                self.suggestions=None;
            }
        }
        let fields = [
            ("machine", "Stampante", "printer_settings_id", "Nessuna"),
            ("process", "Processo", "print_settings_id", "Predefinito"),
            (
                "filament",
                "Filamento",
                "filament_settings_id",
                "Predefinito",
            ),
        ];
        let mut search = None;
        let old = self.selected.clone();
        let has_printer = !self.selected[0].is_empty();
        let has_dependency = self.selected[1..].iter().any(|name| !name.is_empty());
        u.add_enabled_ui(!busy, |u| {
            u.horizontal(|u| {
                u.add(
                    ui::TextEdit::singleline(&mut self.preset_filter)
                        .hint_text("Cerca nome attuale o storico…")
                        .desired_width(278.),
                );
                if u.small_button("Azzera filtro").clicked() {
                    self.preset_filter.clear();
                }
            });
            let needle = self.preset_filter.to_lowercase();
            for (index, ((kind, label, _, empty), choice)) in
                fields.iter().zip(&mut self.selected).enumerate()
            {
                u.horizontal(|u| {
                    ui::ComboBox::from_label(*label)
                        .width(278.)
                        .truncate()
                        .selected_text(if choice.is_empty() {
                            *empty
                        } else {
                            choice.as_str()
                        })
                        .show_ui(u, |u| {
                            u.selectable_value(choice, String::new(), *empty);
                            let mut former = std::collections::BTreeMap::new();
                            if !needle.is_empty() {
                                for (old, current) in self.library.renames(kind) {
                                    if old.to_lowercase().contains(&needle) {
                                        former.entry(current).or_insert(old);
                                    }
                                }
                            }
                            for name in self.library.names(kind) {
                                let label =
                                    if needle.is_empty() || name.to_lowercase().contains(&needle) {
                                        name.to_owned()
                                    } else if let Some(old) = former.get(name) {
                                        format!("{name}  (prima {old})")
                                    } else {
                                        continue;
                                    };
                                if u.selectable_label(choice == name, label).clicked() {
                                    *choice = name.into();
                                }
                            }
                        });
                    let ready = if index == 0 {
                        has_dependency
                    } else {
                        has_printer
                    };
                    if u.add_enabled(ready, ui::Button::new("Cerca compatibili"))
                        .on_disabled_hover_text(if index == 0 {
                            "Scegli un processo o un filamento."
                        } else {
                            "Scegli una stampante."
                        })
                        .clicked()
                    {
                        search = Some(index);
                    }
                });
            }
        });
        if old != self.selected {
            self.suggestions = None;
        }
        if self.tool_printer != self.selected[0] {
            self.tool_printer.clone_from(&self.selected[0]);
            self.selected_tool = None;
            self.tool_count = self.library.tool_count(&self.tool_printer).unwrap_or(1);
        }
        if (2..=10).contains(&self.tool_count) {
            let previous = self.selected_tool;
            u.add_enabled_ui(!busy, |u| {
                super::heads::selector(u, &mut self.selected_tool, self.tool_count);
            });
            if previous != self.selected_tool {
                self.suggestions = None;
            }
        }
        let tool = self.selected_tool;
        let selection = |names: &[String; 3]| {
            let mut profile = Profile::default();
            for ((_, _, key, _), name) in fields.iter().zip(names) {
                if !name.is_empty() {
                    profile.put(key, name);
                }
            }
            if names[0] == self.tool_printer
                && let Some(id) = tool
            {
                profile.put("filament_map", &id.to_string());
            }
            profile
        };
        if !has_printer && !self.selected[1].is_empty() && u.add_enabled(!busy && search.is_none(),
            ui::Button::new("Scegli stampante automaticamente"))
            .on_hover_text("Seleziona il primo abbinamento verificato senza avvisi. Mantiene il filamento scelto e la bozza.")
            .clicked(){
            let pick=selection(&self.selected);
            let library=Arc::clone(&self.library);
            self.suggestions=None;
            self.pending=Some(std::thread::spawn(move||library.auto_printer(&pick).map(LibraryResult::Printer)));
            u.ctx().request_repaint();
        }
        let combination=u.add_enabled(!busy && search.is_none() && !self.selected[0].is_empty(),
            ui::Button::new("Cerca coppie processo e filamento"))
            .on_hover_text("Mantiene le scelte esplicite. Per ogni processo propone un solo filamento senza avvisi di preset. Verifica il materiale prima di selezionarlo.")
            .clicked();
        if combination {
            search = Some(1);
        }
        if let Some(target) = search {
            let pick = selection(&self.selected);
            let kind = if combination {
                "combination"
            } else {
                fields[target].0
            };
            let library = Arc::clone(&self.library);
            self.suggestions = None;
            self.pending = Some(std::thread::spawn(move || {
                library
                    .suggest(kind, &pick)
                    .map(|rows| LibraryResult::Matches(target, rows))
            }));
            u.ctx().request_repaint();
        }
        if let Some(results) = &mut self.suggestions {
            let target = results.target;
            if results.show(u, fields[target].1, &mut self.selected) {
                self.suggestions = None;
            }
        }
        u.small("Aggiorna i valori della bozza dalla libreria mantenendo le modifiche registrate. Un cambio di stampante sostituisce le opzioni della macchina precedente.");
        let refresh = u.button("Aggiorna dai preset di sistema").clicked();
        let change = u
            .add_enabled(
                !self.selected[0].is_empty(),
                ui::Button::new("Passa alla stampante compatibile scelta"),
            )
            .clicked();
        if refresh || change {
            let result = if refresh {
                self.library.refresh(&self.draft)
            } else {
                self.library.switch_printer(&self.draft, &self.selected[0])
            };
            match result {
                Ok(draft) => {
                    self.message = if draft.json() == self.draft.json() {
                        "Nessuna variazione nella bozza."
                    } else {
                        "Bozza aggiornata. Applica per verificare la compatibilità."
                    }
                    .into();
                    self.draft = draft;
                    self.key.clear();
                    self.value.clear();
                }
                Err(why) => self.message = why,
            }
        }
        if u.button("Sostituisci la bozza con i preset scelti")
            .clicked()
        {
            match self.library.resolve(&selection(&self.selected)) {
                Ok(result) => {
                    self.draft = result;
                    self.directory.clear();
                    self.key.clear();
                    self.value.clear();
                    self.message="Preset combinati nella bozza. Applica la bozza per controllare la compatibilità.".into();
                }
                Err(e) => self.message = e,
            }
        }
    }
    fn finish_library_task(&mut self) {
        if !self.pending.as_ref().is_some_and(JoinHandle::is_finished) {
            return;
        }
        let Some(worker) = self.pending.take() else {
            return;
        };
        match worker
            .join()
            .unwrap_or_else(|_| Err("Operazione interrotta.".into()))
        {
            Ok(LibraryResult::Vendor(library)) => {
                self.message = format!(
                    "Catalogo caricato. {} stampanti, {} processi e {} filamenti.",
                    library.names("machine").count(),
                    library.names("process").count(),
                    library.names("filament").count()
                );
                self.library = Arc::new(library);
                self.sources = 1;
                self.suggestions = None;
            }
            Ok(LibraryResult::Printer(row)) => {
                self.message = format!(
                    "Stampante selezionata «{}» con ugello da {} mm. Bozza invariata.",
                    row.name, row.nozzle
                );
                self.selected[0] = row.name;
                if let Some(material) = row.filament {
                    self.message
                        .push_str(&format!(" Filamento selezionato «{material}»."));
                    self.selected[2] = material;
                }
            }
            Ok(LibraryResult::Matches(target, rows)) => {
                self.suggestions = Some(Suggestions {
                    target,
                    rows,
                    filter: String::new(),
                });
                self.message = "La scelta aggiorna i selettori e conserva la bozza.".into();
            }
            Err(error) => self.message = error,
        }
    }

    fn value_editor(&mut self, u: &mut ui::Ui) {
        let variants = match self.key.as_str() {
            "host_type" => integrations::HOSTS,
            "printhost_authorization_type" => integrations::AUTH,
            _ => &[],
        };
        if !variants.is_empty() {
            ui::ComboBox::from_id_salt(&self.key)
                .selected_text("Scegli valore")
                .show_ui(u, |u| {
                    for v in variants {
                        u.selectable_value(&mut self.value, format!(r#""{v}""#), *v);
                    }
                });
        }
        let masked = integrations::private(&self.key);
        if masked {
            u.small("Valore nascosto. Salva copia lo scrive in chiaro nel file JSON.");
        }
        u.push_id(&self.key, |u| {
            u.add(ui::TextEdit::singleline(&mut self.value).password(masked))
        });
    }
    fn assignment_summary(&self, job: &orca_rust_core::job::Job) -> Result<String, String> {
        let mut profile = self.draft.clone();
        if profile.value("filament_map_mode").is_none() {
            profile.put("filament_map_mode", "Auto For Flush");
        }
        let plan = profile.material_plan(job)?;
        let grouping = &plan["grouping"];
        let status = grouping["status"].as_str().unwrap_or_default();
        let kind =
            match status {
                "static" => "statica",
                "dynamic" => "dinamica",
                "fixed_or_match_mode" => {
                    return Err("Per confrontare le assegnazioni scegli Auto For Flush.".into());
                }
                "no_feasible_assignment" => {
                    return Err(
                        "Nessuna mappa compatibile con le capacità e i materiali indicati.".into(),
                    );
                }
                "search_limit" => {
                    return Err("Troppi filamenti o strati per la ricerca esaustiva.".into());
                }
                _ => return Err(
                    "Servono due estrusori distinti, ciascuno con un ugello dello stesso diametro."
                        .into(),
                ),
            };
        let summary = |key: &str| {
            let cost = &grouping[key];
            let number = |field: &str| cost[field].as_f64().unwrap_or_default();
            format!(
                "{:.1} mm³ di spurgo, {:.1} s di trasporto, punteggio {:.2}",
                number("flush_mm3"),
                number("transport_s"),
                number("score")
            )
        };
        let mut out = format!(
            "Mappa iniziale · {}\nProposta {kind} · {}",
            summary("input_cost"),
            summary("suggested_cost")
        );
        if grouping["measured_times"] == true {
            out.push_str("\nIl punteggio include i tempi di stampa forniti.");
        } else if grouping["group_with_time"] == true {
            out.push_str("\nTempi di stampa assenti. Il punteggio usa spurgo e trasporto.");
        }
        if let Some(ranges) = grouping["ranges"].as_array() {
            for range in ranges.iter().take(12) {
                let layer = |key: &str| range[key].as_u64().unwrap_or_default() + 1;
                out.push_str(&format!(
                    "\nStrati {}–{} · mappa {}",
                    layer("first_layer"),
                    layer("last_layer"),
                    range["filament_map"]
                ));
            }
            if ranges.len() > 12 {
                out.push_str("\nPer gli altri intervalli usa inspect --material-plan.");
            }
        }
        Ok(out)
    }
    fn copies_panel(&mut self, u: &mut ui::Ui, session: &Session) {
        u.collapsing("Piatto con più copie",|u|{
            if self.copies==0 {self.copies=2;self.step=[50.,0.];}
            u.small("Usa il modello orientato e il profilo in bozza. La prima copia resta alla posizione attuale. L’anteprima mostra solo la prima copia.");
            u.horizontal(|u|{
                u.label("Copie");
                u.add(ui::DragValue::new(&mut self.copies).range(2..=64));
                for (n,v) in ["Passo X","Passo Y"].into_iter().zip(&mut self.step){
                    u.label(n);
                    u.add(ui::DragValue::new(v).speed(0.5).suffix(" mm"));
                }
            });
            for (key,label) in [("print_sequence","Completa un oggetto alla volta"),("combine_brims","Unisci i brim nella stampa per strato")]{
                let mut on=self.draft.value(key).is_some_and(|s|matches!(s.trim_matches('"'), "1"|"true"|"by object"));
                if u.checkbox(&mut on,label).changed(){
                    let new=match (key,on){
                        ("print_sequence",true)=>r#""by object""#,
                        ("print_sequence",false)=>r#""by layer""#,
                        (_,true)=>"true",
                        _=>"false",
                    };
                    if let Err(why)=self.draft.edit_project(key,new){self.message=why;}
                    if self.key==key {self.value=self.draft.value(key).unwrap_or_default();}
                }
            }
            if u.small_button("Modifica G-code tra oggetti").clicked(){
                self.key="printing_by_object_gcode".into();
                self.filter=self.key.clone();
                self.value=self.draft.value(&self.key).unwrap_or_default();
            }
            u.horizontal(|u|{
                u.add(ui::TextEdit::singleline(&mut self.plate_path).hint_text("Nuovo file .gcode"));
                let check=u.button("Verifica").clicked();
                let save=u.button("Salva simulazione").clicked();
                if check || save {
                    self.message=self.slice_copies(session,save).unwrap_or_else(|e|e);
                }
            });
        });
    }

    fn slice_copies(&self, session: &Session, save: bool) -> Result<String, String> {
        let (plate, ignored) = session.copies(&self.draft, self.copies, self.step)?;
        let mut message = format!(
            "{} oggetti · {} passate · {:.2} mm di filamento",
            self.copies,
            plate.passes().len(),
            plate.passes().iter().map(|j| j.usage().length).sum::<f64>()
        );
        if !ignored.is_empty() {
            message.push_str(&format!(" · Chiavi inattive {}", ignored.join(", ")));
        }
        if save {
            let path = std::path::Path::new(self.plate_path.trim());
            if !path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("gcode"))
            {
                return Err("Indica un nuovo file .gcode per la simulazione.".into());
            }
            let code = plate.simulation_gcode();
            std::fs::File::create_new(path)
                .and_then(|mut f| f.write_all(code.as_bytes()))
                .map_err(|e| e.to_string())?;
            message.push_str(" · Simulazione salvata");
        }
        Ok(message)
    }
    fn mixing_panel(&mut self, u: &mut ui::Ui, session: &Session) {
        u.collapsing("Miscele e gradienti", |u| {
            u.small("Prepara il modello, poi carica il profilo dei materiali in bozza. Il piano usa i percorsi esistenti e lascia invariato il G-code.");
            let key="enable_mixed_color_sublayer";
            let mut split=self.draft.value(key).is_some_and(|s|matches!(s.trim_matches('"'),"1"|"true"));
            if u.checkbox(&mut split, "Suddividi gli strati per colore").changed(){
                match self.draft.edit_project(key, if split{"true"}else{"false"}){
                    Ok(())=>{
                        if self.key==key {self.value=self.draft.value(key).unwrap_or_default();}
                        self.message="Bozza aggiornata. Ricalcola la miscela.".into();
                    }
                    Err(e)=>self.message=e,
                }
            }
            u.small("Il primo strato usa un solo materiale. I gradienti richiedono due componenti e la suddivisione attiva.");
            u.horizontal_wrapped(|u|{
                for (key,label) in [
                    ("filament_is_mixed","Slot virtuali"),
                    ("filament_mixed_components","Componenti"),
                    ("filament_mixed_sublayer_ratios","Proporzioni"),
                    ("filament_mixed_gradient","Gradiente"),
                    ("filament_mixed_gradient_range","Intervallo"),
                    ("filament_mixed_gradient_curve","Curva"),
                    ("filament_mixed_gradient_per_part","Per parte"),
                ] {
                    if u.small_button(label).clicked(){
                        self.key=key.into();
                        self.filter=self.key.clone();
                        self.value=self.draft.value(key).unwrap_or_default();
                    }
                }
            });
            let Some(job)=session.job() else{return};
            let count=job.layers().len();
            if count==0{return;}
            self.mix_layer=self.mix_layer.clamp(1,count);
            u.add(ui::Slider::new(&mut self.mix_layer,1..=count).text("Strato da verificare"));
            if u.button("Calcola miscela").clicked(){
                self.message=self.mixture_summary(job).unwrap_or_else(|e|e);
            }
        });
    }

    fn mixture_summary(&self, job: &orca_rust_core::job::Job) -> Result<String, String> {
        let plan = self.draft.material_plan(job)?;
        let rows = plan["layers"][self.mix_layer - 1]["mixtures"]
            .as_array()
            .filter(|a| !a.is_empty())
            .ok_or("Lo strato non usa miscele. Verifica gli slot assegnati ai percorsi.")?;
        let mut text = format!(
            "Strato {} · {} cambi nel lavoro",
            self.mix_layer, plan["changes"]
        );
        for row in rows {
            text.push_str(&format!("\nT{} → ", row["slot"]));
            if let Some(parts) = row["components"].as_array() {
                let items = parts
                    .iter()
                    .map(|p| {
                        format!(
                            "T{} {:.1}% ({:.4} mm)",
                            p["slot"],
                            p["fraction"].as_f64().unwrap_or_default() * 100.,
                            p["height_mm"].as_f64().unwrap_or_default()
                        )
                    })
                    .collect::<Vec<_>>();
                text.push_str(&items.join(" + "));
            }
        }
        if let Some(warnings) = plan["mixing"]["warnings"].as_array() {
            for warning in warnings.iter().filter_map(|s| s.as_str()) {
                text.push('\n');
                text.push_str(warning);
            }
        }
        Ok(text)
    }
    fn grouping_panel(&mut self, u: &mut ui::Ui, session: &Session) {
        u.collapsing("Assegnazione dei filamenti · due estrusori", |u| {
            self.grouping_controls(u, session)
        });
    }
    fn grouping_controls(&mut self, u: &mut ui::Ui, session: &Session) {
        u.small("Prepara il modello, poi carica il profilo dei materiali in bozza. Il confronto usa i percorsi esistenti e lascia invariato il G-code.");
        for (key, label) in [
            (
                "enable_filament_dynamic_map",
                "Ricalcola quando cambia il gruppo di filamenti",
            ),
            (
                "group_algo_with_time",
                "Includi i tempi di stampa nella mappa statica",
            ),
        ] {
            let mut active = self
                .draft
                .value(key)
                .is_some_and(|s| matches!(s.trim_matches('"'), "1" | "true"));
            if u.checkbox(&mut active, label).changed() {
                match self
                    .draft
                    .edit_project(key, if active { "true" } else { "false" })
                {
                    Ok(()) => {
                        if self.key == key {
                            self.value = self.draft.value(key).unwrap_or_default();
                        }
                        self.message = "Bozza aggiornata. Ricalcola l’assegnazione.".into();
                    }
                    Err(e) => self.message = e,
                }
            }
        }
        if u.add_enabled(
            session.job().is_some(),
            ui::Button::new("Confronta assegnazioni"),
        )
        .clicked()
            && let Some(job) = session.job()
        {
            self.message = self.assignment_summary(job).unwrap_or_else(|e| e);
        }
    }
    fn integration_panel(&mut self, u: &mut ui::Ui) {
        u.collapsing("Dispositivi ed estensioni · verifica offline", |u| {
            u.small("Salva copia include in chiaro credenziali, indirizzi e script. Controlla anche le note prima di condividere il profilo.");
            if u.button("Salva senza dispositivi ed estensioni").clicked() {
                self.message = self.save(true).map_or_else(
                    |e| e,
                    |()| "Copia senza le 19 opzioni salvata.".into(),
                );
            }
            u.small("Nessuna connessione, esecuzione di script o caricamento di estensioni.");
            let plan = match self.draft.integrations() {
                Ok(plan) => plan,
                Err(error) => {
                    u.label(error);
                    return;
                }
            };
            let h = &plan.host;
            let auth = match (h.auth, h.credentials_present) {
                ("external", _) => "accesso esterno",
                ("user", true) => "utente e password presenti",
                ("user", false) => "utente o password mancanti",
                (_, true) => "chiave presente",
                _ => "chiave assente",
            };
            let address = if h.address.is_empty() { "indirizzo assente" } else { "indirizzo impostato" };
            u.label(format!("{} · {address} · {auth}", h.kind));
            if h.ignore_revocation {
                u.colored_label(ui::Color32::YELLOW, "Il profilo richiede di ignorare la revoca dei certificati.");
            }
            let unresolved = plan.pipeline.iter().chain(&plan.agent)
                .filter(|c| c.plugin_key.is_none()).count();
            u.label(format!("{} script, {} estensioni di slicing, {unresolved} riferimenti mancanti",
                plan.scripts.len(), plan.pipeline.len()));
            if plan.process.malformed || plan.printer.malformed || plan.filament.malformed {
                u.label("Configurazione di estensione non valida. Controlla gli array JSON.");
            }
        });
    }
    fn save(&self, omit_integrations: bool) -> Result<(), String> {
        let data = if omit_integrations {
            self.draft.without_integrations()?.json()
        } else {
            self.draft.json()
        };
        let mut options = std::fs::OpenOptions::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        options
            .create_new(true)
            .write(true)
            .open(self.filename.trim())
            .and_then(|mut file| file.write_all(data.as_bytes()))
            .map_err(|e| e.to_string())
    }
    pub fn render(&mut self, ctx: &ui::Context, session: &mut Session) -> bool {
        let mut open = self.open;
        let mut applied = false;
        ui::Window::new("Profilo JSON · OrcaSlicer 2.5.4")
            .open(&mut open)
            .default_width(560.)
            .vscroll(true)
            .show(ctx, |u| {
                u.label("Modifica il profilo, poi applica le opzioni supportate alla simulazione.");
                u.horizontal(|u| {
                    u.text_edit_singleline(&mut self.filename);
                    if u.button("Carica").clicked() {
                        self.message = self
                            .load()
                            .map_or_else(|e| e, |()| "Profilo caricato in bozza.".into());
                    }
                    if u.button("Salva copia").on_hover_text("Il JSON completo include eventuali credenziali in chiaro. Per ometterle apri Dispositivi ed estensioni.").clicked() {
                        self.message = self.save(false).map_or_else(|e| e, |()| "Copia salvata.".into());
                    }
                });
                u.collapsing("Estrusore e teste parallele",|u|{
                    match super::heads::panel(u,&mut self.draft,session.settings().volume){
                        Ok(Some(k))=>{
                            if self.key==k{self.value=self.draft.value(k).unwrap_or_default();}
                            self.message="Bozza aggiornata. Applica il profilo per vedere le zone.".into();
                        }
                        Ok(None)=>(),
                        Err(e)=>{u.colored_label(ui::Color32::LIGHT_RED,e);}
                    }
                });
                self.resin.panel(u, &self.draft,session);
                self.copies_panel(u,session);
                self.mixing_panel(u,session);
                self.grouping_panel(u,session);
                self.integration_panel(u);
                self.presets(u);
                u.separator();
                u.horizontal(|u| {
                    u.add(ui::TextEdit::singleline(&mut self.filter).hint_text("Cerca chiave…"));
                    u.checkbox(&mut self.only_native, "Solo opzioni attive");
                });
                let filter = self.filter.to_ascii_lowercase();
                let rows: Vec<_> = CATALOG
                    .lines()
                    .chain(["pause_layers\tInts\tlocale","custom_gcode_layers\tInts\tlocale"])
                    .filter_map(|row| {
                        let mut fields = row.split('\t');
                        let key = fields.next()?;
                        ((key.contains(&filter) || (key.bytes().any(|c| c.is_ascii_uppercase())
                            && key.to_ascii_lowercase().contains(&filter))) && (!self.only_native || supported(key)))
                            .then_some((key, fields.next()?, fields.next()?))
                    })
                    .collect();
                u.small(format!(
                    "{} risultati · verde = opzione attiva · grigio = solo conservazione",
                    rows.len()
                ));
                ui::ScrollArea::vertical()
                    .max_height(207.)
                    .auto_shrink([false, false])
                    .show_rows(u, 21., rows.len(), |u, range| {
                        for &(key, kind, group) in &rows[range] {
                            u.horizontal(|u| {
                                let color = if supported(key) {
                                    super::ACCENT
                                } else {
                                    ui::Color32::LIGHT_GRAY
                                };
                                if u.selectable_label(
                                    key == self.key,
                                    ui::RichText::new(key).color(color),
                                )
                                .clicked()
                                {
                                    self.key = key.to_owned();
                                    self.value = self.draft.value(key).unwrap_or_default();
                                }
                                u.weak(format!("{group} · {kind}"));
                            });
                        }
                    });
                if !self.key.is_empty() {
                    u.label(&self.key);
                    u.small("Valore JSON, es. 2, \"20%\" o [\"0.4\"]. Lascia vuoto per rimuovere.");
                    if orca_rust_core::profile::resin::supports(&self.key) {
                        u.small("Usata in Resina SLA. Aggiorna la bozza, poi ricalcola il piano per vedere il risultato.");
                    } else if self.key=="extruder" || self.key.ends_with("_filament_id") ||
                        matches!(self.key.as_str(),"support_filament"|"support_interface_filament") {
                        u.small("0 eredita il filamento attivo. 1 indica il primo filamento. La simulazione usa solo il primo e avvisa per gli altri indici.");
                        if self.key=="extruder" {
                            u.small("Si applica alle pareti, alle superfici e al riempimento che ereditano il filamento. I supporti hanno selettori separati.");
                        }
                    } else if self.key=="support_interface_not_for_body"{
                        u.small("Se attivo, preferisce un materiale diverso per la base quando disponibile. Con un solo filamento la base usa lo stesso materiale.");
                    } else if orca_rust_core::profile::presets::supports(&self.key) {
                        u.small("Per i riferimenti ad altri profili usa la libreria locale. Le liste esplicite hanno precedenza sulle condizioni.");
                    }
                    if Details::supports(&self.key) {
                        u.small("Dati del profilo disponibili nei messaggi e nei controlli. Imposta gcode_skip_config_block a 1 per ometterli dal blocco di configurazione esportato.");
                    }
                    match self.key.as_str(){
                        "enable_belt_purge_tower"=>{u.small("Stima un prisma di spurgo nel piano materiali con più filamenti. Nessuna estrusione di spurgo nel G-code.");}
                        "belt_purge_tower_width"=>{u.small("Larghezza del prisma attraverso il nastro, almeno 1 mm. Il piano riserva 1 mm fra le isole.");}
                        "belt_purge_tower_object"=>{u.small("Contrassegno interno del prisma. Esclude il brim e impedisce di generare una seconda torre.");}
                        "leading_brim_length"=>{u.small("Estende il bordo davanti al pezzo lungo il nastro da 0 a 100 mm. Con leading_edge_only limita il bordo al primo contatto.");}
                        "extra_brim_width"=>{u.small("Aggiunge da 0 a 100 mm per lato al bordo esterno del nastro, inclusa la parte anteriore.");}
                        "belt_support_floor_offset"=>{u.small("Sposta il piano di taglio dei soli supporti da −500 a 500 mm. I valori negativi lasciano più materiale.");}
                        "belt_printer"=>{u.small("Ruota il modello per il taglio. La simulazione usa gli assi macchina, movimenti lineari e sollevamento normale.");}
                        "belt_printer_infinite_y"=>{u.small("Apre il piatto rettangolare in entrambe le direzioni Y per il controllo di contenimento sul nastro.");}
                        "belt_slice_rotation"=>{u.small("Asse di rotazione prima del taglio. Usa none, x, y o z.");}
                        "belt_slice_rotation_angle"=>{u.small("Rotazione da −180 a 180 gradi. I profili base a nastro usano 45 gradi su X.");}
                        "belt_frame_tilt_decouple"=>{u.small("Consente di specificare un’inclinazione macchina indipendente dal taglio.");}
                        "belt_frame_tilt_angle"=>{u.small("Inclinazione macchina da −89,9 a 89,9 gradi con angolo indipendente attivo.");}
                        "gcode_remap_x"|"gcode_remap_y"|"gcode_remap_z"=>{u.small("Scegli l’asse di ingresso x, y o z. Il prefisso pos_ conserva il valore, neg_ lo nega, rev_ lo sottrae al massimo dell’asse.");}
                        "interface_shells"=>{u.small("Crea gusci solidi dove cambia il materiale tra strati adiacenti. Disattivato in modalità spirale.");}
                        "interlocking_beam"=>{u.small("Alterna le travi fra due materiali a contatto. Sostituisce i limiti laterali della pittura. Il G-code di simulazione resta a utensile singolo.");}
                        "interlocking_beam_width"=>{u.small("Larghezza in mm di una trave. Minimo 0,01 mm. La cella contiene due travi.");}
                        "interlocking_beam_layer_count"=>{u.small("Numero intero di strati prima della rotazione di 90°. Minimo 1.");}
                        "interlocking_orientation"=>{u.small("Rotazione della griglia da 0 a 360 gradi attorno al centro del modello.");}
                        "interlocking_depth"=>{u.small("Profondità dell’incastro in celle. Minimo 1.");}
                        "interlocking_boundary_avoidance"=>{u.small("Distanza in celle dal bordo esterno e dalle superfici esposte. Con 0 le travi possono raggiungere l’esterno.");}
                        "top_color_penetration_layers"|"bottom_color_penetration_layers"=>{u.small("Numero di strati interessati dal colore della superficie. Con 0 eredita il numero di strati del guscio corrispondente.");}
                        "mmu_segmented_region_max_width"=>{u.small("Spessore laterale in mm del colore dipinto. Con 0 raggiunge il centro.");}
                        "mmu_segmented_region_interlocking_depth"=>{u.small("Sostituisce lo spessore laterale sugli strati di indice pari, a partire da zero. Con 0 resta lo spessore normale.");}
                        "bed_custom_model"|"bed_custom_texture"=>{
                            u.small("Percorso locale tra virgolette. Usa un file STL per il modello e PNG o SVG per la texture. I percorsi relativi partono dalla cartella del profilo caricato.");
                            u.small("Dopo aver applicato la bozza, scegli Carica risorse in Piatto → Aspetto del piatto. Una stringa vuota ripristina la risorsa del produttore.");
                        }
                        "printing_by_object_gcode"=>{u.small(r#"Solo fra oggetti in sequenza. Esempio "M117 Oggetto {current_object_idx}". L’indice parte da zero. I movimenti personalizzati sono esclusi."#);}
                        "machine_pause_gcode"|"pause_layers"=>{u.small(r#"Imposta lo script machine_pause_gcode, per esempio "M25", poi gli strati in pause_layers, per esempio [2,6]. Il primo strato vale 1."#);}
                        "template_custom_gcode"|"custom_gcode_layers"=>{u.small(r#"Associa template_custom_gcode, per esempio "M118 Altezza {layer_z}", agli strati in custom_gcode_layers, per esempio [3,5]."#);}
                        "thumbnails"|"thumbnails_format"=>{u.small(r#"Esempio "48x48/PNG, 300x300/JPG". Formati disponibili PNG, JPG, QOI, BTT_TFT, COLPIC. Il formato generale vale per le dimensioni senza suffisso."#);}
                        "best_object_pos"=>{u.small(r#"Frazioni del piatto tra 0 e 1, per esempio "0.25,0.75". Si applica con la disposizione automatica."#);}
                        "use_3mf"=>{u.small("Se attivo, esporta la simulazione in .gcode.3mf con la mesh e la miniatura. Usa il nome del profilo nella sezione Esporta.");}
                        "filename_format"=>{u.small(r#"Esempio "{input_filename_base}_{print_time}.simulation.gcode". Dopo il taglio usa il pulsante nella sezione Esporta."#);}
                        "time_cost"=>{u.small("Costo orario della macchina. La durata stimata esclude le attese di riscaldamento e le pause manuali.");}
                        "disable_m73"=>{u.small("Imposta false per generare percentuale e minuti residui nella simulazione.");}
                        _=>()
                    }
                    let role = LayerChanges::is_role_key(&self.key);
                    let job = LayerChanges::is_job_key(&self.key);
                    if job {
                        u.small("Solo simulazione con un utensile. Usa messaggi, commenti, condizioni e comandi termici o ventole. I movimenti e le macro generiche disattivano tutto lo script.");
                    }
                    if job || role || matches!(self.key.as_str(), "layer_change_gcode" | "before_layer_change_gcode") {
                        if role {
                            u.small("A ogni cambio di estrusione gli script seguono l’ordine macchina, filamento, processo. Il primo strato vale 1. Il ruolo precedente iniziale è Mixed.");
                        }
                        u.small(r#"Testo JSON tra virgolette. Usa \n per separare le righe. Le istruzioni non supportate disattivano l’intero campo."#);
                        if u.button("Inserisci esempio nel campo").clicked() {
                            self.value = if role {
                                r#""M117 [layer_num] [last_extrusion_role] -> [extrusion_role]""#
                            } else if job {
                                match self.key.as_str() {
                                    "file_start_gcode" => r#""; Durata {print_time_total_sec} s""#,
                                    "machine_start_gcode" => r#""M117 Inizio {total_layer_count} strati""#,
                                    "filament_start_gcode" => r#""M117 Filamento {current_filament_id}""#,
                                    "time_lapse_gcode" => r#""M117 Foto {layer_num+1}""#,
                                    "wrapping_detection_gcode" => r#""{if layer_num < wrapping_detection_layers}M117 Controllo {layer_num}{endif}""#,
                                    _ => r#""M117 Fine Z{max_layer_z}""#,
                                }
                            } else if self.key == "layer_change_gcode" {
                                r#""; Carico [curr_accumulated_mass] g\nM201 Y{round(curr_y_acceleration_limit)}""#
                            } else {
                                r#""M117 Strato {layer_num+1}/{total_layer_count} Z[layer_z]""#
                            }.to_owned();
                        }
                    }
                    self.value_editor(u);
                    if u.button("Aggiorna bozza").clicked() {
                        self.message = self
                            .draft
                            .edit_project(&self.key, &self.value)
                            .map_or_else(|e| e, |()| "Bozza aggiornata.".into());
                    }
                }
                if let Some(message) = self.draft.selection_warning() {
                    u.colored_label(u.visuals().warn_fg_color, message);
                }
                for choices in self.draft.conflict_choices() {
                    u.group(|u| {
                        u.strong("Conflitto nella bozza FFF");
                        u.small("Scegli una correzione per la simulazione. Gli script di avvio rimangono invariati.");
                        for &choice in choices {
                            if u.button(choice.label()).clicked() {
                                self.message = match self.draft.resolve_conflict(choice) {
                                    Ok(()) => {
                                        self.value = self.draft.value(&self.key).unwrap_or_default();
                                        format!("Bozza aggiornata. {}", choice.label())
                                    }
                                    Err(e) => e,
                                };
                            }
                        }
                    });
                }
                if u.button("Applica bozza alla simulazione FFF").clicked() {
                    self.message = match session.apply_profile(&self.draft) {
                        Ok(ignored) => {
                            applied = true;
                            let mut message = format!(
                                "Profilo applicato. {} chiavi solo conservate.",
                                ignored.len()
                            );
                            for warning in session.profile_details().preset_warnings() {
                                message.push(' ');
                                message.push_str(warning);
                            }
                            for key in ignored.iter().filter(|k| supported(k)) {
                                message.push_str(&format!(" Sintassi non supportata in {key}."));
                            }
                            message
                        }
                        Err(error) => error,
                    };
                }
                u.label(&self.message);
            });
        self.open = open;
        applied
    }
}

pub(super) fn details(u: &mut ui::Ui, data: &Details) {
    if data.entries().len() == 0 {
        return;
    }
    u.collapsing("Dati stampante e filamento", |u| {
        let colors: Vec<_> = data
            .palette()
            .into_iter()
            .filter_map(|s| ui::Color32::from_hex(s).ok())
            .collect();
        if !colors.is_empty() {
            let gradient = data.gradient();
            let (rect, _) = u.allocate_exact_size(
                ui::vec2(u.available_width().min(190.), 18.),
                ui::Sense::hover(),
            );
            let mut mesh = ui::Mesh::default();
            let slices = colors.len() - usize::from(gradient);
            for i in 0..slices {
                let x = |n: usize| rect.left() + rect.width() * n as f32 / slices as f32;
                for (j, color) in [(i, colors[i]), (i + 1, colors[i + usize::from(gradient)])] {
                    mesh.colored_vertex(ui::pos2(x(j), rect.top()), color);
                    mesh.colored_vertex(ui::pos2(x(j), rect.bottom()), color);
                }
                let base = 4 * i as u32;
                mesh.add_triangle(base, base + 1, base + 2);
                mesh.add_triangle(base + 2, base + 1, base + 3);
            }
            u.painter().add(ui::Shape::mesh(mesh));
            if colors.len() > 1 {
                u.small(if gradient {
                    "Filamento sfumato"
                } else {
                    "Filamento a bande"
                });
            }
        }
        if data.filament_assignments().next().is_some() {
            u.collapsing("Filamenti per funzione", |u| {
                u.small("Un solo filamento nella simulazione. 0 eredita il materiale attivo.");
                for (key, configured, effective) in data.filament_assignments() {
                    u.label(format!(
                        "{key} · impostato {configured} · usato {effective}"
                    ));
                }
            });
        }
        let hardness = data.hardness();
        if hardness > 0 {
            u.label(format!("Durezza ugello {hardness} HRC"));
        }
        u.small("Valori del profilo applicato. Puoi modificarli nell’editor JSON.");
        for (key, value) in data.entries() {
            if !key.starts_with("filament_dev_") {
                u.weak(key);
                u.label(value.join(", "));
            }
        }
        if data
            .entries()
            .any(|(name, _)| name.starts_with("filament_dev_"))
        {
            u.collapsing("Essiccazione", |u| {
                u.small("Dati informativi. Il simulatore non avvia il dispositivo.");
                for (name, values) in data.entries() {
                    if let Some(key) = name.strip_prefix("filament_dev_") {
                        u.weak(key.replace('_', " "));
                        u.label(values.join(", "));
                    }
                }
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_and_filtered_profile_files_are_separate_and_never_overwrite() {
        let path = std::env::temp_dir().join(format!(
            "rust-slicer-{}-integrations.json",
            std::process::id()
        ));
        let mut editor = Editor {
            filename: path.to_string_lossy().into_owned(),
            ..Default::default()
        };
        editor.draft.put("printhost_apikey", "secret");
        editor.draft.put("layer_height", "0.16");
        editor.save(true).unwrap();
        assert!(editor.save(false).is_err());
        let stripped = std::fs::read_to_string(&path).unwrap();
        assert!(!stripped.contains("secret") && stripped.contains("layer_height"));
        std::fs::remove_file(&path).unwrap();
        editor.save(false).unwrap();
        assert!(std::fs::read_to_string(&path).unwrap().contains("secret"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                std::fs::metadata(&path).unwrap().permissions().mode() & 0o077,
                0
            );
        }
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn bundled_a1_selects_the_standard_machine_without_overwriting_the_draft() {
        let mut editor = Editor::default();
        editor.draft.put("layer_height", "0.16");
        let before = editor.draft.json();
        editor.load_a1().unwrap();
        assert_eq!(editor.sources, 1);
        assert_eq!(editor.selected, [PresetLibrary::A1_STANDARD, "", ""]);
        assert_eq!(editor.draft.json(), before);
        let mut selection = Profile::default();
        selection.put("printer_settings_id", &editor.selected[0]);
        let draft = editor.library.resolve(&selection).unwrap();
        let report = draft.check().unwrap();
        assert_eq!((report.nozzle, report.height), (0.4, 0.2));
        assert_eq!(report.plate, "Textured PEI Plate");
        let ctx = ui::Context::default();
        let _ = ctx.run(Default::default(), |ctx| {
            ui::CentralPanel::default().show(ctx, |u| editor.library_controls(u));
        });
        assert_eq!(editor.draft.json(), before);
    }

    #[test]
    fn library_results_do_not_overwrite_selected_presets_or_the_draft() {
        let mut editor = Editor::default();
        editor.draft.put("layer_height", "0.16");
        let before = editor.draft.json();
        let library =
            PresetLibrary::from_json(include_str!("../../examples/presets.json")).unwrap();
        editor.pending = Some(std::thread::spawn(move || {
            Ok(LibraryResult::Vendor(library))
        }));
        let finish = |editor: &mut Editor| {
            while !editor.pending.as_ref().unwrap().is_finished() {
                std::thread::yield_now();
            }
            editor.finish_library_task();
        };
        finish(&mut editor);
        editor.selected[1] = "Quality".into();
        let lib = editor.library.clone();
        editor.pending = Some(std::thread::spawn(move || {
            let mut profile = Profile::default();
            profile.put("print_settings_id", "Quality");
            lib.suggest("machine", &profile)
                .map(|rows| LibraryResult::Matches(0, rows))
        }));
        finish(&mut editor);
        assert_eq!(
            editor.suggestions.as_ref().unwrap().rows[0].name,
            "Workshop 0.4"
        );
        let ctx = ui::Context::default();
        let _ = ctx.run(Default::default(), |ctx| {
            ui::CentralPanel::default().show(ctx, |u| editor.library_controls(u));
        });
        assert_eq!(editor.selected, ["", "Quality", ""]);
        assert_eq!(editor.draft.json(), before);
        let lib = editor.library.clone();
        editor.pending = Some(std::thread::spawn(move || {
            let mut profile = Profile::default();
            profile.put("print_settings_id", "Quality");
            lib.auto_printer(&profile).map(LibraryResult::Printer)
        }));
        finish(&mut editor);
        assert_eq!(editor.selected, ["Workshop 0.4", "Quality", ""]);
        assert_eq!(editor.draft.json(), before);
    }
}
