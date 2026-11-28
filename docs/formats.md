# Форматы файлов

Всё лежит в `~/.config/p91mouse` (`P91_CONFIG_DIR`, `XDG_CONFIG_HOME`,
`%APPDATA%` на Windows). Файлы текстовые, диффабельные.

## `draft.toml` — черновик

Единственное место, где хранится «что пользователь накрутил».
В мышь ничего не уходит, пока не выполнен `p91mouse apply`.

```toml
schema = 1
device = "B97B588E"     # появляется после первого успешного apply
dirty = true            # есть неприменённые изменения

[state]
brightness = 2
active_profile = 0

[state.sensitivity]
dpi = 1600
mode = 0
axis_a = 64             # неизвестное слово page00[20..22], сохраняется как есть
axis_b = 64
```

`brightness` в `[state]` необязателен: пока его нет, `apply` не отправляет
`0711` и не трогает подсветку. Поле появляется после `p91mouse rgb 0..=3`.

## `profiles/<name>.toml` — пресет

```toml
schema = 1
name = "gaming"
mouse_id = "B97B588E"
brightness = 2
profile = 0

[sensitivity]
dpi = 3200
mode = 0
axis_a = 64
axis_b = 64
```

`profile export <name> <file>` и `profile import <file>` работают с тем же
форматом, так что пресеты переносимы между машинами и хранятся в git.

`restore` без аргумента берёт самый свежий файл из `backups/` (имена сортируются
по времени) — полный путь нужен только для чужого дампа. Ошибка чтения всегда
называет файл: на первом Linux-прогоне `restore p91-….json` (файл лежал на
Windows-машине) ответил просто `io: No such file or directory`.

## `backups/p91-<MouseID>-<YYYY-MM-DD_HHMM>.json` — бэкап

```json
{
  "schema": 1,
  "created": "2026-11-27T09:52:00Z",
  "unix_seconds": 1795773120,
  "mouse_id": "B97B588E",
  "poll_rate_hz": 1000,
  "sensitivity_block": 36,
  "profile_block": 38,
  "brightness": 2,
  "magic_sensitivity": "c195711f",
  "magic_profile": "f1b5cff1",
  "state": {
    "sensitivity": { "dpi": 400, "mode": 0, "axis_a": 64, "axis_b": 64 },
    "brightness": 2,
    "active_profile": 0
  }
}
```

Поле `pages` появляется, когда есть полный дамп страниц:

```json
"pages": [
  { "page": 0,  "data": "ffffffffc195711f0400..." },
  { "page": 16, "data": "40002e00660066007300..." }
]
```

`restore` ведёт себя так: есть `pages` → пишет байт в байт через
`Transaction::write_pages`; нет → заново применяет `state` (тоже транзакцией с
verify).

## `config.toml` — настройки интерфейса

Пишут TUI и GUI, CLI его не читает.

```toml
lang = "ru"          # en | ru
screen = "profiles"  # последняя вкладка
zoom = 1.1           # масштаб GUI, 0.6..=2.5
```

Файла может не быть: тогда язык берётся из `$LC_ALL`/`$LANG`, экран — `device`,
зум — 100 %. Битый файл или незнакомое значение дают те же умолчания; файл не
перезаписывается, пока пользователь ничего не изменит.

## Правила совместимости

- `schema` увеличивается при несовместимом изменении; читатель обязан
  предупреждать, а не молча интерпретировать.
- Неизвестные поля игнорируются (serde по умолчанию), отсутствующие —
  заполняются значениями по умолчанию (`#[serde(default)]`).
- Значения проверяются на диапазоны при загрузке: DPI кратен 100 и лежит в
  `100..=8000`, яркость `0..=3`, профиль `0..=1`.
