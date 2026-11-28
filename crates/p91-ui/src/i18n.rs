//! Localisation of the shared UI vocabulary.
//!
//! Every word the TUI or the GUI can show lives here, so adding a screen never
//! means hunting for strings in two frontends. The `strings!` table is the
//! single source of truth: it generates [`Key`], its `ALL` list (used by the
//! completeness test) and the lookup.

use serde::{Deserialize, Serialize};

/// Interface language.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Lang {
    /// English.
    #[default]
    En,
    /// Russian.
    Ru,
}

impl Lang {
    /// Both languages, in the order they are offered in the UI.
    pub const ALL: [Lang; 2] = [Lang::En, Lang::Ru];

    /// Short code used by `--lang` and `config.toml`.
    pub fn code(self) -> &'static str {
        match self {
            Lang::En => "en",
            Lang::Ru => "ru",
        }
    }

    /// Parse a code; `None` for anything unknown.
    pub fn from_code(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "en" | "en_us" | "en-gb" => Some(Lang::En),
            "ru" | "ru_ru" | "ru-ru" => Some(Lang::Ru),
            _ => None,
        }
    }

    /// Language name in that language.
    pub fn native(self) -> &'static str {
        match self {
            Lang::En => "English",
            Lang::Ru => "Русский",
        }
    }

    /// The other language.
    pub fn toggle(self) -> Self {
        match self {
            Lang::En => Lang::Ru,
            Lang::Ru => Lang::En,
        }
    }

    /// Pick a language from the environment (`LC_ALL`, `LC_MESSAGES`, `LANG`).
    ///
    /// Falls back to English, which is what the CLI speaks.
    pub fn detect() -> Self {
        for name in ["LC_ALL", "LC_MESSAGES", "LANG"] {
            if let Some(raw) = std::env::var_os(name) {
                let raw = raw.to_string_lossy();
                let base = raw.split(['.', '@']).next().unwrap_or("");
                if let Some(lang) = Self::from_code(base) {
                    return lang;
                }
            }
        }
        Lang::En
    }
}

impl std::fmt::Display for Lang {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.code())
    }
}

macro_rules! strings {
    ($($variant:ident => ($en:expr, $ru:expr),)*) => {
        /// A piece of UI text, resolved through [`Key::text`].
        #[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
        pub enum Key {
            $(#[doc = "One localised string."] $variant,)*
        }

        impl Key {
            /// Every key, for completeness tests and pickers.
            pub const ALL: &'static [Key] = &[$(Key::$variant,)*];

            /// The text in `lang`.
            pub fn text(self, lang: Lang) -> &'static str {
                match (self, lang) {
                    $((Key::$variant, Lang::En) => $en, (Key::$variant, Lang::Ru) => $ru,)*
                }
            }
        }
    };
}

