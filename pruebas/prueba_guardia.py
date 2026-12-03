"""La guardia de V0 (guardia.rs): «Bloc.exe /guardia» y sus sesiones, que guardan lo editado en la vista previa.

Va en un escritorio oculto, con una caja propia (APPDATA, LOCALAPPDATA, TEMP y BLOC_INI) y una clave de registro de
prueba (BLOC_REGISTRO): no toca el registro de verdad, ni el Bloc instalado, ni sus archivos. El Explorador no hace
falta: BLOC_GUARDIA_PRUEBA apunta al archivo con la ruta que hace de seleccionada (solo vale fuera de «Default»), y el
cliente es este proceso, con una ventana suya; otro, con integridad baja, hace de vista previa de verdad.
Uso: python prueba_guardia.py <Bloc.exe> <carpeta de trabajo>"""
import ctypes
import os
import shutil
import struct
import subprocess
import sys
import threading
import time
import winreg
from ctypes import wintypes as w

k32, u32, adv, psapi = ctypes.windll.kernel32, ctypes.windll.user32, ctypes.windll.advapi32, ctypes.windll.psapi
ESC = "BlocGuardiaPrueba"
RAIZ = r"Software\BlocPruebasGuardia"
BIEN, SOLO_VER, CAMBIADO, CANCELADO, NO_SE_PUEDE, OCUPADO, NO_VALE, MIOS_VIEJOS = range(8)
SESION, GUARDAR, APARTE, SOLTAR, ABRIR = range(1, 6)
TOPE = 1 << 20
WM_COMMAND, IDOK, IDCANCEL, DM_GETDEFID = 0x111, 1, 2, 0x400
# Los botones de Bloc al abrir un archivo con cambios aparte de la vista (ventana.rs).
RECUPERAR, DESCARTAR = 14, 15
ENUM = ctypes.WINFUNCTYPE(w.BOOL, w.HWND, w.LPARAM)
u32.EnumDesktopWindows.argtypes = [w.HANDLE, ENUM, w.LPARAM]
u32.CreateDesktopW.restype = w.HANDLE
u32.GetDlgItem.restype = w.HWND
u32.GetDlgItem.argtypes = [w.HWND, ctypes.c_int]
u32.PostMessageW.argtypes = [w.HWND, w.UINT, w.WPARAM, w.LPARAM]
u32.SendMessageW.argtypes, u32.SendMessageW.restype = [w.HWND, w.UINT, w.WPARAM, w.LPARAM], w.LPARAM
u32.CreateWindowExW.restype = w.HWND
u32.CreateWindowExW.argtypes = [w.DWORD, w.LPCWSTR, w.LPCWSTR, w.DWORD, ctypes.c_int, ctypes.c_int, ctypes.c_int, ctypes.c_int,
                                w.HWND, w.HANDLE, w.HANDLE, ctypes.c_void_p]
u32.GetDesktopWindow.restype = w.HWND
k32.OpenEventW.restype = w.HANDLE
k32.SetEvent.argtypes = [w.HANDLE]
k32.WaitForSingleObject.argtypes = [w.HANDLE, w.DWORD]
k32.CloseHandle.argtypes = [w.HANDLE]
k32.GetProcessTimes.argtypes = [w.HANDLE] + [ctypes.POINTER(w.FILETIME)] * 4
psapi.GetProcessMemoryInfo.argtypes = [w.HANDLE, ctypes.c_void_p, w.DWORD]


class SI(ctypes.Structure):
    _fields_ = [("cb", w.DWORD), ("r", w.LPWSTR), ("lpDesktop", w.LPWSTR), ("t", w.LPWSTR)] + \
        [(n, w.DWORD) for n in "abcdefgh"] + [("s", w.WORD), ("c", w.WORD), ("p", ctypes.c_void_p), ("i", w.HANDLE), ("o", w.HANDLE), ("e", w.HANDLE)]


class PI(ctypes.Structure):
    _fields_ = [("hProcess", w.HANDLE), ("hThread", w.HANDLE), ("pid", w.DWORD), ("tid", w.DWORD)]


class MEMORIA(ctypes.Structure):
    _fields_ = [("cb", w.DWORD), ("faltas", w.DWORD)] + [(n, ctypes.c_size_t) for n in ("pico", "uso", "a", "b", "c", "d", "e", "f", "privada")]


def huella(b):
    """FNV-1a de 64 bits, como guardia::huella."""
    h = 0xCBF29CE484222325
    for x in b:
        h = ((h ^ x) * 0x100000001B3) & 0xFFFFFFFFFFFFFFFF
    return h


def huella_ruta(ruta):
    return huella(ruta.lower().encode("utf-8"))


