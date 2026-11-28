# Архитектура

Слои идут строго в одну сторону: UI не знает про байты, протокол не знает про
файлы.

```
p91mouse (CLI) ────────────────────→ p91-app → p91-device → p91-protocol
p91mouse-tui ─┐                      ▲  сценарии   состояние   байты/транспорт
              ├→ p91-ui ─────────────┘
p91mouse-gui ─┘   экраны/действия
```

`p91-ui` — единственное место, где для TUI и GUI описано, *что* видно и *что*
происходит по действию; фронтенды только рисуют и переводят клавиши/клики в
`Action`. CLI, как и раньше, вызывает `p91-app` напрямую.

## `p91-protocol` — кодек

| Модуль | Ответственность |
|---|---|
| `consts` | все магические числа: опкоды, смещения, константы |
| `frame` | 64-байтовый кадр, hex-кодек, `opcode()`, `payload()` |
| `checksum` | A/B-сумма страницы (`37814 + Σword`, `2560 + Σ i·word`) и инкрементальная форма |
| `page` | типизированная `Page00`, статические страницы `10/20/30`, `PageSet` |
| `dpi` | DPI ↔ однобайтовый код: таблица из дампов + формула для остального |
| `commands` | сборщики всех пакетов (`0705`, `070d`, `0711`, `070c`, `0720`, `072f`, `0713`) |
| `transaction` | чистое описание Apply: список шагов + ожидаемый magic |
| `transport` | трейт `Transport`, декоратор `Recorder` для дампа обмена |
| `hid` | `hidapi`: `hidraw` на Linux, `windows-native` на Windows |
| `mock` | `MockTransport` — устройство в памяти для тестов |

Правило: **никаких чисел вне `consts`**. `#![warn(missing_docs)]` включён.

## `p91-device` — модель и транзакции

Публичное API (то, что просило ТЗ пунктом 1):

```rust
pub struct Mouse<T: Transport> { /* transport + passport */ }

impl<T: Transport> Mouse<T> {
    pub fn attach(transport: T) -> Result<Self, DeviceError>;   // 0705
    pub fn passport(&self) -> &Passport;
    pub fn read_brightness(&mut self) -> Result<u8, DeviceError>;      // 0703 06 05
    pub fn set_brightness(&mut self, level: u8) -> Result<(), DeviceError>; // 0711
    pub fn select_profile(&mut self, index: u8) -> Result<(), DeviceError>; // 070c
    pub fn read_magic(&mut self, block: u8) -> Result<[u8; 4], DeviceError>; // 072f 00
    pub fn set_live_dpi(&mut self, state: &MouseState) -> Result<(), DeviceError>; // 070d
    pub fn apply(&mut self, state: &MouseState, opts: &ApplyOptions)
        -> Result<ApplyOutcome, DeviceError>;
    pub fn write_pages(&mut self, pages: [(u8, [u8; 56]); 8]) -> Result<(), DeviceError>;
    pub fn exchange(&mut self, frame: Frame) -> Result<Option<Frame>, DeviceError>;
}
```

Типы состояния (`state.rs`) валидируются при разборе, а не при отправке:

```rust
pub struct Sensitivity { pub dpi: u16, pub mode: u8, pub axis_a: u16, pub axis_b: u16 }
pub struct MouseState  { pub sensitivity: Sensitivity, pub brightness: Option<u8>, pub active_profile: u8 }
```

`brightness: None` — «пользователь яркость не трогал»: `apply` её не пишет и
оставляет значение из мыши (иначе дефолтный `0` гасил подсветку на свежей
установке — так и случилось на первом Linux-прогоне). `rgb 0..=3` пинит
уровень в черновике (`Some(level)`), `restore` возвращает уровень из бэкапа.

Порядок записи яркости — часть контракта `p91_app::apply`: `0711` уходит
**последним**, уже после commit/калибровки. Иначе commit зажигает подсветку из
профиля (сохранённый уровень при этом остаётся `0`), и получается «применено:
dpi=800 magic=… verified=true», а мышь светится. Сразу после транзакции мышь
занята записью flash, поэтому `0711` повторяется с паузой 50 мс (до 8 попыток) и
проверяется чтением: расхождение — ошибка, а не «verified=true». `ApplyReport`
несёт `brightness`, и CLI/TUI/GUI печатают его рядом с magic.

`ApplyOptions` разделяет два действия из ТЗ: `persist: false` = **Apply now**
(один `070d`, память не трогаем), `persist: true` = **Save to mouse** (полная
транзакция + verify).

## `p91-app` — сценарии и файлы

- `Paths` — `~/.config/p91mouse` (`P91_CONFIG_DIR`, `XDG_CONFIG_HOME`, `APPDATA`);
  `newest_backup()` — самый свежий файл из `backups/` (имя содержит штамп,
  поэтому достаточно сортировки по имени).
- `Draft` — накопленные изменения (`draft.toml`), флаг `dirty`.
- `Profile` — пресеты (`profiles/<name>.toml`), экспорт/импорт = те же файлы.
- `Backup` — JSON-дамп читаемого состояния (+ `pages`, когда он есть).
- `reports` — структуры для `--json`: `InfoReport`, `TransactionReport`,
  `ApplyReport`, `DeviceReport`.
- Функции: `info`, `apply`, `snapshot`, `restore`.

## `p91-ui` — общее ядро интерфейсов