strings! {
    // ── chrome ──────────────────────────────────────────────────────────────
    AppTitle => ("p91mouse — Bloody P91", "p91mouse — Bloody P91"),
    TabDevice => ("Device", "Устройство"),
    TabSensitivity => ("Sensitivity", "Чувствительность"),
    TabLighting => ("Lighting", "Подсветка"),
    TabProfiles => ("Profiles", "Профили"),
    TabButtons => ("Buttons", "Кнопки"),
    TabMacros => ("Macros", "Макросы"),
    TabInput => ("Input fix", "Двойной курсор"),
    TabLog => ("Log", "Журнал"),

    // ── screen headers ──────────────────────────────────────────────────────
    ScreenDeviceTitle => ("Device", "Устройство"),
    DeviceSubtitle => (
        "Read-only card, the local draft and the connection",
        "Карточка устройства, локальный черновик и связь"
    ),
    SensitivitySubtitle => (
        "Edits go to the draft; nothing reaches the mouse until Apply",
        "Правки идут в черновик; мышь не меняется до «Применить»"
    ),
    LightingSubtitle => (
        "Backlight 0..=3; RGB effects wait for new captures",
        "Яркость 0..=3; RGB-эффекты ждут новых дампов"
    ),
    ProfilesSubtitle => (
        "Presets under the config directory, loaded into the draft",
        "Пресеты в каталоге конфигурации, загружаются в черновик"
    ),
    ButtonsSubtitle => (
        "Button remapping is blocked by the protocol",
        "Переназначение кнопок упирается в протокол"
    ),
    MacrosSubtitle => (
        "Macros are blocked by the protocol",
        "Макросы упираются в протокол"
    ),
    InputSubtitle => (
        "The built-in native merger (p91mouse-input)",
        "Встроенный нативный мерджер (p91mouse-input)"
    ),
    LogSubtitle => ("What the interface did", "Что делал интерфейс"),

    // ── row labels ──────────────────────────────────────────────────────────
    RowConnection => ("Connection", "Связь"),
    RowModel => ("Model", "Модель"),
    RowMouseId => ("Mouse ID", "Mouse ID"),
    RowFirmware => ("Firmware", "Прошивка"),
    RowPollRate => ("Poll rate", "Частота опроса"),
    RowInitialized => ("Passport", "Паспорт"),
    RowBacklightLive => ("Backlight (device)", "Подсветка (мышь)"),
    RowMagicSensitivity => ("Magic: sensitivity", "Magic: чувствительность"),
    RowMagicProfile => ("Magic: profile", "Magic: профиль"),
    RowDraftDpi => ("Draft DPI", "DPI в черновике"),
    RowDraftMode => ("Draft DPI mode", "Ступень DPI в черновике"),
    RowDraftProfile => ("Draft profile", "Профиль в черновике"),
    RowDraftState => ("Draft vs mouse", "Черновик и мышь"),
    RowLanguage => ("Language", "Язык"),
    RowReload => ("Reload from disk and device", "Перечитать файлы и мышь"),
    RowHelp => ("Keys and help", "Клавиши и справка"),
    RowDpi => ("DPI", "DPI"),
    RowDpiMode => ("DPI mode (step)", "Ступень DPI"),
    RowAxisA => ("Axis A (unknown)", "Ось A (неизвестно)"),
    RowAxisB => ("Axis B (unknown)", "Ось B (неизвестно)"),
    RowProfileSlot => ("Profile slot", "Слот профиля"),
    RowProfileSelect => ("Switch on the mouse", "Переключить на мыши"),
    RowBrightness => ("Backlight", "Подсветка"),
    RowRgbPlanned => ("RGB effects", "RGB-эффекты"),
    RowProfileName => ("Profile", "Профиль"),
    RowProfileSave => ("Save draft as profile…", "Сохранить черновик как пресет…"),
    RowProfileLoad => ("Load selected profile", "Загрузить выбранный пресет"),
    RowSavedProfiles => ("Saved profiles", "Сохранённые пресеты"),
    RowButtonsStatus => ("Button remapping", "Переназначение кнопок"),
    RowMacrosStatus => ("Macros", "Макросы"),
    RowMergerService => ("Service", "Служба"),
    RowMergerStart => ("Start", "Запустить"),
    RowMergerStop => ("Stop", "Остановить"),
    RowMergerRestart => ("Restart", "Перезапустить"),
    RowMergerHint => ("Install / check", "Установка и проверка"),
    RowLogClear => ("Clear log", "Очистить журнал"),
    RowApply => ("Apply to mouse", "Применить к мыши"),
    RowBackup => ("Backup (snapshot)", "Бэкап (снимок)"),
    RowRestore => ("Restore newest backup", "Восстановить последний бэкап"),
    RowSaveDraft => ("Save draft", "Сохранить черновик"),
    RowRevert => ("Revert draft", "Откатить черновик"),

    // ── details / help for the selected row ─────────────────────────────────
    DetailConnection => (
        "Live HID device or an offline preview used by --snapshot",
        "Живое HID-устройство или офлайн-просмотр для --snapshot"
    ),
    DetailDpi => (
        "100..=8000 in steps of 100; confirmed up to 5000 by captures",
        "100..=8000 шагом 100; дампами подтверждено до 5000"
    ),
    DetailDpiMode => (
        "0..=4 — the five DPI steps stored in the profile",
        "0..=4 — пять ступеней DPI, хранящихся в профиле"
    ),
    DetailProfileSlot => (
        "0 or 1: the P91 has two profile slots",
        "0 или 1: у P91 два слота профилей"
    ),
    DetailProfileSelect => (
        "Sends 070c right away; Apply does not switch the slot",
        "Сразу отправляет 070c; Apply слот не переключает"
    ),
    DetailBrightness => (
        "0 = off, 3 = max; «not pinned» leaves the device value alone",
        "0 = выкл, 3 = максимум; «не задано» оставляет значение мыши как есть"
    ),
    DetailAxis => (
        "Mirrored back unchanged: the meaning is unknown (experiment #3)",
        "Возвращается без изменений: смысл неизвестен (эксперимент №3)"
    ),
    DetailApply => (
        "One atomic transaction; verifies the magic and clears the dirty flag",
        "Одна атомарная транзакция; проверяет magic и снимает флаг «не применено»"
    ),
    DetailBackup => (
        "Reads the passport, brightness and magics into the backups directory",
        "Читает паспорт, яркость и magic в каталог бэкапов"
    ),
    DetailRestore => (
        "Sends the newest backup back and updates the draft",
        "Возвращает последний бэкап в мышь и обновляет черновик"
    ),
    DetailReload => (
        "Re-reads draft.toml, the device card, presets and the merger state",
        "Перечитывает draft.toml, карточку мыши, пресеты и состояние службы"
    ),
    DetailDraftState => (
        "Compares the magic the draft would produce with the one the mouse reports",
        "Сравнивает magic, который даст черновик, с тем, что сообщает мышь"
    ),
    DetailLanguage => (
        "English / Русский; saved to config.toml",
        "English / Русский; сохраняется в config.toml"
    ),
    DetailProfileSave => (
        "Stores the current draft under a name; the mouse is not touched",
        "Сохраняет текущий черновик под именем; мышь не трогается"
    ),
    DetailProfileLoad => (
        "Loads a preset into the draft; Apply is still required",
        "Загружает пресет в черновик; всё ещё нужен «Применить»"
    ),
    DetailPlanned => (
        "Not implemented yet: needs new captures (plan.md stage 3)",
        "Пока не реализовано: нужны новые дампы (plan.md этап 3)"
    ),
    DetailRgb => (
        "Presets, speed and zones need the RGB tab captures (plan.md stage 4)",
        "Пресеты, скорость и зоны требуют дампов вкладки RGB (plan.md этап 4)"
    ),
    DetailMerger => (
        "The native merger removes the double cursor without evsieve",
        "Нативный мерджер убирает двойной курсор без evsieve"
    ),
    DetailMergerHint => (
        "sudo p91mouse fix-input --native --install",
        "sudo p91mouse fix-input --native --install"
    ),
    DetailLogClear => (
        "Clears the in-memory log only; the systemd journal is untouched",
        "Очищает только журнал в памяти; systemd-журнал не трогает"
    ),
    DetailDraftSaved => (
        "Writes the draft to draft.toml (edits are saved automatically too)",
        "Пишет черновик в draft.toml (правки сохраняются и автоматически)"
    ),
    DetailRevert => (
        "Drops the in-memory edits and re-reads draft.toml",
        "Отбрасывает правки в памяти и перечитывает draft.toml"
    ),

    // ── values ──────────────────────────────────────────────────────────────
    Yes => ("yes", "да"),
    No => ("no", "нет"),
    NotPinned => ("not pinned", "не задано"),
    Unknown => ("unknown", "неизвестно"),
    NoneYet => ("none yet", "пока нет"),
    ConnectedBadge => ("live device", "живая мышь"),
    OfflineBadge => ("offline preview", "офлайн-просмотр"),
    DirtyBadge => ("draft not applied", "черновик не применён"),
    MatchBadge => ("draft = mouse", "черновик = мышь"),
    DivergedBadge => ("draft ≠ mouse", "черновик ≠ мышь"),
    StateActive => ("active", "активна"),
    StateInactive => ("inactive", "не активна"),
    StateFailed => ("failed", "ошибка"),
    StateUnknown => ("unknown", "неизвестно"),

    // ── status messages ─────────────────────────────────────────────────────
    StatusReady => ("ready", "готово"),
    StatusBusy => ("working…", "работаю…"),
    StatusLoaded => ("loaded", "загружено"),
    StatusApplied => ("applied", "применено"),
    StatusBackup => ("backup written", "бэкап записан"),
    StatusRestored => ("restored", "восстановлено"),
    StatusDraftSaved => ("draft saved", "черновик сохранён"),
    StatusReverted => ("draft reverted", "черновик откатан"),
    StatusProfileSaved => ("profile saved", "пресет сохранён"),
    StatusProfileLoaded => ("profile loaded into the draft", "пресет загружен в черновик"),
    StatusProfileSelected => ("profile switched", "профиль переключён"),
    StatusLanguage => ("language saved", "язык сохранён"),
    StatusCleared => ("log cleared", "журнал очищен"),
    StatusMerger => ("service", "служба"),
    StatusOffline => (
        "offline preview — the mouse is never touched",
        "офлайн-просмотр — мышь не затрагивается"
    ),
    StatusError => ("error", "ошибка"),

    // ── hints ───────────────────────────────────────────────────────────────
    HintBrowse => (
        "↑↓ select · ←→ change · Enter activate · Tab screen · a apply · b backup · r reload · ? help · q quit",
        "↑↓ выбор · ←→ изменить · Enter действие · Tab экран · a применить · b бэкап · r перечитать · ? справка · q выход"
    ),
    HintBrowseShort => (
        "↑↓ · ←→ · Enter · Tab · a apply · b backup · r reload · ? help · q quit",
        "↑↓ · ←→ · Enter · Tab · a применить · b бэкап · r перечитать · ? справка · q выход"
    ),
    HintPrompt => ("Enter save · Esc cancel", "Enter сохранить · Esc отмена"),
    HintHelp => ("any key closes", "любая клавиша закрывает"),
    HintLog => ("↑↓ scroll · c clear", "↑↓ прокрутка · c очистить"),
    HintGui => (
        "F5 reload · Ctrl+S apply · Ctrl+Q quit",
        "F5 перечитать · Ctrl+S применить · Ctrl+Q выход"
    ),
    DetailsTitle => ("Selected", "Выбрано"),
    ActivityTitle => ("Activity", "Активность"),

    // ── help overlay ────────────────────────────────────────────────────────
    HelpTitle => ("Keys", "Клавиши"),
    HelpBody => (
        "1..8  jump to a screen\n\
         Tab / Shift+Tab  next / previous screen\n\
         ↑ ↓  select a row\n\
         ← →  change the value (100 DPI per press)\n\
         Enter / Space  activate the row\n\
         a  apply the draft to the mouse\n\
         b  backup   u  restore newest backup\n\
         s  save draft   v  revert draft\n\
         r  reload files and device\n\
         l  switch language   ?  this help\n\
         q / Esc  quit",
        "1..8  перейти на экран\n\
         Tab / Shift+Tab  следующий / предыдущий экран\n\
         ↑ ↓  выбрать строку\n\
         ← →  изменить значение (100 DPI за нажатие)\n\
         Enter / Space  выполнить действие строки\n\
         a  применить черновик к мыши\n\
         b  бэкап   u  восстановить последний бэкап\n\
         s  сохранить черновик   v  откатить черновик\n\
         r  перечитать файлы и мышь\n\
         l  сменить язык   ?  эта справка\n\
         q / Esc  выход"
    ),

    // ── profile prompt ──────────────────────────────────────────────────────
    PromptProfileTitle => ("Profile name", "Имя пресета"),
    PromptHint => ("Enter save · Esc cancel", "Enter сохранить · Esc отмена"),
    PromptEmpty => ("the name cannot be empty", "имя не может быть пустым"),

    // ── planned features ────────────────────────────────────────────────────
    PlannedButtons => (
        "Blocked until the 070a / 0703030b opcodes are captured",
        "Заблокировано, пока не сняты опкоды 070a / 0703030b"
    ),
    PlannedMacros => (
        "Needs the macro block layout (plan.md stage 3)",
        "Нужна раскладка блока макросов (plan.md этап 3)"
    ),

    // ── GUI-only chrome ─────────────────────────────────────────────────────
    MenuFile => ("File", "Файл"),
    MenuView => ("View", "Вид"),
    MenuHelp => ("Help", "Справка"),
    MenuReload => ("Reload", "Перечитать"),
    MenuApply => ("Apply to mouse", "Применить к мыши"),
    MenuBackup => ("Backup", "Бэкап"),
    MenuRestore => ("Restore newest backup", "Восстановить последний бэкап"),
    MenuSaveDraft => ("Save draft", "Сохранить черновик"),
    MenuRevertDraft => ("Revert draft", "Откатить черновик"),
    MenuQuit => ("Quit", "Выход"),
    MenuZoomIn => ("Zoom in", "Увеличить"),
    MenuZoomOut => ("Zoom out", "Уменьшить"),
    MenuZoomReset => ("Reset zoom", "Сбросить масштаб"),
    MenuAbout => ("About", "О программе"),
    AboutText => (
        "p91mouse — configurator for the A4Tech Bloody P91.\n\
         Shared core: p91-ui. Frontends: p91mouse-tui, p91mouse-gui.\n\
         Nothing is written to the mouse until Apply.",
        "p91mouse — конфигуратор A4Tech Bloody P91.\n\
         Общее ядро: p91-ui. Интерфейсы: p91mouse-tui, p91mouse-gui.\n\
         В мышь ничего не пишется до «Применить»."
    ),
    WindowTitle => ("p91mouse — Bloody P91", "p91mouse — Bloody P91"),
}

