# Проверка на Linux: 6 команд

Мышь (A4Tech Bloody P91, `09DA:3110`) воткнуть в Linux-машину напрямую, Bloody
WorkShop не нужен. Перед прогоном ничего настраивать не требуется — скрипт сам
снимает backup до первой записи и возвращает DPI/яркость назад.

## Пункт → команда

```bash
# 0. распаковать присланный архив (если нет unzip: bsdtar -xf p91mouse-linux-test.zip)
unzip p91mouse-linux-test.zip && cd p91mouse

# 1. тулчейн (Arch; Debian/Ubuntu: sudo apt install build-essential usbutils)
sudo pacman -S --needed rustup base-devel usbutils && rustup default stable

# 2. сборка + 92 теста (мышь не участвует)
cargo test && cargo build --release

# 3. доступ к hidraw/input/uinput без root (один раз, затем переподключить мышь)
sudo ./target/release/p91mouse udev --install
sudo udevadm control --reload-rules && sudo udevadm trigger
# → переподключить мышь и дождаться, пока она появится; только потом проверять ACL:
getfacl -p /dev/input/event6 | grep 'user:'     # ожидаем user:<вы>:rw-

# 4. весь чек-лист одним запуском (пишет linux-check.log)
bash packaging/linux-check.sh

# 5. фикс «двух курсоров»: встроенный мерджер, внешние программы не нужны
p91mouse fix-input --native --dry-run          # план: grab/skipped, mode auto
p91mouse fix-input --native --wait             # живой запуск, Ctrl-C останавливает
systemctl --user disable --now p91mouse-evsieve # если evsieve-юнит стоял: два мерджера удвоят движение
p91mouse fix-input --native --install          # юнит p91mouse-input (+ автозапуск)
systemctl --user daemon-reload && systemctl --user enable --now p91mouse-input

# 5b. (опционально) вариант через внешний evsieve
cargo install evsieve                           # или пакет дистрибутива
p91mouse fix-input --install                    # найдёт evsieve сам (PATH, ~/.cargo/bin)
systemctl --user daemon-reload && systemctl --user enable --now p91mouse-evsieve

# 5c. интерфейсы (мышь не нужна, окно — Wayland/X11 + OpenGL)
p91mouse-tui --offline                          # TUI на встроенном примере
p91mouse-tui --snapshot --lang ru --width 100 --height 24   # кадр в stdout
p91mouse-gui --offline                          # окно на встроенном примере
```

Если лень ставить правило — можно `sudo bash packaging/linux-check.sh`
(тогда шаги 2–3 тоже пройдут под root).

## Что скрипт делает по шагам

| # | Шаг | Ожидаемый результат |
|---|---|---|
| 0 | `uname`, `lsusb -d 09da:3110`, `ls /dev/hidraw*` | устройство видно |
| 1 | `cargo test` | `91 passed` |
| 2 | `cargo build --release` | без ошибок |
| 3 | `p91mouse udev` | правило печатается |
| 4 | `p91mouse list` | vendor-строка с `*` — `MI_02 & COL05` |
| 5 | `p91mouse info` | Mouse ID `B97B588E`, 1000 Hz, magic `cb95c11f` / `056564f8` |
| 6 | `p91mouse backup` + `restore --dry-run` | файл в `~/.config/p91mouse/backups/`; `restore` без аргумента находит его сам |
| 7 | `dpi 1600` + `apply --dry-run` | `0 отправлено`, `brightness left as is` |
| 8 | `apply` | `verified=true`, magic `dd955120`, **яркость не изменилась** |
| 9 | `apply` ещё раз | `already-applied`, ноль пакетов |
| 10 | возврат DPI + `apply` | `verified=true`, magic снова `cb95c11f` |
| 11 | `rgb --read` | уровень яркости (на Windows было `2`) |
| 12 | `p91mouse -vv info` | трассировка кадров (на Linux — 64 байта, `07` + 63) |
| 13 | `p91mouse fix-input` (evsieve) | `--input … grab=1` только для нод с `REL_X\|REL_Y`; под `# Grabbing N motion node(s):` — их пути и `eventN`, kbd-ноды — комментарием с причиной; `--install` при повторном запуске советует `restart`, а не `enable --now` |
| 14 | `evsieve` в `PATH` + установленный конфиг + `systemctl --user is-active` | `evsieve: /usr/bin/evsieve`; конфиг с ожидаемыми `--input`; юнит `active` |
| 15 | `p91mouse fix-input --native --dry-run` | `native merge plan (auto): 2 source(s), virtual device "Bloody P91 (p91mouse)"`, две строки `grab:` (вторая — `duplicate motion, not forwarded`, путь либо `by-id/…-event-if02`, либо `/dev/input/eventN` с пометкой `no stable alias` — зависит от переподключения), три `skipped:` с причиной (`no REL axes`, `rel=0x1040 without REL_X\|REL_Y`), `virtual: rel=0x903 …`, `uinput: ready`; `--json` — тот же план в машинном виде (в `linux-check.sh` это печатается внутри шага 13) |
| 16 | `--native --wait` / юнит `p91mouse-input` | второй курсор исчез, кнопки/колесо работают, `systemctl --user is-active p91mouse-input` = `active`, `p91mouse-evsieve` = `disabled` (иначе два мерджера), в журнале `native merge plan (auto): 2 source(s)` и строки `grab:`, после replug — `mouse disconnected; waiting for it to come back`, затем новый план без `restart`; виртуальный `eventN` (имя `Bloody P91 (p91mouse)`) читается пользователем (`getfacl` — `user:<вы>:rw-`) |
| 17 | `p91mouse-tui --snapshot` / `p91mouse-gui --offline` | TUI-кадр с вкладками и карточкой (русский — с `Устройство`); окно GUI открывается, вкладки переключаются, язык и зум меняются, `Apply` пишет в мышь (в `--offline` — только в пример) |