class Cliente:
    """Una conexión a la tubería de la guardia."""

    def __init__(self, tubo):
        for _ in range(50):
            try:
                self.f = open(tubo, "r+b", buffering=0)
                return
            except OSError:
                time.sleep(0.1)
        raise OSError("no se puede abrir " + tubo)

    def leer(self, n):
        b = b""
        while len(b) < n:
            x = self.f.read(n - len(b))
            if not x:
                raise EOFError
            b += x
        return b

    def pedir(self, orden, datos=b""):
        m = bytes([orden]) + datos
        self.f.write(struct.pack("<I", len(m)) + m)
        n = struct.unpack("<I", self.leer(4))[0]
        r = self.leer(n)
        return r[0], struct.unpack("<I", r[1:5])[0], r[5:].decode("utf-8")

    def sesion(self, hwnd, ruta, datos=None, nombre=None, ya_editaba=False):
        if datos is None:
            with open(ruta, "rb") as f:
                datos = f.read()
        nombre = os.path.basename(ruta) if nombre is None else nombre
        return self.pedir(SESION, struct.pack("<QQQB", hwnd, len(datos), huella(datos), int(ya_editaba)) + nombre.encode("utf-16-le"))

    def sesion_libre(self, hwnd, ruta, ya_editaba=False):
        """SESION, esperando a que la sesión de antes con ese archivo acabe y suelte su cerrojo."""
        fin = time.time() + 5
        r = self.sesion(hwnd, ruta, ya_editaba=ya_editaba)
        while r[0] == OCUPADO and time.time() < fin:
            time.sleep(0.1)
            r = self.sesion(hwnd, ruta, ya_editaba=ya_editaba)
        return r

    def guardar(self, id, datos, sustituir=False):
        return self.pedir(GUARDAR, struct.pack("<IB", id, int(sustituir)) + datos)

    def aparte(self, id, datos=b""):
        return self.pedir(APARTE, struct.pack("<I", id) + datos)

    def cerrar(self):
        self.f.close()


def ventana_propia():
    return u32.CreateWindowExW(0, "STATIC", "cliente", 0, 0, 0, 100, 100, None, None, None, None)


def con_integridad_baja(orden, entorno):
    """Lanza `orden` con el mismo usuario pero integridad baja y espera a que acabe; devuelve su código."""
    adv.ConvertStringSidToSidW.argtypes = [w.LPCWSTR, ctypes.POINTER(ctypes.c_void_p)]
    k32.GetCurrentProcess.restype = w.HANDLE
    adv.OpenProcessToken.argtypes = [w.HANDLE, w.DWORD, ctypes.POINTER(w.HANDLE)]
    adv.DuplicateTokenEx.argtypes = [w.HANDLE, w.DWORD, ctypes.c_void_p, ctypes.c_int, ctypes.c_int, ctypes.POINTER(w.HANDLE)]
    adv.SetTokenInformation.argtypes = [w.HANDLE, ctypes.c_int, ctypes.c_void_p, w.DWORD]
    adv.GetLengthSid.argtypes = [ctypes.c_void_p]
    adv.CreateProcessAsUserW.argtypes = [w.HANDLE, w.LPCWSTR, w.LPWSTR, ctypes.c_void_p, ctypes.c_void_p, w.BOOL, w.DWORD, ctypes.c_void_p,
                                         w.LPCWSTR, ctypes.c_void_p, ctypes.c_void_p]
    k32.GetExitCodeProcess.argtypes = [w.HANDLE, ctypes.POINTER(w.DWORD)]
    yo, dup = w.HANDLE(), w.HANDLE()
    adv.OpenProcessToken(k32.GetCurrentProcess(), 0x0001 | 0x0002 | 0x0008 | 0x0080 | 0x0100, ctypes.byref(yo))
    adv.DuplicateTokenEx(yo, 0x02000000, None, 2, 1, ctypes.byref(dup))   # MAXIMUM_ALLOWED, SecurityImpersonation, TokenPrimary
    sid = ctypes.c_void_p()
    adv.ConvertStringSidToSidW("S-1-16-4096", ctypes.byref(sid))

    class Etiqueta(ctypes.Structure):
        _fields_ = [("sid", ctypes.c_void_p), ("atributos", w.DWORD)]

    e = Etiqueta(sid, 0x20)   # SE_GROUP_INTEGRITY
    if not adv.SetTokenInformation(dup, 25, ctypes.byref(e), ctypes.sizeof(e) + adv.GetLengthSid(sid)):
        raise OSError("SetTokenInformation %d" % k32.GetLastError())
    bloque = "".join("%s=%s\0" % kv for kv in entorno.items()) + "\0"
    si = SI(); si.cb = ctypes.sizeof(SI); si.lpDesktop = ESC; pi = PI()
    if not adv.CreateProcessAsUserW(dup, None, ctypes.create_unicode_buffer(orden), None, None, False, 0x00000400, ctypes.create_unicode_buffer(bloque),
                                    None, ctypes.byref(si), ctypes.byref(pi)):   # CREATE_UNICODE_ENVIRONMENT
        raise OSError("CreateProcessAsUserW %d" % k32.GetLastError())
    k32.WaitForSingleObject(pi.hProcess, 60_000)
    codigo = w.DWORD()
    k32.GetExitCodeProcess(pi.hProcess, ctypes.byref(codigo))
    return codigo.value


def hijo(tubo, ruta):
    """Ya con integridad baja, como la vista previa: SESION y GUARDAR. 0 si las dos van bien."""
    c = Cliente(tubo)
    codigo, id, _ = c.sesion(ventana_propia(), ruta)
    if codigo != BIEN:
        return 10 + codigo
    codigo, _, _ = c.guardar(id, "Desde la vista con integridad baja.\r\n".encode("utf-8"))
    return 0 if codigo == BIEN else 20 + codigo


def lanzar(exe, entorno, *args):
    si = SI(); si.cb = ctypes.sizeof(SI); si.lpDesktop = ESC; pi = PI()
    bloque = "".join("%s=%s\0" % kv for kv in entorno.items()) + "\0"
    linea = " ".join(['"%s"' % exe] + list(args))
    if not k32.CreateProcessW(None, ctypes.create_unicode_buffer(linea), None, None, False, 0x00000400, ctypes.create_unicode_buffer(bloque), None,
                              ctypes.byref(si), ctypes.byref(pi)):
        raise OSError("CreateProcessW %d" % k32.GetLastError())
    return pi


