#!/usr/bin/env bash
# p91mouse — проверка на живой мыши под Linux (A4Tech Bloody P91, 09da:3110).
#
#   cd p91mouse
#   bash packaging/linux-check.sh            # весь чек-лист, пишет linux-check.log
#   SKIP_TESTS=1 bash packaging/linux-check.sh
#
# Скрипт ничего не спрашивает. Все шаги журналируются в linux-check.log,
# мышь возвращается в исходное состояние (DPI/яркость) даже при сбое шага.
set -u

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT" || exit 1
LOG="${LOG:-$ROOT/linux-check.log}"
CFG="${XDG_CONFIG_HOME:-$HOME/.config}/p91mouse"
BIN="$ROOT/target/release/p91mouse"
OK=0
BAD=0
: > "$LOG"

say() { printf '\n=== %s ===\n' "$*" | tee -a "$LOG"; }
note() { printf '%s\n' "$*" | tee -a "$LOG"; }
run() {
    printf '\n$ %s\n' "$*" | tee -a "$LOG"
    "$@" 2>&1 | tee -a "$LOG"
    return "${PIPESTATUS[0]}"
}
check() {
    if run "$@"; then
        OK=$((OK + 1))
    else
        BAD=$((BAD + 1))
        note "  !! шаг упал: $*"
    fi
}
# Достаёт скаляр из JSON (вывод `--json` многострочный):
#   json_scalar '<json>' '<ключ>'  ->  значение без кавычек
json_scalar() {
    printf '%s' "$1" \
        | tr -d '\r\n' \
        | sed -n "s/.*\"$2\"[[:space:]]*:[[:space:]]*\"\{0,1\}\([^\",}[:space:]]*\)\"\{0,1\}.*/\1/p" \
        | head -n1
}

say "0. host"
note "date    : $(date -Is)"
note "kernel  : $(uname -srm)"
note "distro  : $(. /etc/os-release 2>/dev/null && printf '%s' "${PRETTY_NAME:-?}")"
if command -v cargo >/dev/null 2>&1; then
    note "cargo   : $(cargo --version 2>&1) | $(rustc --version 2>&1)"
else
    note "cargo   : НЕ НАЙДЕН — поставьте rustup (см. LINUX-TEST.md, шаг 1)"
    BAD=$((BAD + 1))
fi
command -v lsusb >/dev/null 2>&1 && run lsusb -d 09da:3110
run ls -l /dev/hidraw* 2>/dev/null || note "(hidraw-узлов не видно без root — это нормально)"

say "1. тесты (мышь не нужна)"
if [ "${SKIP_TESTS:-0}" = "1" ]; then
    note "пропущено: SKIP_TESTS=1"
else
    check cargo test
fi

say "2. release-сборка"
check cargo build --release
if [ ! -x "$BIN" ]; then
    note "!! $BIN не собран — дальше идти нельзя"
    note "ok=$OK failed=$BAD  log=$LOG"
    exit 1
fi

say "3. udev-правило (доступ без root)"
run "$BIN" udev
if [ -r /etc/udev/rules.d/60-p91mouse.rules ]; then
    note "правило установлено"
    # The virtual pointer has no USB parent: without this line its event node
    # stays root:input 0660, so `--native` works but evtest cannot read it.
    if ! grep -q 'ATTRS{name}=="Bloody P91 (p91mouse)"' /etc/udev/rules.d/60-p91mouse.rules; then
        note "правило старой версии (без строки виртуального указателя): переустановите"
        note "  sudo \"$BIN\" udev --install && sudo udevadm control --reload-rules && sudo udevadm trigger"
    fi
else
    note "правило НЕ установлено. Один раз выполните и переподключите мышь:"
    note "  sudo \"$BIN\" udev --install"
    note "  sudo udevadm control --reload-rules && sudo udevadm trigger"
fi

say "4. list — какая коллекция выбрана vendor-каналом"
check "$BIN" list

say "5. info — паспорт и magic (эталон с Windows: B97B588E, 1000 Hz, cb95c11f / 056564f8)"
check "$BIN" info --json
check "$BIN" info
BEFORE=$("$BIN" info --json 2>>"$LOG")
BEFORE_MAGIC=$(json_scalar "$BEFORE" magic_sensitivity)
ORIG_DPI=$(json_scalar "$BEFORE" dpi)
ORIG_DPI=${ORIG_DPI:-800}
BR_JSON=$("$BIN" rgb --read --json 2>>"$LOG")
ORIG_BR=$(json_scalar "$BR_JSON" brightness)
note "before: dpi=$ORIG_DPI magic=${BEFORE_MAGIC:-?} brightness=${ORIG_BR:-?}"

say "6. backup (до любой записи)"
check "$BIN" backup
run ls -l "$CFG/backups"
note "restore без аргумента берёт самый свежий дамп; --dry-run мышь не трогает"
check "$BIN" restore --dry-run

say "7. dry-run (должно быть 0 отправленных пакетов)"
check "$BIN" dpi 1600
check "$BIN" apply --dry-run

say "8. реальная запись 1600 DPI + verify (ожидаем verified=true)"
check "$BIN" apply
check "$BIN" info

say "9. повторный apply (ожидаем already-applied, ноль пакетов)"
check "$BIN" apply