## Результат первого прогона (Linux 7.3.6, CachyOS, 2026-11-27)

Все 16 шагов зелёные: `info` совпал с эталоном Windows (`B97B588E`, 1000 Hz,
`cb95c11f` / `056564f8`), `apply` 1600 DPI → `verified=true`, повторный `apply` →
`already-applied`, возврат 800 DPI → magic снова `cb95c11f`.

Выяснилось и починено по его итогам:

- **hidraw отдаёт 64 байта** (`07` + 63) — ровно тот формат, что ждёт
  `frame_from_read`; правки протокола не нужны (шаг 12 это и показывает);
- **`apply` гасил подсветку**: свежий черновик нёс дефолтный `0`, и `apply`
  отправлял `0711`. Теперь `brightness` — `Option`: пока уровень не задан
  через `rgb N`, `0711` не уходит. Если подсветка уже погасла — `p91mouse rgb 2
  --now` (или `p91mouse restore <backup>.json`, он возвращает и уровень);
- **`firmware: unknown`**: `bcdDevice` искался по неразрешённому симлинку
  `/sys/class/hidraw/hidrawN/device` — добавлен `canonicalize`;
- **`fix-input` не находил узлов**: имена в `/dev/input/by-id` не содержат ни
  `bloody`, ни `09da_3110` (product string у мыши — «USB Device»), поиск переведён
  на sysfs по `idVendor`/`idProduct`.

## Результат второго прогона (2026-11-27, после фиксов)

Присланный вывод подтвердил три фикса и вскрыл ещё три вещи:

- **`firmware` больше не `unknown`** — печатается `0.18`, то есть сырое
  `bcdDevice = 0x0012`, разобранное как обычное число. Это BCD-поле, «0.18» —
  арифметика, а не версия прошивки, поэтому теперь выводится как есть: `0x0012`;
- **`rgb N --now` меняет яркость** (`2`, `3`, `0` — все три отработали), но после
  `--now` команда всё равно писала «pending: `apply` sends 0711». Теперь она
  говорит, что `apply` запишет `0711` после транзакции (см. восьмую проверку:
  «только при расхождении» оказалось неверным);
- **`fix-input` нашёл пять нод**, включая `…-event-kbd`: клавиатурные интерфейсы
  составного устройства принадлежат тому же `09da:3110`. Граббить их нельзя —
  клавиши пропали бы. Теперь берутся только ноды с относительными осями
  (`/sys/class/input/eventN/device/capabilities/rel` ≠ 0), остальные перечислены
  в конфиге комментарием;
- **`restore p91-B97B588E-2026-11-27_0812.json` → `io: No such file or directory`**:
  файл лежал на Windows-машине. `restore` без аргумента берёт самый свежий дамп
  из `~/.config/p91mouse/backups/`, а ошибка чтения теперь называет путь.

