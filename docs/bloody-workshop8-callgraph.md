# Bloody WorkShop 8 — карта вызовов (call graph)

Снято с `C:\Program Files (x86)\BloodyWorkShop8\BloodyWorkShop8\BloodyWorkShop8.exe`
(MD5 `67fd0368aae7a02da84cc36f9f84287f`, 23 104 640 байт, PE32, image base `0x00400000`,
компилятор Borland C++).

| Параметр | Значение |
|---|---|
| Функций | **41 742** |
| Рёбер вызовов | **154 581** |
| Юнитов (по экспортам `@@Unit@Initialize`) | **395** |
| Межъюнитных рёбер | 41 922 |
| Секции | `.text` 16.7 МБ (`0x401000`–`0x13F5FFF`), `.data` 2.3 МБ, `.rsrc` 2.9 МБ |

Как снято: сохранённая база Ghidra (проект `bloodyV8`) скопирована, открыта
headless-анализатором (`analyzeHeadless -process -noanalysis -readOnly`) и обойдена
Java-скриптами `DumpCallGraph.java`, `DumpSymbols.java`, `DumpCmdSites.java`.
Штатный автоанализ 16 МБ на этом бинаре **зависает** в `DecompilerSwitchAnalyzer`
(см. §8), поэтому граф снят с того состояния, которое уже было в базе.

## 1. Артефакты

| Файл | Что внутри |
|---|---|
| `functions.csv` | 41 742 строки: `addr,name,namespace,size,external,thunk,params,no_return` |
| `calls.csv` | 154 581 ребро: `caller_addr,caller_name,callee_addr,callee_name,kind` |
| `device_calls.csv` | только вызовы из кода приложения (`0x401000–0x700000`) с юнитами обоих концов |
| `cmdsites.csv` | 44 места сборки HID-команд + последовательность `PUSH`-констант |
| `units.csv` | юнит, адрес `@@Unit@Initialize`, число функций, межъюнитные вызовы |
| `unit_matrix.csv` | матрица «юнит → юнит» (топ-300) |
| `hubs.csv` | топ-50 по входящей и исходящей степени |
| `stats.md`, `protocol_cmds.md` | сводка и таблица команд в markdown |

Полный `symbols.csv` (328 005 символов, 15 МБ) остался в `F:\ghidra-work\out\`.

## 2. Слои приложения

Имена юнитов сохранились в таблице экспортов, поэтому карта читается почти как
исходники. Снизу вверх:

| Слой | Юниты | Адрес (первый `@Initialize`) |
|---|---|---|
| Транспорт HID | `Io_hid` | `0x13BABC4` (код юнита начинается раньше, ~`0x13B9000`) |
| Транспорт USB | `Usb_io` | `0x4653D4` |
| События устройств | `Io_deviceevent`, `Io_rgbmouse`, `Io_rgbkeyboard`, `Io_rgbpad` | `0x454F8C`, `0x4584E4`, `0x456AD0`, `0x458C08` |
| Протокол (диалекты) | `Hid_*` — см. §4 | `0x598720`–`0x59CB38` |
| Библиотека команд | `Lib_major` | `0x7F3E18` |
| API устройства | `Oapi_device`, `Oapi_major`, `Oapi_usermode`, `Oapi_flash`, `Oapi_bootmode` | `0x602278`, `0x6022B8`, `0x6048E8`, `0x602298`, `0x601EC0` |
| Менеджер устройств | `Iom_theiom`, `Iom_models`, `Iom_interface`, `Iom_multidevice`, `Iom_hidthreadid7m`, `Iom_flash`, `Iom_sensorlift`, `Iom_wirelesstwc`, `Iom_adjustgun`, `Iom_upgradeusbdevicethread` | `0x451D70`, `0x448B38`, `0x43EC00`, `0x44B88C`, `0x43E924`, `0x43DA28`, `0x44BDFC`, `0x453674`, `0x43B128`, `0x452C00` |
| Базы данных/настройки | `Db_*` (26 юнитов: `usbid`, `profilecontent`, `profilelist`, `mousesensitivity`, `backlight`, `shootmode`, `weaponkeys`, `sled`, `wheel4d`, `macro*`, …) | `0x448B38`–`0x4A1A04` |
| Макро-движок | `Odme_*` (контейнеры/хуки/запись), `Odmb_*` (25 «кирпичей»: `keybrick`, `ifbrick`, `delaybrick`, `absolutemovebrick`, …) | `0x663BA4`–`0x649A40` |
| Компиляторы макро-языка | `Oc_assembler`, `Oc_comment`, `Oc_highlanguage`, `Oc_middlelanguage`, `Oc_major`, `Oc_oscar1`, `Oc_shootcode`, `Oc_sled`, `Oc_triggercode`, `Oc_norflashgototable`, `Oc_utils` | `0x609C8C`–`0x6299B4` |
| UI | `Tab_*` (sensitivitycpi, sensitivitywheel, lightbrightness, rgb, macroedit3, dragmacroeditor, ultracombo, shootmode, sled, aboutsoftware…), `Form_*`, `Skin_*`, `Main_*` | `0x41A7E0`–`0x13B…` |

Самые «тяжёлые» по связям: `Tab_aboutsoftware` (1427 исходящих), `Tab_ultracombo`
(1420), `Tab_lightbrightness` (1302), `Tab_macroedit3` (826), `Tab_dragmacroeditor`
(741), `Lib_major` (297), `App` (418).

## 3. Транспорт и сборка кадра (проверено декомпиляцией)

### 3.1 `FUN_013b9f44` — отправка Feature-репорта

```
CreateFileW(path)
HidD_GetPreparsedData
HidP_GetCaps -> должен вернуть 0x110000 (HIDP_CAPS: Feature)
HidD_SetFeature
CloseHandle
```

Хендл открывается и закрывается **на каждый пакет** — это же поведение видно в
Frida-логе из `mouse reverse.md` §1.

### 3.2 `FUN_005983f8` — конструктор кадра

Сигнатура (по декомпиляции):

```
int FUN_005983f8(int handle, u8 report, u8 cmd, int len, void *payload,
                 u8 b6, u8 b7, u8 b8, u8 b9, u8 b10, u8 b11)