/// Text of `key` in `lang`.
pub fn tr(lang: Lang, key: Key) -> &'static str {
    key.text(lang)
}

/// "Label: value" for compact rows.
pub fn kv(lang: Lang, key: Key, value: impl std::fmt::Display) -> String {
    format!("{}: {value}", key.text(lang))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_key_has_text_in_both_languages() {
        for key in Key::ALL {
            for lang in Lang::ALL {
                let text = key.text(lang);
                assert!(!text.is_empty(), "{key:?} is empty in {lang}");
            }
        }
    }

    #[test]
    fn russian_text_actually_differs_for_most_keys() {
        // A few strings are intentionally identical (commands, product name);
        // the bulk must be translated, otherwise a missing translation hides
        // behind the English fallback.
        let same = Key::ALL
            .iter()
            .filter(|key| key.text(Lang::En) == key.text(Lang::Ru))
            .count();
        assert!(
            same * 4 < Key::ALL.len(),
            "{same} of {} keys are not translated",
            Key::ALL.len()
        );
    }

    #[test]
    fn language_codes_round_trip() {
        for lang in Lang::ALL {
            assert_eq!(Lang::from_code(lang.code()), Some(lang));
            assert_eq!(Lang::from_code(&lang.code().to_uppercase()), Some(lang));
        }
        assert_eq!(Lang::from_code("de"), None);
        assert_eq!(Lang::En.toggle(), Lang::Ru);
        assert_eq!(Lang::Ru.toggle(), Lang::En);
    }
}
