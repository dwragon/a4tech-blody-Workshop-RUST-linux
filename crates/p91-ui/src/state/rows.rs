//! Row construction for every screen.
//!
//! Kept apart from the state machine so adding a field is a local edit: the
//! frontends render whatever [`Row`]s this module produces.

use super::*;

fn info(lang: Lang, id: RowId, label: Key, value: impl Into<String>, detail: Key) -> Row {
    Row::new(id, label.text(lang), value, RowKind::Info).with_detail(detail.text(lang))
}

fn action(lang: Lang, id: RowId, label: Key, detail: Key) -> Row {
    Row::new(id, label.text(lang), "›", RowKind::Action { enabled: true })
        .with_detail(detail.text(lang))
}

impl App {
    /// Rows of the active screen.
    pub fn rows(&self) -> Vec<Row> {
        match self.screen {
            Screen::Device => self.device_rows(),
            Screen::Sensitivity => self.sensitivity_rows(),
            Screen::Lighting => self.lighting_rows(),
            Screen::Profiles => self.profile_rows(),
            Screen::Buttons => self.planned_rows(
                RowId::ButtonsPlanned,
                Key::RowButtonsStatus,
                Key::PlannedButtons,
            ),
            Screen::Macros => self.planned_rows(
                RowId::MacrosPlanned,
                Key::RowMacrosStatus,
                Key::PlannedMacros,
            ),
            Screen::Input => self.input_rows(),
            Screen::Log => self.log_rows(),
        }
    }

    /// The full view model for the active screen.
    pub fn view(&self) -> ScreenView {
        ScreenView {
            screen: self.screen,
            title: self.screen.title(self.lang).to_owned(),
            subtitle: self.screen.subtitle(self.lang).to_owned(),
            rows: self.rows(),
        }
    }

    /// Badge for the draft/device comparison.
    pub fn diverged_badge(&self) -> String {
        match self.diverged() {
            Some(true) => Key::DivergedBadge.text(self.lang).to_owned(),
            Some(false) => Key::MatchBadge.text(self.lang).to_owned(),
            None => Key::Unknown.text(self.lang).to_owned(),
        }
    }

    fn footer_rows(&self) -> Vec<Row> {
        vec![
            action(self.lang, RowId::Apply, Key::RowApply, Key::DetailApply),
            action(self.lang, RowId::Backup, Key::RowBackup, Key::DetailBackup),
            action(
                self.lang,
                RowId::Restore,
                Key::RowRestore,
                Key::DetailRestore,
            ),
            action(
                self.lang,
                RowId::SaveDraft,
                Key::RowSaveDraft,
                Key::DetailDraftSaved,
            ),
            action(self.lang, RowId::Revert, Key::RowRevert, Key::DetailRevert),
        ]
    }