```

Раскладка буфера:

```
[0]      = report      (для P91 — 7)
[1]      = cmd
[2..]    = payload (len байт)
[..]     = b11 b10 b9 b8 b7 b6  (инлайновые байты, идут в обратном порядке)
далее     = нули до 64/65 байт
```

Вызывает `FUN_013b9f44` — то есть кадр уходит напрямую в `HidD_SetFeature`.
Соседние обёртки: `FUN_00598320`, `FUN_005984b4` (тоже `SetFeature`, другая длина/раскладка).

### 3.3 Чтение

`HidD_GetFeature` вызывается из `HID.DLL`-трамплина `0x13F4DB0`; логика «SET с
запросом, затем GET в тот же буфер» реализована в `Io_hid` рядом с `0x13B9F44`.

## 4. Диалекты устройств (`Hid_*`)

| Юнит | Адрес | Функций | Назначение |
|---|---|---:|---|
| `Hid_basiccmd` | `0x598720` | 2 | базовые команды |
| `Hid_cafe` | `0x598740` | 2 | Internet-Cafe режим |
| `Hid_dogkey` | `0x598760` | 14 | «Dog Key» / защита |
| `Hid_dongle` | `0x598F08` | 4 | донглы |
| `Hid_donglemonitor` | `0x5990C8` | 7 | мониторинг донгла |
| `Hid_donglepair` | `0x59934C` | 4 | спаривание |
| `Hid_donglepll` | `0x599504` | 23 | PLL/частота |
| `Hid_flash` | `0x59A0CC` | 18 | flash |
| `Hid_flash_m0` | `0x59AA48` | 9 | flash M0 |
| `Hid_flash_nor` | `0x59B08C` | 2 | NOR flash |
| `Hid_irpt` | `0x59B0AC` | 2 | прерывания |
| `Hid_led_m0` | `0x59B0CC` | 2 | LED M0 |
| `Hid_major` | `0x59B0EC` | 16 | диалект «Major» (070c — профиль) |
| `Hid_oscar` | `0x59B800` | 3 | диалект «Oscar» (cmd 0x84) |
| `Hid_oscardebug` | `0x59B898` | 6 | отладка Oscar |
| **`Hid_oscarid7`** | **`0x59BAA8`** | **7** | **«Oscar ID7» — P91-подобные (report 7)** |
| `Hid_oscarled` | `0x59BD48` | 2 | LED Oscar |
| `Hid_producttest` | `0x59BD68` | 2 | заводской тест |
| `Hid_ram` / `Hid_ram_m0` | `0x59BD88` / `0x59BDA8` | 2 / 2 | RAM-протокол |
| `Hid_register_m0` | `0x59BDC8` | 6 | регистры M0 |
| `Hid_sensorlift` | `0x59BFD0` | 6 | отрыв сенсора |
| `Hid_simulator` | `0x59C1C8` | 11 | симулятор |
| `Hid_sled` | `0x59CA0C` | 4 | Sled |
| `Hid_wheel4d` | `0x59CB38` | 8 | колесо 4D |

Диалект выбирается по записи в базе `Db_usbid` (файл `ini\UsbID.txt`, 752 байта,
зашифрован) — там VID/PID → модель → набор возможностей. Расшифровки файла в этом
отчёте нет, это отдельная задача (§7).

## 5. Команды, которые строит софт

`cmdsites.csv` — 44 точки, где собирается кадр. Аргументы восстановлены по
последовательности `PUSH` (порядок = порядок аргументов). Примеры:

| Вызывающий | Команда (после `07`) | Длина | Комментарий |
|---|---|---:|---|
| `FUN_0059b370` (`Hid_major`) | `0C` | 3 | выбор профиля `070c` |
| `FUN_0059bb48` (`Hid_oscarid7`) | `11` | 1 + флаг `0x80` | яркость `0711` |
| `FUN_005987f4` (`Hid_basiccmd`) | `03` | 9 | `0703` c флагом записи |
| `FUN_00598ac4` | `03` | 6 | чтение (без `0x80`) — вероятно `0703 06 xx` |
| `FUN_00598e1c` | `03` | 4 | `0703` |
| `FUN_00599a28` / `00599b2c` / `00599bac` | `01` | 4 / 8 / 8 | опкод `0701` (стиль драйвера C0rn3j) |
| `FUN_0059a4e0` | `2B` | 0x1C | блок 28 байт |
| `FUN_0059b3e4` | `0C` | 8 | `070c` |
| `FUN_0059b4d8` | `0C` | 0xC + `0x80` | `070c` запись |
| `FUN_0059b820` (`Hid_oscar`) | `84` | 2 | `07 84` |
| `FUN_0059bee4` | `80`-флаг | 3 | запись |
| `FUN_0059c2f8` | `06` + подкоманда `07..0C` | 0x38 | серия настроек |
| `FUN_0059c5c4` / `0059c73c` / `0059c82c` | `06 02` | 0x38 | |

`0x80` в байтах — общий флаг «запись», как и в ваших дампах.

## 6. P91: цепочка вызовов

```
UI вкладка (Tab_lightbrightness / Tab_sensitivitycpi)
   -> Oapi_major / Oapi_usermode        (0x6022B8 / 0x6048E8)
      -> Hid_oscarid7                   (0x59BAA8)
         -> FUN_005983f8                (0x005983F8, сборка кадра)
            -> FUN_013b9f44             (0x013B9F44, HidD_SetFeature)
               -> CreateFileW / HidP_GetCaps / HidD_SetFeature
