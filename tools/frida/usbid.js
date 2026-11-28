'use strict';
/*
 * usbid.js -- перехват разбора строк UsbID.txt.
 *
 * Идея: FUN_007f1df0(dst, ',', idx, src) режет уже расшифрованную строку по
 * запятой. Ловим её на входе и печатаем все строковые аргументы — это и есть
 * CSV в открытом виде, без снятия ключа.
 *
 * Запуск:
 *   frida -f "C:\Program Files (x86)\BloodyWorkShop8\BloodyWorkShop8\BloodyWorkShop8.exe" ^
 *         -l tools\frida\usbid.js -o F:\ghidra-work\frida-usbid.log
 */

const MODULE = 'BloodyWorkShop8.exe';
const SPLIT_RVA = 0x3F1DF0;   // 0x007F1DF0 - image base 0x00400000

function mod() {
  return Process.findModuleByName(MODULE) || Process.getModuleByName(MODULE);
}

const seen = new Set();

function printable(s) {
  if (!s || s.length < 6) return false;
  let ok = 0;
  for (let i = 0; i < s.length; i++) {
    const c = s.charCodeAt(i);
    if (c >= 32 && c < 127) ok++;
  }
  if (ok / s.length <= 0.85) return false;
  // интересны только строки, похожие на CSV-запись модели
  return s.indexOf(',') !== -1 && /\d/.test(s);
}

function emit(tag, s) {
  if (seen.has(s)) return;
  seen.add(s);
  console.log('[' + tag + '] ' + s);
}

function candidates(p, tag) {
  if (!p || p.isNull()) return;
  // 1) C string
  try {
    const s = p.readCString(256);
    if (printable(s)) emit(tag + ' cstr', s);
  } catch (e) {}
  // 2) BCB AnsiString: length int32 at -4, chars at ptr
  try {
    const len = p.sub(4).readS32();
    if (len > 2 && len < 512) {
      const s = p.readUtf8String(len);
      if (printable(s)) emit(tag + ' astr', s);
    }
  } catch (e) {}
  // 3) Delphi/BCB UnicodeString: length int32 at -4, UTF-16 at ptr
  try {
    const len = p.sub(4).readS32();
    if (len > 2 && len < 512) {
      const s = p.readUtf16String(len);
      if (printable(s)) emit(tag + ' wstr', s);
    }
  } catch (e) {}
}

function hookSplit() {
  const base = mod().base;
  const addr = base.add(SPLIT_RVA);
  console.log('[+] module base=' + base + ' split=' + addr);
  let n = 0;
  Interceptor.attach(addr, {
    onEnter(a) {
      n++;
      if (n > 5000) return;
      const ctx = this.context;
      candidates(a[0], 'arg0');
      candidates(a[1], 'arg1');
      candidates(a[2], 'arg2');
      candidates(a[3], 'arg3');
      // регистры BCB fastcall
      try { candidates(ctx.eax, 'eax'); } catch (e) {}
      try { candidates(ctx.edx, 'edx'); } catch (e) {}
      try { candidates(ctx.ecx, 'ecx'); } catch (e) {}
      try { candidates(ctx.ebx, 'ebx'); } catch (e) {}
      try { candidates(ctx.esi, 'esi'); } catch (e) {}
      try { candidates(ctx.edi, 'edi'); } catch (e) {}
    }
  });
  console.log('[+] hooked split');
}

function main() {
  console.log('[+] arch=' + Process.arch);
  hookSplit();
  console.log('[+] ready');
}

// модуль может быть ещё не загружен при spawn
const m = Process.findModuleByName(MODULE);
if (m) {
  main();
} else {
  const iv = setInterval(() => {
    if (Process.findModuleByName(MODULE)) {
      clearInterval(iv);
      main();
    }
  }, 50);
}