say "10. возврат в исходное состояние: $ORIG_DPI DPI"
check "$BIN" dpi "$ORIG_DPI"
check "$BIN" apply
check "$BIN" info
AFTER=$("$BIN" info --json 2>>"$LOG")
AFTER_MAGIC=$(json_scalar "$AFTER" magic_sensitivity)
if [ -n "$BEFORE_MAGIC" ] && [ "$BEFORE_MAGIC" = "$AFTER_MAGIC" ]; then
    note "magic восстановлен: ДА ($AFTER_MAGIC)"
else
    note "magic восстановлен: НЕТ (было ${BEFORE_MAGIC:-?}, стало ${AFTER_MAGIC:-?})"
fi

say "11. яркость: чтение с мыши"
check "$BIN" rgb --read

say "12. трассировка одного цикла чтения (ширина кадров hidraw) — это главное для Linux"
check "$BIN" -vv info

say "13. входные узлы мыши (для fix-input, ничего не меняет)"
run "$BIN" fix-input
FIX=$("$BIN" fix-input 2>>"$LOG")
POINTERS=$(printf '%s\n' "$FIX" | grep -c '^--input' || true)
KBD=$(printf '%s\n' "$FIX" | grep '^--input' | grep -c -- '-kbd' || true)
GRABBED=$(printf '%s\n' "$FIX" | grep -c '^  grab:' || true)
SKIPPED=$(printf '%s\n' "$FIX" | grep -c '^  skipped:' || true)
if [ "$POINTERS" -ge 2 ] && [ "$KBD" -eq 0 ] && [ "$GRABBED" -eq "$POINTERS" ]; then
    note "pointer-нод: $POINTERS (все с именами, $GRABBED строки grab:), kbd-нод в конфиге: $KBD — как ожидается"
else
    note "pointer-нод: $POINTERS, строк grab:: $GRABBED, kbd-нод в конфиге: $KBD (ожидается >=2, столько же grab: и 0)"
fi
note "вне захвата (skipped): $SKIPPED нод — их имена и причина в выводе выше"
# Встроенный мерджер: `--dry-run` ничего не захватывает и не создаёт устройств,
# но печатает то, чего нет в evsieve-конфиге, — доступность /dev/uinput.
run "$BIN" fix-input --native --dry-run
NATIVE=$("$BIN" fix-input --native --dry-run 2>>"$LOG")
printf '%s\n' "$NATIVE" | grep '^uinput: ' | sed 's/^/    /' | tee -a "$LOG"
if printf '%s\n' "$NATIVE" | grep -q '^uinput: ready'; then
    note "встроенный мерджер: /dev/uinput доступен на запись — можно запускать без evsieve"
else
    note "встроенный мерджер не сможет создать устройство: строка uinput: выше (modprobe uinput + правило udev)"
fi

say "14. evsieve: без него юнит p91mouse-evsieve падает с 203/EXEC"
if command -v evsieve >/dev/null 2>&1; then
    note "evsieve: $(command -v evsieve)"
    run evsieve --version
else
    note "evsieve НЕ НАЙДЕН — юнит p91mouse-evsieve не запустится"
    note "поставить: cargo install evsieve   (или пакет из дистрибутива), затем"
    note "  p91mouse fix-input --install   # он теперь сам ищет evsieve в PATH и ~/.cargo/bin"
    BAD=$((BAD + 1))
fi
EVCONF="${XDG_CONFIG_HOME:-$HOME/.config}/evsieve/p91mouse.conf"
if [ -f "$EVCONF" ]; then
    note "конфиг $EVCONF:"
    grep -E '^(-|#   )' "$EVCONF" | sed 's/^/    /' | tee -a "$LOG"
else
    note "конфига $EVCONF нет: p91mouse fix-input --install"
fi
if systemctl --user is-active --quiet p91mouse-evsieve 2>/dev/null; then
    note "юнит p91mouse-evsieve: active"
else
    note "юнит p91mouse-evsieve: не активен — systemctl --user status p91mouse-evsieve"
fi

say "15. интерфейсы (TUI/GUI, мышь не нужна)"
TUI_BIN="$ROOT/target/release/p91mouse-tui"
GUI_BIN="$ROOT/target/release/p91mouse-gui"
if [ -x "$TUI_BIN" ]; then
    check "$TUI_BIN" --snapshot --width 100 --height 24 --lang en
    if "$TUI_BIN" --snapshot --lang ru --width 100 --height 24 2>/dev/null | grep -q 'Устройство'; then
        note "TUI: русский кадр содержит «Устройство»"
    else
        note "TUI: русский кадр без «Устройство» — проверьте --lang ru"
        BAD=$((BAD + 1))
    fi
else
    note "TUI не собран: cargo build --release -p p91-tui"
    BAD=$((BAD + 1))
fi
if [ -x "$GUI_BIN" ]; then
    check "$GUI_BIN" --version
    note "GUI: окно требует Wayland/X11 и OpenGL; проверить — p91mouse-gui --offline"
else
    note "GUI не собран: cargo build --release -p p91-gui"
    BAD=$((BAD + 1))
fi

say "итог"
note "ok: $OK   failed: $BAD"
note "log: $LOG"
note "прислать: linux-check.log, $CFG/backups/*.json, вывод lsusb -d 09da:3110"
[ "$BAD" -eq 0 ] || exit 1