```

Проверено на конкретных функциях:

* `FUN_0059b820` (`Hid_oscar`) → `FUN_005983f8(h, 7, 0x84, 2, …)` — кадр `07 84 …`;
* `FUN_0059bb48` (`Hid_oscarid7`) → `FUN_005983f8(h, 7, 0x11, 1, …, 0x80, …)` — `0711`
  с флагом записи, то есть яркость;
* `FUN_0059b370` (`Hid_major`) → `FUN_005983f8(h, 7, 0x0C, 3, …)` — `070c` (профиль);
* `FUN_005983f8` всегда передаёт report = 7 — совпадает с Report ID 7 из вашего лога.

## 7. Что можно взять в Rust-клон

| В клоне | В WorkShop8 | Замечание |
|---|---|---|
| `p91-protocol::frame` | `FUN_005983f8` (`0x5983F8`) | та же раскладка: report, cmd, payload, inline-байты |
| `p91-protocol::transport` | `FUN_013b9f44` (`0x13B9F44`) | `HidD_SetFeature` + переоткрытие хендла на каждый пакет |
| `p91-device` | `Oapi_major` / `Oapi_usermode` | там же выбор диалекта |
| паспорт/DPI/яркость | `Hid_oscarid7`, `Hid_major` | команды `05`, `0d`, `11`, `0c` |
| бэкап/страницы | `Hid_flash`, `Hid_flash_m0` | `072f`-серия |
| кнопки/макросы (не реализовано) | `Odme_*`, `Odmb_*`, `Oc_*` | 25 «кирпичей» + компиляторы; экраны `Tab_macroedit3`, `Tab_dragmacroeditor` |
| RGB (не реализовано) | `Tab_rgb`, `Io_rgbmouse` | отдельный юнит на каждый тип подсветки |
| список поддерживаемых моделей | `Db_usbid` + `ini\UsbID.txt` | файл зашифрован, нужен разбор загрузчика |

## 8. Ограничения и грабли

1. **Автоанализ зависает.** Штатный `analyzeHeadless` на этом бинаре встаёт в
   `DecompilerSwitchAnalyzer` (лог: `hit non-returning function, restarting…`,
   затем CPU ~0). Отключить анализатор через API Ghidra 12 нельзя
   (`AutoAnalysisManager` больше не отдаёт `getAnalyzers()`), а опции
   `Analysis` на момент `-preScript` ещё пустые. Обход: работать с уже
   сохранённой базой и `-noanalysis`.
2. **Имена — только у экспортов.** В базе поименованы `@@Unit@Initialize/Finalize`
   (395 юнитов); всё остальное — `FUN_*`. Граф по адресам, не по именам.
3. **Часть `.text` — данные**, а не код (DFM-формы VCL, PNG-ресурсы, RTTI).
   Отсюда `Invalid PNG data` в логе и «функции» нулевого размера.
4. **Юнит-атрибуция в RTL-зоне неточная**: блоки `0x7F…`–`0x13F…` не имеют
   `@Initialize`-экспортов, поэтому попадают в `Main_tmspopupmenu`.

## 9. Как пользоваться графом

```powershell
# кто вызывает функцию по адресу 0x5983F8
Import-Csv docs\callgraph\calls.csv | Where-Object callee_addr -eq '005983f8'