Установленный ранее `~/.config/evsieve/p91mouse.conf` надо перегенерировать
(`p91mouse fix-input --install`), иначе он всё ещё грабит kbd-ноды.

## Результат третьего прогона (2026-11-27 12:09, после фиксов)

Присланный вывод (и дамп `p91-B97B588E-2026-11-27_0905.json`) подтвердил:

- **`restore` без аргумента работает**: `restoring /home/mihailx/.config/p91mouse/
  backups/p91-B97B588E-2026-11-27_0905.json`, `applied: dpi=800 magic=cb95c11f` —
  путь руками вводить больше не нужно. Яркость дампа тоже вернулась, но в отчёте
  она не была видна, теперь печатается: `brightness=0` (и в `restore --dry-run`:
  `8 pages, expected magic cb95c11f, brightness 0`);
- **`fix-input --install` записал конфиг и юнит** и сообщил «grabbed 3 pointer
  node(s); 2 keyboard node(s) … left alone». Принимать счётчики на веру больше не
  нужно: и в конфиге, и в выводе перечислены путь, `eventN` и REL-битмаска каждой
  ноды (строки `grab:` / `skipped:`), поэтому видно, какие именно три ноды
  захвачены;
- **kbd-ноды в конфиг не попадают** — берутся только ноды с `REL_X|REL_Y`
  (`capabilities/rel`; нода только с `REL_WHEEL` тоже не считается курсором),
  остальные — комментарием с причиной;
- **`p91mouse info` печатает `firmware : 0x0012`**, то есть сырое `bcdDevice`
  вместо прежнего `0.18`.

Осталось на машине: `systemctl --user daemon-reload && systemctl --user enable
--now p91mouse-evsieve` (после `--install` сервис ещё не включён).

Проверка на этой машине (12:29) дала `firmware : 0x0012` и валидный дамп
`p91-B97B588E-2026-11-27_0929.json` (`8 pages, expected magic cb95c11f`), но
`fix-input` там ещё **старой** сборки: в его выводе нет ни `rel=0x…`, ни строк
`grab:` / `skipped:`, а «pointer»-ноды — `…-if01-event-mouse`,
`…-if02-event-kbd` и голый `/dev/input/event8`.

Из этого вывода видно две вещи, которые уже учтены в новой сборке:

1. **`…-if02-event-kbd` — не курсор.** Имя клавиатурное, значит и старая
   эвристика «любой ненулевой REL-бит» ловила его зря; теперь нужен `REL_X|REL_Y`.
   Какой там бит на самом деле, покажет `rel=0x…` в новой сборке;
2. **`/dev/input/event8` — нестабильный путь.** У этой ноды нет ссылки в
   `/dev/input/by-id` (поэтому в конфиг попал номер ядра), а `eventN` меняется
   после каждого переподключения — evsieve после ребута мог бы схватить чужое
   устройство. Теперь при отсутствии `by-id` берётся ссылка из
   `/dev/input/by-path` (она строится из USB-порта и переживает переподключение),
   а если нет и её — в сводке печатается `no stable alias`.

После установки новой сборки `--install` сам скажет `restart` (старый юнит уже
запущен, а `enable --now` его не перезапускает).

## Результат четвёртой проверки (2026-11-27 12:38, evsieve не установлен)

`journalctl` третьего прогона показал главное:

```
p91mouse-evsieve.service: Failed at step EXEC spawning /usr/bin/evsieve:
  No such file or directory      →  status=203/EXEC, 5 попыток, start-limit-hit
```

То есть юнит был установлен, но запускать было нечего: **evsieve на машине нет**,
а `ExecStart` был жёстко прописан как `/usr/bin/evsieve` (даже `cargo install
evsieve`, который кладёт бинарь в `~/.cargo/bin`, не спас бы — в `PATH`
пользовательского менеджера systemd этого каталога нет). Исправлено:

- `fix-input --install` ищет `evsieve` в `PATH`, затем в `~/.cargo/bin`, и пишет
  в юнит **найденный абсолютный путь** (`wrote …/p91mouse-evsieve.service
  (evsieve: /home/…/.cargo/bin/evsieve)`);
- если evsieve не найден — конфиг пишется, а юнит **не** пишется, и в выводе
  прямо сказано «the unit would fail with 203/EXEC» (раньше получался
  перезапускающийся сервис-зомби, который выглядел как «p91mouse сломал мышь»);