| Модуль | Ответственность |
|---|---|
| `model` | `Screen`, `RowId`, `Row`/`RowKind` (Info, Number, Choice, Toggle, Action), `ProfileSummary`, `MergerStatus` |
| `state` | `App` (черновик, карточка, журнал, prompt, help), `Action` и `dispatch`: правки, границы, apply/backup/restore, пресеты, сверка magic |
| `state::rows` | построение строк всех экранов; новый экран или поле — локальная правка здесь |
| `state::tests` | сценарии через `OfflineBackend`: правки, границы, ошибки, пресеты |
| `backend` | трейт `Backend` (HID, файлы, `systemctl --user`), `LiveBackend` и `OfflineBackend` для тестов, `--snapshot` и GUI-превью |
| `i18n` | `Lang` (en/ru) и таблица `Key` — единственный источник строк |
| `prefs` | `config.toml`: язык, последний экран, масштаб |

Правила масштабирования:

- новое поле = новый `RowId` + строка в `rows()`; оба фронтенда рисуют
  `RowKind`, поэтому виджет появляется сам;
- новое действие = вариант `Action` + ветка в `dispatch`; клавиша и кнопка —
  единственное, что добавляет фронтенд;
- экран, который протокол ещё не позволяет, показывается честной заглушкой
  (`Buttons`, `Macros`), а не исчезает из интерфейса;
- `OfflineBackend` даёт детерминированные ответы, поэтому тесты и `--snapshot`
  не требуют мыши.

## `p91mouse` (бинарь) — CLI и input-фикс

Бинарь — тонкий слой над библиотеками плюс всё, что зависит от ОС:

| Модуль | Ответственность |
|---|---|
| `args.rs` | clap: глобальные ключи (`--json`, `--device`, `--config-dir`, `-v/-q`) и подкоманды |
| `handlers.rs` | команды протокола (`list`, `info`, `apply`, …), `udev` с правилом из четырёх строк (hidraw, input-ноды мыши, `/dev/uinput`, виртуальный указатель по имени) |
| `input/mod.rs` | поиск нод мыши по sysfs (`09da:3110`), `CapMask`, `MergePlan`, генераторы конфига/юнитов evsieve и `native`, `flock`, `--dry-run --json` |
| `input/linux.rs` | evdev/uinput: номера `ioctl`, `VirtualPointer`, `EVIOCGRAB` + проверка личности ноды, `poll`-цикл, SIGINT/SIGTERM |

Два способа убрать «два курсора», общий код один:

```
sysfs (/sys/class/input/eventN/device/capabilities/rel) → EventNodes
        │  только ноды с REL_X и REL_Y (kbd/медиа/vendor — в skipped)
        ▼
    MergePlan (auto: у каждого кода ровно один владелец; merge: как evsieve)
        ├── evsieve: текст конфига + юнит p91mouse-evsieve
        └── native:  /dev/uinput ← VirtualPointer ← poll(2) по захваченным нодам
```

Ключевые инварианты:

- `auto` — владелец кода определяется по caps ноды: primary (`BTN_LEFT`)
  забирает всё, что умеет, остальные добирают только пропущенное. Поэтому
  дублирующее движение не проходит дважды, а кнопки не «дважды кликают».
- `EVIOCGRAB` только после `EVIOCGID` + `EVIOCGBIT(EV_REL)`: если номер
  `eventN` успел переиспользоваться другим устройством, мерджер пересканирует,
  а не захватит тачпад.
- Кадры закрываются `SYN_REPORT` только у источников, которые реально внесли
  событие (`forwarded`), иначе пустой кадр вторичной ноды разрезал бы движение.
- Возможности `uinput` фиксируются при `UI_DEV_SETUP`; `caps_covered()`
  сравнивает их с новой нодой после replug и просит перезапуск, если оси
  изменились.
- `flock` на `input-merge.lock` + проверка одноимённого виртуального устройства:
  два мерджера не запустятся, потому что два мерджера — это снова два курсора.

## `p91mouse-tui` и `p91mouse-gui` — фронтенды

| Крейт | Что добавляет |
|---|---|
| `p91-tui` | ratatui/crossterm: вкладки, список строк, панель «выбрано + журнал», help/prompt, `--snapshot` через `TestBackend` |
| `p91-gui` | eframe/egui: тулбар, вкладки, виджеты строк (`DragValue`, `ComboBox`, кнопки), зум 60–250 %, окна About/help/prompt |

Оба бинаря вызывают `Backend` синхронно (транзакция — десятки миллисекунд):
TUI перед долгим действием рисует статус «работаю…», GUI блокируется на время
операции. Перенос в worker-поток — локальное изменение фронтенда, трейт для
этого уже отделён от состояния.

## Как добавить новое

1. Снять дамп (`frida`), выписать пакет в `docs/protocol.md`.
2. Добавить смещения/опкод в `p91-protocol/src/consts.rs`.
3. Собрать билдер в `commands.rs`, добавить в `transaction.rs`, если это часть
   транзакции.
4. Положить кадр из дампа в `crates/p91-protocol/tests/fixtures/` и сравнить
   его с кодеком в `golden_captures.rs`.
5. Типизировать в `state.rs`, добавить метод в `Mouse<T>`.
6. Пробросить в `p91-app` (отчёт) и в CLI.
7. Для интерфейса: `RowId` + строка в `App::rows()` + при необходимости ветка
   `Action`/`dispatch` в `p91-ui`; TUI и GUI подхватят это без изменений.

Так гарантируется, что ни один байт не попадает в код без доказательства.