# что вызывает функция 0x59bb48
Import-Csv docs\callgraph\calls.csv | Where-Object caller_addr -eq '0059bb48'

# все функции юнита Hid_oscarid7 (0x59BAA8..0x59BD48)
Import-Csv docs\callgraph\functions.csv |
  Where-Object { [Convert]::ToInt64($_.addr,16) -ge 0x59BAA8 -and
                 [Convert]::ToInt64($_.addr,16) -lt 0x59BD48 }
```

То же самое в Python:

```python
import csv
edges = [(r['caller_addr'], r['callee_addr']) for r in csv.DictReader(open('calls.csv'))]
callers = {}
for a, b in edges:
    callers.setdefault(b, []).append(a)
print(callers['005983f8'])
```

## 10. `UsbID.txt`: что это оказалось

Загрузчик найден: `FUN_004AEFEC` (`0x4AEFEC`) — верхний уровень (проверка файла,
разбор, сообщение), ниже `FUN_00497BA8` (`0x497BA8`) — чтение и разбор, и
`FUN_0094D874` (`0x94D874`) — INI-подобный парсер (секции `[..]`, `key=value`).
Имя файла собирается конкатенацией UTF-16-литералов `"Ini\"` и `"UsbID.txt"`
(`0x143A1F4`, `0x143A1E0`) — поэтому ASCII-поиск по коду его не находил.

На диске файл — 752-байтовый контейнер: 744 байта данных + хвост
`04 01 01 01 34 F2 E2 DB`, который читается отдельно (seek в конец). Шифрование
не вскрыто: ни XOR с хвостом, ни RC4, ни дельта-кодирование текста не дают,
а объект с vtable `0x949504` оказался контейнером-словарём, а не дешифратором.

Содержимое снято динамически (`tools/frida/usbid.js`, хук на сплиттер
`FUN_007f1df0`): внутри **12 записей «VID,PID,VID,PID»** для VID `09DA` (A4Tech),
см. таблицу в `workshop8-reimplementation-plan.md` §«Статус этапа 0».
PID P91 (`0x3110`) среди них нет — значит файл не является списком поддерживаемых
моделей, и модель определяется по паспорту `0705`, а не по таблице.