- `Restart=always` → `Restart=on-failure` (evsieve, упавший сразу, больше не
  крутится по кругу), `RestartSec=2`;
- обычный `fix-input` теперь печатает либо `found evsieve: <путь>`, либо
  `evsieve is not installed — cargo install evsieve …`;
- шаг 14 в `linux-check.sh` проверяет это до запуска сервиса и печатает
  содержимое установленного конфига (`--input` + комментарии с нодами).

`cargo build --release` в этом же выводе прошёл за 0.04 с — то есть собирать было
нечего: `p91mouse` в `PATH` остался старой сборки (сборка в каталоге не обновляет
установленную копию). После распаковки нового архива нужно переустановить бинарь
тем же способом, каким он ставился (`sudo install -m755 target/release/p91mouse
/usr/local/bin/p91mouse`, `cargo install --path crates/p91mouse` или `makepkg -si`
по `packaging/PKGBUILD`), и только потом запускать `fix-input`.

Заодно нашлось в самом архиве: `packaging/PKGBUILD` уходил в zip с CRLF (у файла
нет расширения, и фильтр «текстовых» файлов его пропускал) — `makepkg` на таком
файле падает. `make-linux-archive.py` теперь чистит CRLF и у файлов без
расширения; проверка архива: 47 файлов, `\r` — 0.


## Результат шестой проверки (2026-11-27 14:05, нативный мерджер на живой мыши)

Прогон №6 из `plan.md` — первый на встроенном мерджере (`--native`), без evsieve.
Подтвердилось всё, что ожидалось:

```
native merge plan (auto): 2 source(s), virtual device "Bloody P91 (p91mouse)"
  grab:    …-if01-event-mouse  (event6, rel=0x903, primary)
  grab:    …-event-if02        (event8, rel=0x3, [no stable alias,] duplicate motion, not forwarded)
  skipped: …-event-kbd (event5, no REL axes)
  skipped: …-if02-event-kbd (event7, rel=0x1040 without REL_X/REL_Y)
  skipped: /dev/input/event9 (event9, no REL axes)
  virtual: rel=0x903 key=0xff0000 0 0 0 0 msc=0x10
Ctrl-C to stop: the mouse is grabbed only while this runs
```

- процесс держит ровно `event6`, `event8`, `/dev/uinput` и lock-файл; hidraw не
  тронут (`p91mouse info` при работающем мерджере отвечает);
- второй экземпляр: `error: another \`p91mouse fix-input --native\` is already
  running (…/input-merge.lock is locked by another instance)` — код 1;
- `p91mouse-input.service`: `active (running)`, `NRestarts=0`;
- виртуальное устройство: `input46` = `Bloody P91 (p91mouse)`, `rel=903`,
  `key=ff0000 0 0 0 0` — совпадает с планом;
- replug на ходу: `mouse disconnected; waiting for it to come back`, затем
  `waiting for the P91 (09da:3110) to appear — Ctrl-C to stop`; после возврата
  мыши захват восстанавливается сам, без `restart` (план при возобновлении
  теперь печатается — раньше он пересобирался молча).

Что нашлось и починено по итогам прогона:

1. **ACL появляется только после переподключения.** `udevadm trigger` обновляет
   существующие ноды, но мышь пересоздаёт их при replug. `getfacl`, выполненный
   сразу после `trigger`, показывает только `user::rw-`, и `--native` в этот
   момент падает с `Permission denied`; после replug — `user:mihailx:rw-` на
   `event6` и запуск проходит. Инструкция (шаг 3) теперь явно требует replug
   перед проверкой ACL.
2. **Виртуальный указатель был недоступен пользователю.** У него нет USB-родителя,
   поэтому `ATTRS{idVendor}` его не ловит, и `/dev/input/eventN` мерджера
   оставался `root:input 0660` без ACL. В правило добавлена четвёртая строка
   `SUBSYSTEM=="input", ATTRS{name}=="Bloody P91 (p91mouse)", TAG+="uaccess"`
   (имя то же, что уходит в `UI_DEV_SETUP`); после переустановки правила ACL
   появился. `linux-check.sh` предупреждает, если установлено старое правило.
3. **`p91mouse-evsieve` был `enabled`** (и `failed`), хотя evsieve не установлен:
   при следующем входе он бы снова полез за теми же нодами. В шаг 5 добавлено
   `systemctl --user disable --now p91mouse-evsieve`.