def dialogos(esc):
    """Las confirmaciones de la guardia en el escritorio: «Bloc», con el control de las líneas (22)."""
    encontrados = []

    def cada(h, _):
        clase, titulo = ctypes.create_unicode_buffer(64), ctypes.create_unicode_buffer(64)
        u32.GetClassNameW(h, clase, 64)
        u32.GetWindowTextW(h, titulo, 64)
        if clase.value == "#32770" and titulo.value == "Bloc" and u32.IsWindowVisible(h) and u32.GetDlgItem(h, 22):
            encontrados.append(h)
        return True

    u32.EnumDesktopWindows(esc, ENUM(cada), 0)
    return encontrados


def titulos(esc):
    """Los títulos de las ventanas de primer nivel del escritorio."""
    vistos = []

    def cada(h, _):
        t = ctypes.create_unicode_buffer(260)
        u32.GetWindowTextW(h, t, 260)
        vistos.append(t.value)
        return True

    u32.EnumDesktopWindows(esc, ENUM(cada), 0)
    return [t for t in vistos if t.endswith(" - Bloc")]


def esperar_dialogo(esc, segundos=10):
    fin = time.time() + segundos
    while time.time() < fin:
        d = dialogos(esc)
        if d:
            return d[0]
        time.sleep(0.05)
    return None


def pregunta_bloc(esc, segundos=10):
    """La pregunta de un Bloc normal al abrir un archivo con cambios aparte de la vista: «Bloc», con «Recuperar»."""
    fin = time.time() + segundos
    while time.time() < fin:
        encontrados = []

        def cada(h, _):
            clase, titulo = ctypes.create_unicode_buffer(64), ctypes.create_unicode_buffer(64)
            u32.GetClassNameW(h, clase, 64)
            u32.GetWindowTextW(h, titulo, 64)
            if clase.value == "#32770" and titulo.value == "Bloc" and u32.IsWindowVisible(h) and u32.GetDlgItem(h, RECUPERAR):
                encontrados.append(h)
            return True

        u32.EnumDesktopWindows(esc, ENUM(cada), 0)
        if encontrados:
            return encontrados[0]
        time.sleep(0.05)
    return None


def en_hilo(f, *args):
    """Lo que espera a una confirmación, aparte: mientras, aquí se pulsa."""
    hecho = {}
    h = threading.Thread(target=lambda: hecho.setdefault("r", f(*args)))
    h.start()
    return h, hecho


def tiempo(h):
    t = [w.FILETIME() for _ in range(4)]
    k32.GetProcessTimes(h, *[ctypes.byref(x) for x in t])
    return sum((x.dwHighDateTime << 32) | x.dwLowDateTime for x in t[2:])


def valor(nombre):
    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, RAIZ + r"\Software\Bloc") as k:
            return winreg.QueryValueEx(k, nombre)[0]
    except OSError:
        return None