    fn device_rows(&self) -> Vec<Row> {
        let lang = self.lang;
        let unknown = Key::Unknown.text(lang);
        let yes_no = |flag: bool| {
            if flag {
                Key::Yes.text(lang)
            } else {
                Key::No.text(lang)
            }
        };
        let card = self.card.as_ref();
        let mut rows = vec![
            info(
                lang,
                RowId::Connection,
                Key::RowConnection,
                if self.offline {
                    Key::OfflineBadge.text(lang)
                } else if card.is_some() {
                    Key::ConnectedBadge.text(lang)
                } else {
                    unknown
                },
                Key::DetailConnection,
            ),
            info(
                lang,
                RowId::Model,
                Key::RowModel,
                card.map(|card| card.model.clone())
                    .unwrap_or_else(|| unknown.to_owned()),
                Key::DetailConnection,
            ),
            info(
                lang,
                RowId::MouseId,
                Key::RowMouseId,
                card.map(|card| card.mouse_id.clone())
                    .unwrap_or_else(|| unknown.to_owned()),
                Key::DetailConnection,
            ),
            info(
                lang,
                RowId::Firmware,
                Key::RowFirmware,
                card.and_then(|card| card.firmware.clone())
                    .unwrap_or_else(|| unknown.to_owned()),
                Key::DetailConnection,
            ),
            info(
                lang,
                RowId::PollRate,
                Key::RowPollRate,
                card.map(|card| format!("{} Hz", card.poll_rate_hz))
                    .unwrap_or_else(|| unknown.to_owned()),
                Key::DetailConnection,
            ),
            info(
                lang,
                RowId::Initialized,
                Key::RowInitialized,
                card.map(|card| yes_no(card.initialized)).unwrap_or(unknown),
                Key::DetailConnection,
            ),
            info(
                lang,
                RowId::Backlight,
                Key::RowBacklightLive,
                card.and_then(|card| card.brightness)
                    .map(|level| level.to_string())
                    .unwrap_or_else(|| unknown.to_owned()),
                Key::DetailBrightness,
            ),
            info(
                lang,
                RowId::MagicSensitivity,
                Key::RowMagicSensitivity,
                self.device_magic
                    .clone()
                    .unwrap_or_else(|| unknown.to_owned()),
                Key::DetailDraftState,
            ),
            info(
                lang,
                RowId::MagicProfile,
                Key::RowMagicProfile,
                card.and_then(|card| card.magic_profile.clone())
                    .unwrap_or_else(|| unknown.to_owned()),
                Key::DetailDraftState,
            ),
            info(
                lang,
                RowId::DraftDpi,
                Key::RowDraftDpi,
                self.draft.state.sensitivity.dpi.to_string(),
                Key::DetailDpi,
            ),
            info(
                lang,
                RowId::DraftMode,
                Key::RowDraftMode,
                self.draft.state.sensitivity.mode.to_string(),
                Key::DetailDpiMode,
            ),
            info(
                lang,
                RowId::DraftProfile,
                Key::RowDraftProfile,
                self.draft.state.active_profile.to_string(),
                Key::DetailProfileSlot,
            ),
            info(
                lang,
                RowId::DraftState,
                Key::RowDraftState,
                self.diverged_badge(),
                Key::DetailDraftState,
            ),
            Row::new(
                RowId::Language,
                Key::RowLanguage.text(lang),
                self.lang.native(),
                RowKind::Choice {
                    options: Lang::ALL
                        .iter()
                        .map(|lang| lang.native().to_owned())
                        .collect(),
                    selected: Lang::ALL
                        .iter()
                        .position(|lang| *lang == self.lang)
                        .unwrap_or(0),
                },
            )
            .with_detail(Key::DetailLanguage.text(lang)),
            action(lang, RowId::Reload, Key::RowReload, Key::DetailReload),
            action(lang, RowId::Help, Key::RowHelp, Key::HelpBody),
        ];
        rows.extend(self.footer_rows());
        rows
    }

    fn sensitivity_rows(&self) -> Vec<Row> {
        let lang = self.lang;
        let state = &self.draft.state;
        let sensitivity = state.sensitivity;
        let mut rows = vec![
            Row::new(
                RowId::Dpi,
                Key::RowDpi.text(lang),
                sensitivity.dpi.to_string(),
                RowKind::Number {
                    value: sensitivity.dpi as i64,
                    min: MIN_DPI as i64,
                    max: MAX_DPI as i64,
                    step: DPI_STEP as i64,
                },
            )
            .with_detail(Key::DetailDpi.text(lang)),
            Row::new(
                RowId::DpiMode,
                Key::RowDpiMode.text(lang),
                sensitivity.mode.to_string(),
                RowKind::Number {
                    value: sensitivity.mode as i64,
                    min: 0,
                    max: DPI_MODES as i64 - 1,
                    step: 1,
                },
            )
            .with_detail(Key::DetailDpiMode.text(lang)),
            Row::new(
                RowId::ProfileSlot,
                Key::RowProfileSlot.text(lang),
                state.active_profile.to_string(),
                RowKind::Number {
                    value: state.active_profile as i64,
                    min: 0,
                    max: LAST_PROFILE as i64,
                    step: 1,
                },
            )
            .with_detail(Key::DetailProfileSlot.text(lang)),
            action(
                lang,
                RowId::ProfileSelect,
                Key::RowProfileSelect,
                Key::DetailProfileSelect,
            ),
            info(
                lang,
                RowId::AxisA,
                Key::RowAxisA,
                sensitivity.axis_a.to_string(),
                Key::DetailAxis,
            ),
            info(
                lang,
                RowId::AxisB,
                Key::RowAxisB,
                sensitivity.axis_b.to_string(),
                Key::DetailAxis,
            ),
            info(
                lang,
                RowId::DraftState,
                Key::RowDraftState,
                self.diverged_badge(),
                Key::DetailDraftState,
            ),
        ];
        rows.extend(self.footer_rows());
        rows
    }