4. **Алиас `…-event-if02` действительно плавает.** В 13:49 он был у `event8`, в
   14:04 — уже у `event9` (который skipped как «no REL axes»), а `event8`
   печатался как `/dev/input/event8 (no stable alias, duplicate motion, not
   forwarded)`. План остаётся верным: ноды выбираются по `REL_X|REL_Y`, а перед
   `EVIOCGRAB` личность проверяется по USB-идентификаторам.

## Результат седьмой проверки (2026-11-27, TUI и GUI)

Интерфейсы проверены на этой же машине (KDE Wayland; мышь не затрагивалась):

- `cargo test --workspace` — **91 зелёный** (88 unit/integration + 3 doc),
  `cargo clippy --workspace --all-targets -- -D warnings` — чисто,
  `cargo fmt --all --check` — чисто;
- `p91mouse-tui --snapshot --lang en|ru` рисует вкладки, карточку устройства,
  строки DPI/яркости и панель «выбрано + журнал»; кадр 40×12 не падает;
  мышь не нужна — используется `OfflineBackend` (в шапке `offline preview`);
- `p91mouse-gui --offline` открывает окно на Wayland (`eframe 0.31`, glow):
  тулбар в две строки, вкладки, `DragValue`/`ComboBox`, бейджи
  «offline preview» и «draft = mouse», футер со статусом; масштаб 60–250 %,
  RU/EN в combo, `F5` — перечитать, `Ctrl+S` — применить, `Ctrl+Q` — выход;
- `p91mouse-gui` без `--offline` (на старте только читает) показал реальные
  `B97B588E`, прошивку `0x0012`, 1000 Hz, magic `cb95c11f` / `056564f8`,
  яркость 2 и бейдж «живая мышь»; в мышь при этом ничего не писалось;
- `p91mouse-gui --help/--version` работают без дисплея; в `--offline` кнопка
  Apply меняет только встроенный пример и пишет результат в журнал;
- `linux-check.sh` получил шаг 15: TUI-кадр (включая русский) и `--version` GUI,
  так что интерфейсы проверяются тем же прогоном, что и протокол.

Что учесть: GUI требует OpenGL (Mesa/llvmpipe подходит) и Wayland/X11;
операции с мышью синхронные (десятки миллисекунд), поэтому окно на момент
`Apply` коротко замирает — вынос в worker-поток описан в `docs/architecture.md`.

## Результат восьмой проверки (2026-11-27, яркость 0 после `apply`)

Симптом с живой мыши: в подсветке выбран `0`, нажато «применить» — отчёт
`applied: dpi=800 magic=cc95c61f verified=true`, а мышь светится.

Разбор по шагам (`p91mouse rgb --read`, `rgb N --now`, `apply`, `rgb --read`):

1. `rgb 0 --now` действительно выключает подсветку, чтение отдаёт `0` — сам
   `0711` и чтение `0703 06 05` верны;
2. полная транзакция `apply` после этого включает подсветку, причём сохранённый
   уровень в памяти остаётся `0`: commit/калибровка (`072f 01`, `0713`) зажигает
   LED из профиля и **не** трогает поле яркости;
3. старый код писал `0711` **до** транзакции и пропускал запись, если чтение уже
   совпадало, — при уровне `0` это ровно «применено, а мышь светится»;
4. первый `0711` сразу после транзакции теряется: мышь ещё пишет flash, чтение
   возвращает прежний уровень (`brightness 0 did not stick: the mouse reads back 2`).

Что изменено:

- `p91_app::apply` (и `restore`) пишут яркость **последним** шагом, после
  commit/калибровки, всегда — без «пропустить, если совпало»;
- запись повторяется до 8 раз с паузой 50 мс, пока чтение не подтвердит уровень;
  если не подтвердила — это ошибка, а не `verified=true`;
- `ApplyReport` получил поле `brightness`, поэтому CLI/TUI/GUI печатают
  `applied: dpi=800 magic=cb95c11f verified=true brightness=0`;
- UI-бэкенд больше не пишет `0711` сам — порядок живёт в одном месте;
- новый тест `brightness_is_written_after_the_page_transaction` проверяет, что
  `0711` в журнале идёт после `072f`/`0720`/`0713`, и что чтение вернуло `0`;
