'use strict';
/*
 * fileio.js -- лог файловых операций BloodyWorkShop8.
 *
 * Задача: понять, читает ли софт ini\UsbID.txt, и если да — снять сырые байты
 * до расшифровки.
 *
 * Запуск (spawn, чтобы поймать чтение при старте):
 *   frida -f "C:\Program Files (x86)\BloodyWorkShop8\BloodyWorkShop8\BloodyWorkShop8.exe" ^
 *         -l tools\frida\fileio.js -o frida-fileio.log
 *
 * Если нужен attach к уже запущенному:
 *   frida BloodyWorkShop8.exe -l tools\frida\fileio.js -o frida-fileio.log
 *
 * Скрипт печатает:
 *   [open]  путь + handle            — только для "интересных" путей
 *   [any]   путь                     — все открытия (первые LOG_ALL_LIMIT)
 *   [read]  путь, n байт + hexdump   — содержимое
 *   [map]   путь, размер + hexdump   — если файл маппится в память
 */

// ---------- настройки ----------
const TRACK = /usb.?id|\\ini\\|\.ini$|\.txt$|\\data\\|\.dat$|\.bin$/i;
const LOG_ALL_LIMIT = 400;      // сколько «любых» открытий печатать
const MAX_DUMP = 8192;          // байт на дамп
const ALWAYS_DUMP_SMALL = 4096; // файлы меньше — дампим целиком

// ---------- обёртки над API Frida 16/17 ----------
function exp(modName, fnName) {
  const m = Process.findModuleByName(modName);
  if (m) {
    const e = m.enumerateExports().filter(x => x.name === fnName)[0];
    if (e) return e.address;
  }
  if (typeof Module.getGlobalExportByName === 'function') {
    try { return Module.getGlobalExportByName(fnName); } catch (e) {}
  }
  return null;
}

function hexdumpBuf(p, n) {
  try {
    return hexdump(p, { length: Math.min(n, MAX_DUMP), ansi: false });
  } catch (e) {
    return '<unreadable: ' + e + '>';
  }
}

function wide(p) {
  try { return p.readUtf16String(); } catch (e) {}
  try { return p.readUtf8String(); } catch (e) {}
  return '';
}

const tracked = new Map();   // handle -> path
let openCount = 0;

console.log('[+] arch=' + Process.arch + ' pid=' + Process.id);

// ---------- CreateFileW ----------
const pCreateW = exp('kernel32.dll', 'CreateFileW');
if (pCreateW) {
  Interceptor.attach(pCreateW, {
    onEnter(a) {
      this.path = wide(a[0]);
      this.access = a[1].toInt32();
    },
    onLeave(r) {
      const h = r.toString();
      if (h === '0xffffffff' || h === '-1') return;
      if (!this.path) return;
      if (TRACK.test(this.path)) {
        tracked.set(h, this.path);
        console.log('[open] ' + this.path + '  handle=' + h);
      } else if (openCount < LOG_ALL_LIMIT) {
        openCount++;
        console.log('[any]  ' + this.path);
      }
    }
  });
  console.log('[+] hooked CreateFileW');
} else {
  console.log('[-] CreateFileW not found');
}

// ---------- CreateFileA ----------
const pCreateA = exp('kernel32.dll', 'CreateFileA');
if (pCreateA) {
  Interceptor.attach(pCreateA, {
    onEnter(a) {
      try { this.path = a[0].readAnsiString(); } catch (e) { this.path = ''; }
    },
    onLeave(r) {
      const h = r.toString();
      if (h === '0xffffffff' || h === '-1') return;
      if (this.path && TRACK.test(this.path)) {
        tracked.set(h, this.path);
        console.log('[openA] ' + this.path + '  handle=' + h);
      }
    }
  });
  console.log('[+] hooked CreateFileA');
}

// ---------- ReadFile ----------
const pRead = exp('kernel32.dll', 'ReadFile');
if (pRead) {
  Interceptor.attach(pRead, {
    onEnter(a) {
      this.h = a[0].toString();
      this.path = tracked.get(this.h);
      this.buf = a[1];
      this.len = a[2].toInt32();
      this.pRead = a[3];
      this.ok = !!this.path;
    },
    onLeave(r) {
      if (!this.ok || r.toInt32() === 0) return;
      let n = 0;
      try { n = this.pRead.readU32(); } catch (e) {}
      if (n <= 0) n = this.len;
      console.log('[read] ' + this.path + '  ' + n + ' bytes');
      if (n > 0 && n <= ALWAYS_DUMP_SMALL) {
        console.log(hexdumpBuf(this.buf, n));
      } else if (n > 0) {
        console.log(hexdumpBuf(this.buf, 256));
      }
    }
  });
  console.log('[+] hooked ReadFile');
} else {
  console.log('[-] ReadFile not found');
}

// ---------- memory-mapped files ----------
const pMap = exp('kernel32.dll', 'MapViewOfFile');
if (pMap) {
  Interceptor.attach(pMap, {
    onEnter(a) {
      this.len = 0;
      try { this.len = a[4].toInt32(); } catch (e) {}
    },
    onLeave(r) {
      if (r.isNull()) return;
      console.log('[map] view=' + r + ' len=' + this.len);
      if (this.len > 0 && this.len <= MAX_DUMP) {
        console.log(hexdumpBuf(r, this.len));
      }
    }
  });
  console.log('[+] hooked MapViewOfFile');
}

// ---------- CloseHandle: перестаём следить ----------
const pClose = exp('kernel32.dll', 'CloseHandle');
if (pClose) {
  Interceptor.attach(pClose, {
    onEnter(a) {
      const h = a[0].toString();
      if (tracked.has(h)) {
        console.log('[close] ' + tracked.get(h));
        tracked.delete(h);
      }
    }
  });
}

// ---------- GET / SET FEATURE: контроль, что мышь уже общается ----------
for (const name of ['HidD_SetFeature', 'HidD_GetFeature']) {
  const p = exp('hid.dll', name);
  if (!p) continue;
  Interceptor.attach(p, {
    onEnter(a) {
      this.isSet = name.indexOf('Set') !== -1;
      this.len = a[2].toInt32();
      this.buf = a[1];
      this.first = 0;
      try { this.first = this.buf.readU8(); } catch (e) {}
      console.log('[' + (this.isSet ? 'SET' : 'GET') + '] len=' + this.len + ' first=0x' + this.first.toString(16));
    },
    onLeave(r) {
      if (!this.isSet && r.toInt32() !== 0) {
        console.log('[GET-R] ' + hexdumpBuf(this.buf, Math.min(this.len, 64)));
      }
    }
  });
}

console.log('[+] hooks ready');