    fn lighting_rows(&self) -> Vec<Row> {
        let lang = self.lang;
        let options = brightness_choices(lang);
        let selected = brightness_selected(self.draft.state.brightness);
        let live = self
            .card
            .as_ref()
            .and_then(|card| card.brightness)
            .map(|level| level.to_string())
            .unwrap_or_else(|| Key::Unknown.text(lang).to_owned());
        let mut rows = vec![
            Row::new(
                RowId::Brightness,
                Key::RowBrightness.text(lang),
                options
                    .get(selected)
                    .cloned()
                    .unwrap_or_else(|| Key::Unknown.text(lang).to_owned()),
                RowKind::Choice { options, selected },
            )
            .with_detail(Key::DetailBrightness.text(lang)),
            info(
                lang,
                RowId::Backlight,
                Key::RowBacklightLive,
                live,
                Key::DetailBrightness,
            ),
            info(
                lang,
                RowId::RgbPlanned,
                Key::RowRgbPlanned,
                Key::PlannedMacros.text(lang),
                Key::DetailRgb,
            ),
        ];
        rows.extend(self.footer_rows());
        rows
    }

    fn profile_rows(&self) -> Vec<Row> {
        let lang = self.lang;
        let state = &self.draft.state;
        let summary = format!(
            "{} dpi · mode {} · profile {}",
            state.sensitivity.dpi, state.sensitivity.mode, state.active_profile
        );
        let mut rows = vec![
            info(
                lang,
                RowId::ProfileName,
                Key::RowProfileName,
                summary,
                Key::DetailProfileSave,
            ),
            info(
                lang,
                RowId::DraftState,
                Key::RowDraftState,
                self.diverged_badge(),
                Key::DetailDraftState,
            ),
            info(
                lang,
                RowId::ProfileName,
                Key::RowSavedProfiles,
                if self.profiles.is_empty() {
                    Key::NoneYet.text(lang).to_owned()
                } else {
                    self.profiles.len().to_string()
                },
                Key::DetailProfileLoad,
            ),
        ];
        for (index, profile) in self.profiles.iter().enumerate() {
            let brightness = profile
                .brightness
                .map(|level| format!(" · light {level}"))
                .unwrap_or_default();
            rows.push(
                Row::new(
                    RowId::Profile(index),
                    profile.name.clone(),
                    format!(
                        "{} dpi · mode {} · profile {}{brightness}",
                        profile.dpi, profile.mode, profile.profile
                    ),
                    RowKind::Action { enabled: true },
                )
                .with_detail(Key::DetailProfileLoad.text(lang)),
            );
        }
        rows.push(action(
            lang,
            RowId::ProfileSave,
            Key::RowProfileSave,
            Key::DetailProfileSave,
        ));
        rows.extend(self.footer_rows());
        rows
    }

    fn planned_rows(&self, id: RowId, label: Key, note: Key) -> Vec<Row> {
        let lang = self.lang;
        vec![
            info(lang, id, label, note.text(lang), Key::DetailPlanned),
            info(
                lang,
                RowId::DraftState,
                Key::RowDraftState,
                self.diverged_badge(),
                Key::DetailDraftState,
            ),
        ]
    }

    fn input_rows(&self) -> Vec<Row> {
        let lang = self.lang;
        let state = self.merger.state.label(lang);
        let detail = format!("{} — {}", Key::DetailMerger.text(lang), self.merger.detail);
        vec![
            info(
                lang,
                RowId::MergerService,
                Key::RowMergerService,
                state,
                Key::DetailMerger,
            )
            .with_detail(detail),
            action(
                lang,
                RowId::MergerStart,
                Key::RowMergerStart,
                Key::DetailMerger,
            ),
            action(
                lang,
                RowId::MergerStop,
                Key::RowMergerStop,
                Key::DetailMerger,
            ),
            action(
                lang,
                RowId::MergerRestart,
                Key::RowMergerRestart,
                Key::DetailMerger,
            ),
            info(
                lang,
                RowId::MergerHint,
                Key::RowMergerHint,
                "",
                Key::DetailMergerHint,
            ),
        ]
    }

    fn log_rows(&self) -> Vec<Row> {
        let lang = self.lang;
        let mut rows: Vec<Row> = self
            .log_tail(100)
            .iter()
            .map(|line| {
                let marker = match line.level {
                    Level::Info => "·",
                    Level::Ok => "✓",
                    Level::Error => "✗",
                };
                Row::new(
                    RowId::LogEntry,
                    format!("{marker} {}", line.text),
                    "",
                    RowKind::Info,
                )
            })
            .collect();
        if rows.is_empty() {
            rows.push(Row::new(
                RowId::LogEntry,
                Key::NoneYet.text(lang),
                "",
                RowKind::Info,
            ));
        }
        rows.push(action(
            lang,
            RowId::LogClear,
            Key::RowLogClear,
            Key::DetailLogClear,
        ));
        rows
    }
}