- тест `apply_status_reports_the_brightness_that_was_written` держит уровень в
  строке статуса UI (`… verified=true brightness=0`), чтобы «применено» снова не
  стало синонимом «неизвестно, что с подсветкой».

Проверено на живой мыши: `rgb 2 --now` → `rgb 0` → `apply --force-resend` →
`applied: dpi=800 magic=cb95c11f verified=true brightness=0` за 46 мс,
`rgb --read` → `brightness=0`, подсветка выключена. `cargo test --workspace` —
**92 зелёных** (85 общих + 7 тестов `input/linux.rs`, они компилируются только под
Linux), `cargo clippy --workspace --all-targets -- -D warnings` и
`cargo fmt --all --check` — чисто.

## Что прислать назад

1. `linux-check.log` (целиком);
2. `~/.config/p91mouse/backups/*.json`;
3. вывод `lsusb -d 09da:3110`.

## Если что-то упало

| В логе | Причина / что делать |
|---|---|
| `permission denied`, `cannot open` | шаг 3 не выполнен: правило udev не стоит или мышь не переподключена |
| `get_feature_report returned N bytes` | **отличная находка** — на Linux другой формат ответа: прислать лог как есть |
| `get_feature_report: ...` / нули на всех 4 попытках | устройство не отвечает: переподключить мышь, повторить шаг 4 |
| `passport ... empty` / `initialised: NO` | мышь не инициализирована: воткнуть в Windows, запустить Bloody WorkShop один раз, вернуться |
| `cargo: command not found` | шаг 1 не выполнен |
| `error: linker not found` / `cc not found` | не установлен C-компилятор из шага 1 |
| `apply` падает на `--dry-run` | это баг без участия мыши: прислать лог |
| `apply` печатает `brightness=N` | в черновике зафиксирован уровень (`rgb N`), и он записан последним пакетом. Если это не нужно — `profile reset` и снова `apply` (подсветка останется как есть) |
| `brightness N did not stick: the mouse reads back M` | мышь не приняла `0711` за 8 попыток по 50 мс: переподключить мышь; сохранённый уровень при этом остался `M` |
| подсветка погасла после `apply` | версия до фикса: `p91mouse rgb 2 --now` или `p91mouse restore` (без аргумента — самый свежий дамп) |
| `restore` пишет `cannot read the backup …` | файла нет по этому пути: `p91mouse restore` без аргумента возьмёт `~/.config/p91mouse/backups/*.json` |
| `fix-input` печатает `# No event node of USB 09da:3110 reports motion` | мышь не найдена по `09da:3110`: переподключить и повторить; узлы ищутся через sysfs, имена не при чём |
| в конфиге `fix-input` есть строка `--input …-event-kbd` | так быть не должно (захват клавиш): прислать `p91mouse fix-input` целиком — в `--input` попадают только ноды с `REL_X\|REL_Y` |
| после `fix-input --install` курсор дёргается как раньше | конфиг перезаписан, но сервис работает со старым: `systemctl --user daemon-reload && systemctl --user restart p91mouse-evsieve` (`enable --now` уже запущенный юнит не перезапускает) |
| `status=203/EXEC`, `Failed at step EXEC spawning /usr/bin/evsieve` | evsieve не установлен: `cargo install evsieve` (или пакет дистрибутива), затем `p91mouse fix-input --install` — он найдёт путь и перепишет юнит. Версия `fix-input` до фикса всегда писала `/usr/bin/evsieve` |
| юнит есть, но `Active: inactive (dead)`, в логе `start-limit-hit` | systemd сдался после 5 падений: `systemctl --user reset-failed p91mouse-evsieve` и запустить снова |
| `--native`: `cannot open /dev/uinput` / `No such file or directory` | модуль не загружен или нет правила: `sudo modprobe uinput`, `sudo ./target/release/p91mouse udev --install`, переподключить мышь. Проверка: `p91mouse fix-input --native --dry-run` печатает статус `uinput` |
| `--native`: `permission denied` на `/dev/input/eventN` | правило udev не применилось к input-нодам, либо ACL ещё не успел появиться: `udevadm trigger` обновляет уже существующие ноды, но мышь пересоздаёт их при переподключении. Переустановить правило (шаг 3), **переподключить мышь**, дождаться её и только потом проверять `getfacl -p /dev/input/event6 \| grep user:` (ждём `user:<вы>:rw-`) |
| `--native` работает, но `getfacl` виртуального `eventN` без `user:<вы>:rw-` | правило старой версии (3 строки): у виртуального указателя нет USB-родителя, его ловит строка `SUBSYSTEM=="input", ATTRS{name}=="Bloody P91 (p91mouse)"`. Переустановить правило новым бинарём, переподключить мышь, перезапустить `p91mouse-input` |
| `--native` работает, но `p91mouse-evsieve` тоже `enabled` | два мерджера: `systemctl --user disable --now p91mouse-evsieve` (после `--now` при желании `systemctl --user reset-failed p91mouse-evsieve`) |
| `--native`: `another merger … already runs` / `lock` | уже работает `p91mouse-input` (или другой экземпляр): `systemctl --user stop p91mouse-input` либо `pkill -f 'fix-input --native'` |
| `--native`: `--wait cannot stream JSON` | `--json` несовместим с ожиданием мыши: убрать `--json` (для машинного формата — `--dry-run --json`) |
| `--native`: `… is not the P91 pointer any more` | номер `eventN` переиспользован другим устройством: мерджер сам пересканирует через секунду; если повторяется — переподключить мышь |
| журнал: `capabilities the virtual device does not have … restart the service` | после replug у мыши появились новые оси, а `uinput`-возможности фиксируются при создании: `systemctl --user restart p91mouse-input` |
| после `--native --install` мышь «замерла» целиком | захвачены не те ноды (должны быть только `REL_X\|REL_Y`): `p91mouse fix-input --native --dry-run` и прислать вывод; остановить — `systemctl --user stop p91mouse-input` |

