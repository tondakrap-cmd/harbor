use super::*;
use egui::{vec2, Key, Modifiers, Sense};

impl Harbor {
    pub(super) fn offline(&mut self, ui: &mut egui::Ui, p: Palette) {
        card(ui, p, |ui| {
            ui.set_min_width(ui.available_width());
            if self.session.worker.busy {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.heading("Navazuji spojení…");
                });
            } else {
                ui.heading(if self.session.error.is_some() {
                    "Spojení se nepodařilo navázat"
                } else {
                    "Žádný připojený server"
                });
                ui.label("Vyberte profil, ověřte přihlašovací údaje nebo otevřete simulaci bez připojení.");
                if ui.add(p.action("Přejít na připojení   F3")).clicked() {
                    self.page = CONNECTION;
                }
            }
        });
    }

    fn connect_form(&mut self) {
        if self.switch_blocked() {
            self.message = "Před změnou serveru vyčkejte na dokončení operace.".into();
            return;
        }
        if let Err(error) = self.profile.validate() {
            self.message = error.to_string();
            return;
        }
        let previous = self.session.worker.generation();
        self.session.connect(
            self.profile.clone(),
            Secret(std::mem::take(&mut self.password)),
            false,
        );
        if previous != self.session.worker.generation() {
            self.message.clear();
            self.page = OVERVIEW;
        }
    }

    pub(super) fn connection(&mut self, ui: &mut egui::Ui, p: Palette) {
        let fresh = self.settings.profiles.is_empty() && self.session.profile.is_none();
        let mut demo = false;
        if !fresh {
            toolbar(ui, |ui| {
                search(ui, &mut self.filters[CONNECTION]);
                if ui.button("+ Nový profil").clicked() {
                    self.load_profile(Profile::default());
                }
                if ui
                    .add_enabled(!self.switch_blocked(), egui::Button::new("Otevřít DEMO"))
                    .on_hover_text("Simulace v paměti bez spojení se serverem.")
                    .clicked()
                {
                    demo = true;
                }
                if self.session.profile.is_some()
                    && ui
                        .add_enabled(!self.switch_blocked(), p.danger("Odpojit"))
                        .clicked()
                {
                    self.session.disconnect();
                }
                if self.switch_blocked() {
                    ui.label("Před změnou serveru vyčkejte na dokončení operace.");
                }
            });
        }
        self.split(
            ui,
            "connection_split",
            |app, ui| {
                if fresh {
                    panel_frame(p).inner_margin(22.).show(ui, |ui| {
                        ui.set_min_size(ui.available_size());
                        egui::ScrollArea::vertical().id_salt("getting_started").show(ui, |ui| {
                            let (rect, _) = ui.allocate_exact_size(vec2(48., 48.), Sense::hover());
                            crate::logo::paint(ui.painter(), rect, p.accent);
                            ui.add_space(10.);
                            ui.label(RichText::new("První připojení").font(p.title(22.)));
                            #[cfg(windows)]
                            ui.label("Pro místní i vzdálenou MariaDB použijte TCP s ověřením identity. Výchozí port je 3306.");
                            #[cfg(unix)]
                            ui.label("Pro místní server můžete použít Unix socket. Pro vzdálený server zvolte TCP s ověřením identity.");
                            ui.add_space(8.);
                            ui.label(emphasis("Nejprve ověřte spojení"));
                            ui.label("Otestovat zkontroluje údaje bez uložení profilu. Pro průzkum serveru zapněte režim Jen pro čtení.");
                            ui.add_space(12.);
                            ui.separator();
                            ui.add_space(8.);
                            ui.heading("Vyzkoušet bez serveru");
                            ui.label("Projděte si čekající dotaz a jeho blokující transakci v bezpečné simulaci.");
                            ui.add_space(6.);
                            demo = ui.button("Otevřít DEMO").clicked();
                        });
                    });
                    return;
                }
                panel_frame(p).show(ui, |ui| {
                    ui.set_min_size(ui.available_size());
                    let profiles: Vec<_> = app.settings.profiles.iter().filter(|x| matches_filter(&app.filters[CONNECTION], &[&x.name, &endpoint(x)])).cloned().collect();
                    ui.horizontal(|ui| {
                        ui.heading("Uložené profily");
                        badge(ui, p, &profiles.len().to_string(), p.muted);
                    });
                    egui::ScrollArea::vertical().id_salt("profiles").show(ui, |ui| {
                        if app.settings.profiles.is_empty() {
                            ui.label("První připojení uložte jako profil. Heslo se do nastavení nezapisuje.");
                        } else if profiles.is_empty() {
                            ui.label("Filtru neodpovídá žádný profil.");
                        }
                        for profile in profiles {
                            let selected = profile.id == app.profile.id;
                            let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 68.), Sense::click());
                            let border = if selected { p.accent } else { p.border };
                            ui.painter().rect_filled(
                                rect,
                                7.,
                                if selected {
                                    mix(p.surface, p.accent, 0.08)
                                } else if response.hovered() {
                                    p.bg
                                } else {
                                    p.surface
                                },
                            );
                            ui.painter().rect_stroke(rect, 7., Stroke::new(1., border), egui::StrokeKind::Inside);
                            icon(ui.painter(), rect.left_center() + vec2(24., 0.), CONNECTION, if selected { p.accent } else { p.muted });
                            let mut r = rect.shrink2(vec2(12., 0.));
                            r.min.x += 33.;
                            r.max.x -= 21.;
                            line(ui, r.translate(vec2(0., -11.)), &profile.name, bold(15.), p.ink);
                            let link = match &profile.transport {
                                Transport::Unix { .. } => "Unix socket".to_string(),
                                Transport::Tcp { host, port } => format!("{host}:{port}"),
                            };
                            line(ui, r.translate(vec2(0., 11.)), &format!("{}  ·  {link}", profile.user), FontId::proportional(13.5), p.muted);
                            if profile.read_only {
                                icon(ui.painter(), rect.right_center() - vec2(19., 0.), LOCK, p.muted);
                            }
                            if response.on_hover_text(endpoint(&profile)).clicked() && !selected {
                                app.load_profile(profile);
                            }
                        }
                        ui.add_space(10.);
                        ui.label(RichText::new("Výběr profilu neotevře spojení. Připojte se tlačítkem nebo zkratkou Ctrl+Enter.").color(p.muted));
                    });
                });
            },
            |app, ui| {
                let mut connect = !app.dialog_open() && ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Enter));
                let mut save = false;
                let mut test = false;
                app.detail_pane(
                    ui,
                    p,
                    "profile-form",
                    |app, ui| {
                        connect |= ui.add_enabled(!app.switch_blocked(), p.action("Připojit")).on_hover_text("Ctrl+Enter").clicked();
                        test = ui.button("Otestovat").clicked();
                        save = ui.button("Uložit profil").clicked();
                        if !app.profile.id.is_empty() && ui.button("Odstranit…").clicked() {
                            app.request_delete_profile();
                        }
                    },
                    |app, ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.selectable_value(&mut app.workspace.host_tab, false, emphasis("Připojení k MariaDB"));
                            ui.selectable_value(&mut app.workspace.host_tab, true, emphasis("Přístup k serveru"));
                            if app.workspace.show_test {
                                if let Some(result) = &app.session.test_result {
                                    if !result.contains("selhal") {
                                        ui.label(emphasis(result).color(p.good));
                                    }
                                } else if app.session.worker.busy {
                                    ui.spinner();
                                    ui.label("Ověřuji spojení…");
                                }
                            }
                        });
                        ui.add_space(4.);
                        if app.workspace.show_test {
                            if let Some(result) = app.session.test_result.as_ref().filter(|s| s.contains("selhal")) {
                                banner(ui, p, Severity::Critical, result, None);
                            }
                        }
                        let previous = app.profile.clone();
                        if app.workspace.host_tab {
                            app.host_form(ui);
                        } else {
                            app.profile_form(ui);
                        }
                        if previous != app.profile {
                            app.workspace.show_test = false;
                        }
                    },
                );
                // Use the values after all text fields have consumed this frame's input.
                if connect {
                    app.connect_form();
                } else if save {
                    app.save_profile();
                    if app.message.is_empty() {
                        app.message = "Profil uložen.".into();
                    }
                } else if test {
                    app.session.test_result = None;
                    app.workspace.show_test = app.session.request(Operation::TestConnection {
                        profile: app.profile.clone(),
                        password: Secret(app.password.clone()),
                    });
                }
            },
        );
        if demo && !self.switch_blocked() {
            self.session.connect(
                Profile {
                    name: "Ukázkový server".into(),
                    ..Default::default()
                },
                Secret::default(),
                true,
            );
            self.page = OVERVIEW;
        }
    }
}
