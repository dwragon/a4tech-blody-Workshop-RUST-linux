'use strict';
/*
 * commands.js -- журнал всех HID-команд BloodyWorkShop8 с содержимым кадров.
 *
 * Пишет:
 *   [SET ] <len> <hex>   — HidD_SetFeature (полный буфер)
 *   [GET ] <len> <hex>   — запрос
 *   [GETR] <len> <hex>   — ответ на GetFeature
 *   [BUILD] report=.. cmd=.. len=.. payload=..  — перехват сборщика кадра
 *
 * Запуск:
 *   frida -f "C:\Program Files (x86)\BloodyWorkShop8\BloodyWorkShop8\BloodyWorkShop8.exe" ^
 *         -l tools\frida\commands.js -o F:\ghidra-work\frida-cmds.log
 *
 * Сценарий съёмки (по одному действию, с паузами 2-3 с):
 *   1. выбор профиля 1, затем профиль 2
 *   2. изменение DPI на профиле 2
 *   3. изменение частоты опроса (если есть в UI)
 *   4. применение (Apply)
 */

const MODULE = 'BloodyWorkShop8.exe';
const BUILD_RVA = 0x1983F8;   // hid_build_send_frame

function mod() {
  return Process.findModuleByName(MODULE) || Process.getModuleByName(MODULE);
}

function hex(p, n) {
  try {
    const b = new Uint8Array(p.readByteArray(Math.min(n, 128)));
    return Array.from(b, x => x.toString(16).padStart(2, '0')).join(' ');
  } catch (e) { return '<unreadable>'; }
}

function exp(dll, name) {
  const m = Process.findModuleByName(dll);
  if (m) {
    const e = m.enumerateExports().filter(x => x.name === name)[0];
    if (e) return e.address;
  }
  return null;
}

let t0 = Date.now();
function stamp() {
  return ((Date.now() - t0) / 1000).toFixed(2) + 's';
}

function hookHid() {
  for (const name of ['HidD_SetFeature', 'HidD_GetFeature']) {
    const addr = exp('hid.dll', name);
    if (!addr) { console.log('[-] ' + name); continue; }
    const isSet = name.indexOf('Set') !== -1;
    Interceptor.attach(addr, {
      onEnter(a) {
        this.len = a[2].toInt32();
        this.buf = a[1];
        this.isSet = isSet;
        if (this.len > 0 && this.len <= 128) {
          console.log('[' + (isSet ? 'SET ' : 'GET ') + '] ' + stamp() +
                      ' ' + this.len + ': ' + hex(this.buf, this.len));
        }
      },
      onLeave(r) {
        if (!this.isSet && r.toInt32() !== 0) {
          console.log('[GETR] ' + stamp() + ' ' + this.len + ': ' + hex(this.buf, this.len));
        }
      }
    });
    console.log('[+] ' + name);
  }
}

function hookBuild() {
  const m = mod();
  if (!m) { console.log('[-] module not found'); return; }
  const addr = m.base.add(BUILD_RVA);
  Interceptor.attach(addr, {
    onEnter(a) {
      // BCB fastcall: часть аргументов в регистрах, часть в стеке.
      const ctx = this.context;
      const args = [a[0], a[1], a[2], a[3]];
      const regs = [ctx.eax, ctx.edx, ctx.ecx];
      const ints = args.map(x => { try { return x.toInt32(); } catch (e) { return -1; } });
      const rints = regs.map(x => { try { return x.toInt32(); } catch (e) { return -1; } });
      console.log('[BUILD] ' + stamp() +
                  ' stack=' + ints.map(v => '0x' + (v >>> 0).toString(16)).join(',') +
                  ' regs=' + rints.map(v => '0x' + (v >>> 0).toString(16)).join(','));
    }
  });
  console.log('[+] build @ ' + addr);
}

function main() {
  console.log('[+] arch=' + Process.arch);
  hookHid();
  hookBuild();
  console.log('[+] ready');
}

const m = Process.findModuleByName(MODULE);
if (m) main();
else {
  const iv = setInterval(() => {
    if (Process.findModuleByName(MODULE)) { clearInterval(iv); main(); }
  }, 50);
}