## Известная особенность (не ошибка)

На Linux P91 отдаёт **несколько pointer**-нод (`...-event-mouse`, `...-event-if02`),
из-за чего курсор дёргается; у того же USB-устройства есть ещё kbd-ноды — их
трогать нельзя. Шаг 13 печатает готовый конфиг `evsieve` (ноды ищутся через
sysfs по `09da:3110`, «движение» — это `REL_X|REL_Y` в `capabilities/rel`), причём
под заголовком `# Grabbing N motion node(s):` перечислены путь, `eventN` и
REL-битмаска каждой захваченной ноды, а вне захвата — kbd-ноды с причиной;
ставится он отдельно: `p91mouse fix-input --install`.

Шаги 15–16 делают то же самое **без внешних программ**: `--native` берёт ноды
через evdev (`EVIOCGRAB`), а объединённый поток отдаёт через `/dev/uinput` как
устройство `Bloody P91 (p91mouse)`. Политика по умолчанию `--mode auto` отдаёт
каждый код события ровно одному узлу (основному), поэтому дублирующее движение не
проходит дважды; `--mode merge` повторяет семантику `evsieve`. У второго pointer
нет ни `by-id`, ни `by-path` — он адресуется по `eventN`, и перед захватом
проверяются USB-идентификаторы и `REL_X|REL_Y`, так что чужое устройство не
захватывается даже если номер переиспользован. После replug мерджер печатает план
заново: номера `eventN` и алиасы между переподключениями меняются.

Замер на живой мыши (2026-11-27): пять нод `09da:3110` —
`event5` (`rel` нет, kbd), `event6` (`0x903`: X, Y, колесо), `event7`
(`0x1040`: только горизонтальное колесо), `event8` (`0x3`: X/Y без кнопок),
`event9` (`rel` нет). Захватываются `event6` и `event8`; второй помечен
`duplicate motion, not forwarded`.

Оба юнита (`p91mouse-evsieve` и `p91mouse-input`) одновременно включать нельзя —
два мерджера снова удвоят движение. `--native --install` предупреждает, если
evsieve-юнит уже стоит; `fix-input --native` дополнительно страхуется `flock`.

Виртуальный указатель живёт под `/devices/virtual/input`, USB-родителя у него нет,
поэтому в правиле udev для него отдельная строка — по имени
`Bloody P91 (p91mouse)` (то же имя передаётся в `UI_DEV_SETUP`). Без неё
`/dev/input/eventN` мерджера остаётся `root:input 0660` без ACL: композитор,
берущий устройства через logind, его видит, а `evtest`/`libinput debug-events`
из сессии пользователя — нет.

## Что ещё не проверено

- профиль 2, кнопки/макросы/RGB-эффекты — пакеты пока не сняты, не тестируем;
- запись частоты опроса — команда неизвестна, только чтение.