def padre(exe_original, dir):
    caja = os.path.join(dir, "caja-guardia")
    shutil.rmtree(caja, ignore_errors=True)
    for d in ("AppData", "Local", "Temp", "docs"):
        os.makedirs(os.path.join(caja, d))
    # Una copia propia: al acabar se cierra todo lo que salga de ella, y nada más.
    exe = os.path.join(caja, "Bloc.exe")
    shutil.copy2(exe_original, exe)
    docs = os.path.join(caja, "docs")
    nota = os.path.join(docs, "nota.txt")
    for nombre, texto in (("nota.txt", "Una nota.\r\nSegunda línea.\r\n"), ("otra.txt", "Otra.\r\n"), ("guion.ps1", "Write-Host 1\r\n"),
                          ("bajo.txt", "Para la vista baja.\r\n"), ("fija.txt", "Solo lectura.\r\n"), ("orden.bat", "echo 1\r\n"),
                          ("formato.ps1xml", "<Configuration />\r\n"), ("suelto.txt", "Suelto.\r\n"), ("escribe.txt", "Por escribir.\r\n")):
        with open(os.path.join(docs, nombre), "w", encoding="utf-8", newline="") as f:
            f.write(texto)
    # Lo que la guardia borra al arrancar (lo apuntado por otra guardia y los cambios aparte de hace más de 30 días), y
    # lo que deja.
    bloc = os.path.join(caja, "AppData", "Bloc")
    os.makedirs(bloc)
    viejos = [os.path.join(bloc, n) for n in ("aparte-0000000000000001.bloc", "confirmados-1", "cancelados-1", "abierto-1")]
    reciente = os.path.join(bloc, "aparte-0000000000000002.bloc")
    for r in viejos + [reciente]:
        with open(r, "w", encoding="utf-8") as f:
            f.write("x")
    hace = time.time() - 31 * 24 * 3600
    os.utime(viejos[0], (hace, hace))
    with open(os.path.join(docs, "grande.txt"), "wb") as f:
        f.write(b"x" * (TOPE + 1))
    with open(os.path.join(caja, "Temp", "temporal.txt"), "w", encoding="utf-8") as f:
        f.write("En la carpeta temporal.\r\n")
    os.chmod(os.path.join(docs, "fija.txt"), 0o444)
    with winreg.CreateKey(winreg.HKEY_CURRENT_USER, RAIZ + r"\Software\Bloc") as k:
        winreg.SetValueEx(k, "Vista", 0, winreg.REG_SZ, ".txt .md .ps1 .bat .ps1xml")
    gancho = os.path.join(caja, "gancho.txt")

    def seleccionar(ruta):
        with open(gancho, "w", encoding="utf-8") as f:
            f.write(ruta)

    # El escritorio oculto, abierto a la integridad baja (si no, el cliente bajo no podría poner allí su ventana).
    sd = ctypes.c_void_p()
    adv.ConvertStringSecurityDescriptorToSecurityDescriptorW(ctypes.c_wchar_p("D:(A;;GA;;;WD)S:(ML;;NW;;;LW)"), 1, ctypes.byref(sd), None)

    class SA(ctypes.Structure):
        _fields_ = [("n", w.DWORD), ("sd", ctypes.c_void_p), ("heredar", w.BOOL)]

    sa = SA(ctypes.sizeof(SA), sd, False)
    esc = u32.CreateDesktopW(ESC, None, None, 0, 0x10000000, ctypes.byref(sa))
    u32.SetThreadDesktop(esc)
    entorno = dict(os.environ, APPDATA=os.path.join(caja, "AppData"), LOCALAPPDATA=os.path.join(caja, "Local"), TEMP=os.path.join(caja, "Temp"),
                   TMP=os.path.join(caja, "Temp"), BLOC_INI=os.path.join(caja, "AppData", "Bloc", "bloc.ini"), BLOC_SIN_RECORDAR="1",
                   BLOC_REGISTRO=RAIZ, BLOC_IDIOMA="0A", BLOC_SIN_INSTALAR="1", BLOC_GUARDIA_PRUEBA=gancho, PYTHONIOENCODING="utf-8")
    fallos = 0

    def ok(bien, que):
        nonlocal fallos
        fallos += not bien
        print(("ok    " if bien else "FALLO ") + que, flush=True)

    guardia = lanzar(exe, entorno, "/guardia")
    try:
        fin = time.time() + 10
        while not valor("Guardia") and time.time() < fin:
            time.sleep(0.1)
        tubo = valor("Guardia") or ""
        ok(tubo.startswith("\\\\.\\pipe\\Bloc.Guardia."), "arranca y deja su tubería en el registro (%s)" % tubo)
        ok(not any(os.path.exists(r) for r in viejos) and os.path.exists(reciente),
           "al arrancar borra lo de otra guardia (confirmados, cancelados, último ABRIR) y los cambios aparte de hace más de 30 días, no los recientes")
        otra = lanzar(exe, entorno, "/guardia")
        ok(k32.WaitForSingleObject(otra.hProcess, 5000) == 0, "una segunda guardia se va sola: una por usuario")

        time.sleep(2)
        m = MEMORIA(); m.cb = ctypes.sizeof(m)
        psapi.GetProcessMemoryInfo(guardia.hProcess, ctypes.byref(m), m.cb)
        ok(m.privada <= 2 << 20, "en reposo, %d KB de memoria propia (2 MB como mucho)" % (m.privada >> 10))
        antes = tiempo(guardia.hProcess)
        time.sleep(30)
        ok(tiempo(guardia.hProcess) == antes, "en reposo, nada de procesador en 30 s")

        yo = ventana_propia()
        c = Cliente(tubo)
        seleccionar(nota)
        codigo, id, que = c.sesion(yo, nota)
        ok(codigo == BIEN and id != 0, "SESION con lo seleccionado da un identificador (%d %s)" % (codigo, que))

        # Las que no valen: cada una dice qué comprobación falla.
        casos = [
            (nota, os.path.join(docs, "otra.txt"), "distinto", "lo seleccionado es otro archivo"),
            (os.path.join(docs, "guion.ps1"), None, "extensión", "un .ps1, aunque tenga vista previa"),
            (os.path.join(docs, "formato.ps1xml"), None, "extensión", "un .ps1xml, de la familia de PowerShell"),
            (os.path.join(docs, "orden.bat"), None, "extensión", "un .bat, que Windows tiene por peligroso"),
            (os.path.join(docs, "fija.txt"), None, "solo lectura", "un archivo de solo lectura"),
            (os.path.join(caja, "Temp", "temporal.txt"), None, "temporal", "un archivo de la carpeta temporal"),
        ]
        for sel, pedido, esperado, que in casos:
            seleccionar(sel)
            r = c.sesion(yo, pedido or sel)
            ok(r[0] == SOLO_VER and r[2] == esperado, "%s: solo ver (%s)" % (que, r[2]))
        # Para el de más de 1 MB, la extensión tiene que valer: se mira con uno .md.
        grande = os.path.join(docs, "grande.md")
        os.replace(os.path.join(docs, "grande.txt"), grande)
        seleccionar(grande)
        r = c.sesion(yo, grande, b"")
        ok(r[0] == SOLO_VER and r[2] == "grande", "un archivo de más de 1 MB: solo ver (%s)" % r[2])
        seleccionar(nota)
        r = c.sesion(yo, nota, b"no es lo que hay")
        ok(r[0] == SOLO_VER and r[2] == "distinto", "tamaño y huella que no son los del archivo: solo ver (%s)" % r[2])
        r = c.sesion(u32.GetDesktopWindow(), nota)
        ok(r[0] == SOLO_VER and r[2] == "ventana", "una ventana de otro proceso: solo ver (%s)" % r[2])
        os.remove(gancho)
        r = c.sesion(yo, nota)
        ok(r[0] == SOLO_VER and r[2] == "explorador", "sin el gancho, una ventana que no es del Explorador: solo ver (%s)" % r[2])
        seleccionar(nota)
        r = c.pedir(9)
        ok(r[0] == NO_VALE and r[2] == "orden", "una orden que no existe: no vale (%s)" % r[2])
        r = c.pedir(GUARDAR, struct.pack("<IB", id ^ 1, 0) + b"x")
        ok(r[0] == NO_VALE and r[2] == "identificador", "un identificador que no se ha dado: no vale (%s)" % r[2])
        codigo, id2, _ = c.sesion(yo, nota)
        ok(codigo == BIEN and id2 == id, "la misma ruta en la misma sesión, el mismo identificador")

        otro = Cliente(tubo)
        r = otro.sesion(yo, nota)
        ok(r[0] == OCUPADO, "otra sesión con el mismo archivo: lo edita otro (%d %s)" % r[::2])
        otro.cerrar()

        # Lo mismo que hay en disco: bien, sin preguntar ni escribir.
        with open(nota, "rb") as f:
            igual = f.read()
        h, hecho = en_hilo(c.guardar, id, igual)
        h.join(5)
        ok(hecho.get("r", (None,))[0] == BIEN and not dialogos(esc), "lo mismo que hay en disco: bien, sin preguntar")

        # La confirmación: la primera vez, con Cancelar por defecto y Guardar apagado el primer segundo.
        nuevo = "Una nota.\r\nCambiada en la vista.\r\n".encode("utf-8")
        h, hecho = en_hilo(c.guardar, id, nuevo)
        d = esperar_dialogo(esc)
        ok(d is not None, "GUARDAR la primera vez pide confirmar (y lo de antes, igual a lo de disco, no lo dio por confirmado)")
        if d:
            defecto = u32.SendMessageW(d, DM_GETDEFID, 0, 0) & 0xFFFF
            ok(defecto == IDCANCEL, "Cancelar es el botón por defecto (%d)" % defecto)
            rotulo = ctypes.create_unicode_buffer(64)
            u32.GetWindowTextW(u32.GetDlgItem(d, IDOK), rotulo, 64)
            ok(rotulo.value and "&" not in rotulo.value, "Guardar sin tecla de acceso: una «g» que se venía tecleando no guarda (%s)" % rotulo.value)
            u32.PostMessageW(d, WM_COMMAND, IDOK, 0)
            time.sleep(0.2)
            ok(u32.IsWindow(d) and "r" not in hecho, "un Guardar a los 200 ms no cuenta")
            time.sleep(0.5)
            u32.PostMessageW(d, WM_COMMAND, IDOK, 0)
            time.sleep(0.1)
            ok(u32.IsWindow(d) and "r" not in hecho, "ni a los 700 ms: el primer segundo, Guardar no vale")
            time.sleep(0.4)
            u32.PostMessageW(d, WM_COMMAND, IDOK, 0)
        h.join(10)
        r = hecho.get("r", (None, 0, ""))
        with open(nota, "rb") as f:
            ok(r[0] == BIEN and f.read() == nuevo, "y después se guarda tal cual (%s)" % (r,))
        otra_vez = "Una nota.\r\nOtra vez.\r\n".encode("utf-8")
        h, hecho = en_hilo(c.guardar, id, otra_vez)
        h.join(5)
        with open(nota, "rb") as f:
            ok(hecho.get("r", (None,))[0] == BIEN and not dialogos(esc) and f.read() == otra_vez, "la segunda vez, sin preguntar")
        # Un nulo se lee como espacio: lo que se escribiría no sería lo pedido.
        r = c.guardar(id, b"Texto\x00con un nulo.\r\n")
        ok(r[0] == NO_SE_PUEDE and r[2] == "codificación", "bytes que no vuelven a dar lo mismo: no se escribe nada (%s)" % r[2])

        time.sleep(0.05)
        with open(nota, "w", encoding="utf-8", newline="") as f:
            f.write("Cambiada fuera, con otro tamaño.\r\n")
        r = c.guardar(id, nuevo)
        ok(r[0] == CAMBIADO, "cambiado fuera: no se pisa (%d %s)" % r[::2])
        h, hecho = en_hilo(c.guardar, id, nuevo, True)
        d = esperar_dialogo(esc)
        ok(d is not None, "«Sustituirlo con lo mío» pregunta siempre")
        if d:
            time.sleep(0.7)
            u32.PostMessageW(d, WM_COMMAND, IDCANCEL, 0)
        h.join(10)
        with open(nota, encoding="utf-8") as f:
            ok(hecho.get("r", (None,))[0] == CANCELADO and f.read().startswith("Cambiada fuera"), "y con Cancelar se queda lo de fuera")
        h, hecho = en_hilo(c.guardar, id, nuevo, True)
        h.join(5)
        r = hecho.get("r", (None, 0, ""))
        ok(r[0] == CANCELADO and 0 < r[1] <= 5000 and not dialogos(esc), "tras Cancelar, no vuelve a preguntar por ese archivo en 5 s (%s)" % (r,))
        for x in dialogos(esc):
            u32.PostMessageW(x, WM_COMMAND, IDCANCEL, 0)
        h.join(5)

        # El «no» vale para toda la guardia: otra sesión (una vista que se vuelve a conectar) tampoco pregunta hasta que
        # pase el plazo, que crece con cada «no».
        otra_txt = os.path.join(docs, "otra.txt")
        seleccionar(otra_txt)
        uno = Cliente(tubo)
        _, id_uno, _ = uno.sesion(yo, otra_txt)
        h, hecho = en_hilo(uno.guardar, id_uno, b"Otra cambiada.\r\n", True)
        d = esperar_dialogo(esc)
        if d:
            u32.PostMessageW(d, WM_COMMAND, IDCANCEL, 0)
        h.join(10)
        r = hecho.get("r", (None, 0, ""))
        ok(d is not None and r[0] == CANCELADO and r[1] == 5000, "el primer «no» da 5 s de plazo (%s)" % (r,))
        uno.pedir(SOLTAR)
        uno.cerrar()
        dos = Cliente(tubo)
        codigo, id_dos, _ = dos.sesion_libre(yo, otra_txt)
        h, hecho = en_hilo(dos.guardar, id_dos, b"Otra cambiada.\r\n", True)
        h.join(5)
        r = hecho.get("r", (None, 0, ""))
        ok(codigo == BIEN and r[0] == CANCELADO and 0 < r[1] <= 5000 and not dialogos(esc), "otra sesión, dentro del plazo: cancelado sin preguntar (%s)" % (r,))
        for x in dialogos(esc):
            u32.PostMessageW(x, WM_COMMAND, IDCANCEL, 0)
        h.join(5)
        time.sleep(r[1] / 1000 + 0.3)
        h, hecho = en_hilo(dos.guardar, id_dos, b"Otra cambiada.\r\n", True)
        d = esperar_dialogo(esc)
        ok(d is not None, "pasado el plazo, vuelve a preguntar")
        if d:
            u32.PostMessageW(d, WM_COMMAND, IDCANCEL, 0)
        h.join(10)
        r = hecho.get("r", (None, 0, ""))
        ok(r[0] == CANCELADO and r[1] == 30000, "el segundo «no» da 30 s (%s)" % (r,))
        dos.pedir(SOLTAR)
        dos.cerrar()
        with open(otra_txt, encoding="utf-8", newline="") as f:
            leido = f.read()
        ok(leido == "Otra.\r\n", "otra.txt sigue como estaba (%r)" % leido[:40])
        ok(os.path.exists(os.path.join(bloc, "cancelados-%d" % guardia.pid)),
           "los «no» están en cancelados-<pid de la guardia> (%s)" % sorted(os.listdir(bloc)))

        # Lo confirmado solo se apunta si se ha escrito: si falla, la próxima vez vuelve a preguntar.
        escribe = os.path.join(docs, "escribe.txt")
        seleccionar(escribe)
        tres = Cliente(tubo)
        _, id_tres, _ = tres.sesion(yo, escribe)
        os.chmod(escribe, 0o444)
        h, hecho = en_hilo(tres.guardar, id_tres, b"Escrita.\r\n")
        d = esperar_dialogo(esc)
        if d:
            time.sleep(1.15)
            u32.PostMessageW(d, WM_COMMAND, IDOK, 0)
        h.join(10)
        fallida = hecho.get("r", (None, 0, ""))
        os.chmod(escribe, 0o666)
        h, hecho = en_hilo(tres.guardar, id_tres, b"Escrita.\r\n")
        otra_vez_d = esperar_dialogo(esc, 5)
        if otra_vez_d:
            u32.PostMessageW(otra_vez_d, WM_COMMAND, IDCANCEL, 0)
        h.join(10)
        ok(d is not None and fallida[0] == NO_SE_PUEDE and otra_vez_d is not None,
           "si no se ha podido escribir, no queda confirmado: la vez siguiente vuelve a preguntar (%s)" % (fallida,))
        tres.pedir(SOLTAR)
        tres.cerrar()
        seleccionar(nota)

        seleccionar(os.path.join(docs, "otra.txt"))
        r = c.guardar(id, nuevo, True)
        ok(r[0] == SOLO_VER and r[2] == "selección", "si ya no está seleccionado, no se guarda (%s)" % r[2])
        seleccionar(nota)

        aparte = os.path.join(bloc, "aparte-%016x.bloc" % huella_ruta(nota))
        r = c.aparte(id, "Cambios aparte.\r\n".encode("utf-8"))
        ok(r[0] == BIEN and os.path.exists(aparte), "APARTE deja los cambios en %%APPDATA%%\\Bloc (%s)" % r[2])
        seleccionar(otra_txt)
        cuatro = Cliente(tubo)
        _, id_cuatro, _ = cuatro.sesion_libre(yo, otra_txt)
        seleccionar(nota)
        r = c.pedir(ABRIR, struct.pack("<I", id))
        ok(r[0] == BIEN, "ABRIR abre un Bloc normal (%s)" % r[2])
        r = c.pedir(ABRIR, struct.pack("<I", id))
        ok(r[0] == NO_SE_PUEDE and r[2] == "deprisa", "otro ABRIR en el mismo segundo no abre otro Bloc (%s)" % r[2])
        seleccionar(otra_txt)
        r = cuatro.pedir(ABRIR, struct.pack("<I", id_cuatro))
        ok(r[0] == NO_SE_PUEDE and r[2] == "deprisa", "ni desde otra sesión: el tope de ABRIR es de toda la guardia (%s)" % r[2])
        seleccionar(nota)
        cuatro.pedir(SOLTAR)
        cuatro.cerrar()
        p = pregunta_bloc(esc)
        ok(p is not None, "Bloc pregunta antes de cargar los cambios aparte de la vista")
        if p:
            recuperar = u32.GetDlgItem(p, RECUPERAR)
            ok(not u32.IsWindowEnabled(recuperar) and u32.GetWindowLongW(recuperar, -16) & 0xF == 1,   # GWL_STYLE, BS_DEFPUSHBUTTON
               "Recuperar es el de por defecto, pero apagado el primer segundo")
            u32.PostMessageW(p, WM_COMMAND, RECUPERAR, 0)
            time.sleep(0.3)
            ok(u32.IsWindow(p), "un Recuperar en ese segundo no carga nada")
            time.sleep(0.9)
            u32.PostMessageW(p, WM_COMMAND, RECUPERAR, 0)
        esperado = "*%s - Bloc" % os.path.basename(nota)
        fin = time.time() + 10
        while time.time() < fin and esperado not in titulos(esc):
            time.sleep(0.1)
        ok(esperado in titulos(esc), "y con Recuperar los enseña sin guardar (%s)" % titulos(esc))
        r = c.aparte(id)
        ok(r[0] == BIEN and not os.path.exists(aparte), "y sin bytes, los borra")
        c.aparte(id, "Para descartar.\r\n".encode("utf-8"))
        time.sleep(1.1)
        c.pedir(ABRIR, struct.pack("<I", id))
        p = pregunta_bloc(esc)
        if p:
            u32.PostMessageW(p, WM_COMMAND, DESCARTAR, 0)
        fin = time.time() + 5
        while os.path.exists(aparte) and time.time() < fin:
            time.sleep(0.1)
        ok(p is not None and not os.path.exists(aparte), "con Descartar, Bloc borra los cambios aparte")

        seleccionar(os.path.join(docs, "otra.txt"))
        time.sleep(1.1)
        r = c.pedir(ABRIR, struct.pack("<I", id))
        ok(r[0] == SOLO_VER and r[2] == "selección", "ABRIR, si ya no está seleccionado, no abre nada (%s)" % r[2])
        r = c.aparte(id, "Al irse a otro archivo.\r\n".encode("utf-8"))
        ok(r[0] == BIEN and os.path.exists(aparte), "APARTE sin la selección vale si la copia es de esta sesión: la vista ya se ha ido a otro (%s)" % r[2])
        r = c.aparte(id)
        ok(r[0] == BIEN and not os.path.exists(aparte), "y lo mismo para borrarla")
        seleccionar(nota)

        # Lo escrito antes de la primera copia, al irse a otro archivo: sin copia de antes, la sesión la da por suya.
        suelto = os.path.join(docs, "suelto.txt")
        seleccionar(suelto)
        cinco = Cliente(tubo)
        codigo, id_cinco, _ = cinco.sesion(yo, suelto)
        seleccionar(nota)
        r = cinco.aparte(id_cinco, "Escrito antes de la primera copia.\r\n".encode("utf-8"))
        copia_suelto = os.path.join(bloc, "aparte-%016x.bloc" % huella_ruta(suelto))
        ok(codigo == BIEN and r[0] == BIEN and os.path.exists(copia_suelto), "SESION, otra selección y APARTE con bytes: bien, y deja la copia (%s)" % r[2])
        cinco.aparte(id_cinco)
        cinco.pedir(SOLTAR)
        cinco.cerrar()

        # Con integridad baja, como la vista previa de verdad.
        bajo = os.path.join(docs, "bajo.txt")
        seleccionar(bajo)
        orden = '"%s" -I "%s" --hijo "%s" "%s"' % (sys.executable, os.path.abspath(__file__), tubo, bajo)
        h, hecho = en_hilo(con_integridad_baja, orden, entorno)
        d = esperar_dialogo(esc, 20)
        if d:
            time.sleep(1.15)
            u32.PostMessageW(d, WM_COMMAND, IDOK, 0)
        h.join(30)
        with open(bajo, encoding="utf-8") as f:
            ok(hecho.get("r") == 0 and f.read().startswith("Desde la vista"), "un cliente de integridad baja guarda (código %s)" % hecho.get("r"))

        r = c.pedir(SOLTAR)
        ok(r[0] == BIEN, "SOLTAR acaba la sesión")
        try:
            c.pedir(SESION)
            ok(False, "y la tubería se cierra")
        except (EOFError, OSError):
            ok(True, "y la tubería se cierra")
        c.cerrar()

        # Lo confirmado vale para toda la guardia, no solo para la sesión que lo confirmó.
        seleccionar(nota)
        luego = Cliente(tubo)
        codigo, id4, _ = luego.sesion_libre(yo, nota)
        h, hecho = en_hilo(luego.guardar, id4, "Una nota.\r\nDesde otra sesión.\r\n".encode("utf-8"))
        h.join(5)
        ok(codigo == BIEN and hecho.get("r", (None,))[0] == BIEN and not dialogos(esc), "otra sesión con un archivo ya confirmado guarda sin preguntar")
        ok(os.path.exists(os.path.join(bloc, "confirmados-%d" % guardia.pid)), "lo confirmado está en confirmados-<pid de la guardia>")
        for x in dialogos(esc):
            u32.PostMessageW(x, WM_COMMAND, IDCANCEL, 0)
        h.join(5)

        # Cambios aparte de antes: la sesión que ya los escribía sigue; otra nueva se entera.
        r = luego.aparte(id4, "Sin guardar de antes.\r\n".encode("utf-8"))
        ok(r[0] == BIEN and os.path.exists(aparte), "APARTE deja una copia (%s)" % r[2])
        luego.pedir(SOLTAR)
        luego.cerrar()
        sigue = Cliente(tubo)
        r = sigue.sesion_libre(yo, nota, ya_editaba=True)
        ok(r[0] == BIEN, "al volver a pedir la sesión la vista que ya editaba no recibe MIOS_VIEJOS (%d %s)" % r[::2])
        sigue.pedir(SOLTAR)
        sigue.cerrar()
        nueva = Cliente(tubo)
        codigo, id5, que = nueva.sesion_libre(yo, nota)
        ok(codigo == MIOS_VIEJOS and id5 != 0, "una vista nueva con cambios aparte de antes recibe MIOS_VIEJOS y un identificador (%d %s)" % (codigo, que))
        seleccionar(otra_txt)
        r = nueva.aparte(id5, "Encima de la de antes.\r\n".encode("utf-8"))
        ok(r[0] == SOLO_VER and r[2] == "selección", "esa copia no es suya: sin la selección, APARTE no la toca (%s)" % r[2])
        seleccionar(nota)
        r = nueva.aparte(id5)
        ok(r[0] == BIEN and not os.path.exists(aparte), "y al descartarlos, APARTE sin bytes los borra")

        # APARTE admite hasta 2 MB; un mensaje más largo no vale, pero la sesión sigue.
        r = nueva.aparte(id5, b"y" * (TOPE + TOPE // 2))
        ok(r[0] == BIEN and os.path.exists(aparte), "APARTE de 1,5 MB: bien (%s)" % r[2])
        nueva.aparte(id5)
        r = nueva.pedir(APARTE, struct.pack("<I", id5) + b"z" * (3 << 20))
        ok(r[0] == NO_VALE and r[2] == "largo", "un mensaje de 3 MB: no vale (%s)" % r[2])
        r = nueva.pedir(SOLTAR)
        ok(r[0] == BIEN, "y la sesión sigue")
        nueva.cerrar()

        # Como mucho 16 sesiones a la vez.
        muchas, sirven = [], 0
        for _ in range(20):
            try:
                x = Cliente(tubo)
                muchas.append(x)
                sirven += x.pedir(9)[0] == NO_VALE
            except (EOFError, OSError):
                pass
        ok(0 < sirven <= 16 and sirven < 20, "de 20 conexiones, como mucho 16 sesiones (%d)" % sirven)
        for x in muchas:
            x.cerrar()
        fin = time.time() + 5
        vale = False
        while not vale and time.time() < fin:
            try:
                x = Cliente(tubo)
                vale = x.pedir(9)[0] == NO_VALE
                x.cerrar()
            except (EOFError, OSError):
                time.sleep(0.2)
        ok(vale, "al cerrarlas, otra conexión vuelve a tener sesión")

        # Si la vista se va con la confirmación abierta, la confirmación se cancela sola y no se escribe nada.
        seleccionar(nota)
        ido = Cliente(tubo)
        codigo, id3, _ = ido.sesion(yo, nota)
        with open(nota, "rb") as f:
            antes = f.read()
        m = bytes([GUARDAR]) + struct.pack("<IB", id3, 1) + b"Ya no hay vista.\r\n"
        ido.f.write(struct.pack("<I", len(m)) + m)
        d = esperar_dialogo(esc)
        ido.cerrar()
        fin = time.time() + 5
        while d and dialogos(esc) and time.time() < fin:
            time.sleep(0.1)
        with open(nota, "rb") as f:
            ok(codigo == BIEN and d is not None and not dialogos(esc) and f.read() == antes,
               "si la vista cierra la tubería con la confirmación abierta, se cancela sola y no escribe")

        nombre = "Local\\Bloc.Guardia.Cerrar.%016x" % huella(RAIZ.encode("utf-8"))
        aviso = k32.OpenEventW(0x2, False, nombre)
        ok(bool(aviso), "el aviso para cerrarla existe (%s)" % nombre)
        if aviso:
            k32.SetEvent(aviso)
            k32.CloseHandle(aviso)
        ok(k32.WaitForSingleObject(guardia.hProcess, 5000) == 0, "con el aviso, la guardia se cierra")
        ok(valor("Guardia") is None, "y quita su tubería del registro")
    finally:
        k32.TerminateProcess(guardia.hProcess, 0)
        subprocess.run(["powershell", "-NoProfile", "-Command",
                        "Get-Process Bloc -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq '%s' } | Stop-Process -Force" % exe], capture_output=True)
        adv.RegDeleteTreeW.argtypes = [w.HKEY, w.LPCWSTR]
        adv.RegDeleteTreeW(winreg.HKEY_CURRENT_USER, RAIZ)
        u32.CloseDesktop(esc)
        time.sleep(0.5)
        os.chmod(os.path.join(docs, "fija.txt"), 0o666)
        shutil.rmtree(caja, ignore_errors=True)
    print("\nTodo bien." if not fallos else "\n%d fallos." % fallos)
    return fallos


if sys.argv[1] == "--hijo":
    sys.exit(hijo(sys.argv[2], sys.argv[3]))
sys.exit(padre(sys.argv[1], sys.argv[2]))
