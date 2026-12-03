"""La vista previa del Explorador decide Markdown o texto por la extensión del archivo, no por la clase con la que se
pide (L4): un .md sale igual por la clase de texto (la que va bajo Applications\\Bloc.exe y Bloc.Texto) que por la de
Markdown (Bloc.Markdown), y un .json con el mismo contenido, como texto por las dos.

Hace de Explorador en un escritorio oculto: arranca «Bloc.exe -Embedding» allí (con su configuración y su tema, sin
tocar los del usuario), le pide la vista previa por COM y compara capturas. Se pasa desde el panel Terminal: la activación
COM no sale del contenedor de las herramientas. Uso: python prueba_vista.py <Bloc.exe> <carpeta de trabajo>"""
import ctypes
import os
import shutil
import subprocess
import sys
import threading
import time
import winreg
from ctypes import wintypes as w

exe, dir = sys.argv[1:3]
k32, u32, g32, ole = ctypes.windll.kernel32, ctypes.windll.user32, ctypes.windll.gdi32, ctypes.windll.ole32
caja = os.path.join(dir, "caja-vista")
shutil.rmtree(caja, ignore_errors=True)
os.makedirs(os.path.join(caja, "AppData"))
os.environ.update(APPDATA=os.path.join(caja, "AppData"), BLOC_INI=os.path.join(caja, "bloc.ini"), BLOC_NOCHE="0")
TEXTO = "# Título\r\n\r\nUn párrafo con **negrita** y `código`.\r\n\r\n| a | b |\r\n|---|---|\r\n| 1 | 2 |\r\n"
for ext in ("md", "json"):
    with open(os.path.join(caja, "igual." + ext), "w", encoding="utf-8", newline="") as f:
        f.write(TEXTO)


class GUID(ctypes.Structure):
    _fields_ = [("a", ctypes.c_uint32), ("b", ctypes.c_uint16), ("c", ctypes.c_uint16), ("d", ctypes.c_ubyte * 8)]


def guid(s):
    g = GUID()
    ole.CLSIDFromString(ctypes.c_wchar_p(s), ctypes.byref(g))
    return g


CLSID_TEXTO, CLSID_MD = guid("{ABEA560F-4304-4504-946A-22EBDA55A847}"), guid("{59237A87-8A0C-4A53-A263-DCC05BFC7936}")
IID_INICIAR, IID_VISTA = guid("{b824b49d-22ac-4161-ac8a-9916e8fa3f7f}"), guid("{8895b1c6-b41f-4c1c-a562-0d564250836f}")


class SI(ctypes.Structure):
    _fields_ = [("cb", w.DWORD), ("r", w.LPWSTR), ("lpDesktop", w.LPWSTR), ("t", w.LPWSTR)] + \
        [(n, w.DWORD) for n in "abcdefgh"] + [("s", w.WORD), ("c", w.WORD), ("p", ctypes.c_void_p), ("i", w.HANDLE), ("o", w.HANDLE), ("e", w.HANDLE)]


class PI(ctypes.Structure):
    _fields_ = [("hProcess", w.HANDLE), ("hThread", w.HANDLE), ("pid", w.DWORD), ("tid", w.DWORD)]


ENUM = ctypes.WINFUNCTYPE(w.BOOL, w.HWND, w.LPARAM)
u32.EnumChildWindows.argtypes = [w.HWND, ENUM, w.LPARAM]
u32.CreateDesktopW.restype = w.HANDLE
u32.CreateWindowExW.restype = w.HWND
u32.CreateWindowExW.argtypes = [w.DWORD, w.LPCWSTR, w.LPCWSTR, w.DWORD, ctypes.c_int, ctypes.c_int, ctypes.c_int, ctypes.c_int,
                                w.HWND, w.HANDLE, w.HANDLE, ctypes.c_void_p]
u32.GetDC.restype = g32.CreateCompatibleDC.restype = w.HDC
u32.SendMessageW.argtypes, u32.SendMessageW.restype = [w.HWND, w.UINT, w.WPARAM, w.LPARAM], w.LPARAM
u32.GetDC.argtypes = [w.HWND]
u32.ReleaseDC.argtypes = [w.HWND, w.HDC]
u32.RedrawWindow.argtypes = [w.HWND, ctypes.c_void_p, ctypes.c_void_p, w.UINT]
g32.CreateCompatibleBitmap.restype = g32.SelectObject.restype = w.HANDLE
g32.CreateCompatibleDC.argtypes = [w.HDC]
g32.CreateCompatibleBitmap.argtypes = [w.HDC, ctypes.c_int, ctypes.c_int]
g32.SelectObject.argtypes = [w.HDC, w.HANDLE]
g32.BitBlt.argtypes = [w.HDC, ctypes.c_int, ctypes.c_int, ctypes.c_int, ctypes.c_int, w.HDC, ctypes.c_int, ctypes.c_int, w.DWORD]
g32.GetDIBits.argtypes = [w.HDC, w.HANDLE, w.UINT, w.UINT, ctypes.c_void_p, ctypes.c_void_p, w.UINT]
g32.DeleteObject.argtypes = [w.HANDLE]
g32.DeleteDC.argtypes = [w.HDC]
ctypes.windll.shlwapi.SHCreateStreamOnFileEx.argtypes = [w.LPCWSTR, w.DWORD, w.DWORD, w.BOOL, ctypes.c_void_p, ctypes.POINTER(ctypes.c_void_p)]
u32.PostMessageW.argtypes = [w.HWND, w.UINT, w.WPARAM, w.LPARAM]
u32.GetWindowThreadProcessId.argtypes = [w.HWND, ctypes.c_void_p]
for f, res, args in ((u32.OpenClipboard, w.BOOL, [w.HWND]), (u32.GetClipboardData, ctypes.c_void_p, [w.UINT]),
                     (u32.GetClipboardSequenceNumber, w.DWORD, []), (k32.GlobalLock, ctypes.c_void_p, [ctypes.c_void_p]),
                     (k32.GlobalUnlock, w.BOOL, [ctypes.c_void_p]), (u32.CreateWindowStationW, w.HANDLE, [w.LPCWSTR, w.DWORD, w.DWORD, ctypes.c_void_p]),
                     (u32.GetProcessWindowStation, w.HANDLE, []), (u32.SetProcessWindowStation, w.BOOL, [w.HANDLE]),
                     (u32.GetUserObjectInformationW, w.BOOL, [w.HANDLE, ctypes.c_int, ctypes.c_void_p, w.DWORD, ctypes.c_void_p]),
                     (u32.EnumDesktopWindows, w.BOOL, [w.HANDLE, ENUM, w.LPARAM]), (u32.GetThreadDesktop, w.HANDLE, [w.DWORD]),
                     (u32.GetDlgItem, w.HWND, [w.HWND, ctypes.c_int]), (k32.OpenEventW, w.HANDLE, [w.DWORD, w.BOOL, w.LPCWSTR]),
                     (k32.SetEvent, w.BOOL, [w.HANDLE]), (k32.CloseHandle, w.BOOL, [w.HANDLE]), (u32.GetWindowLongW, w.LONG, [w.HWND, ctypes.c_int]),
                     (u32.GetDlgCtrlID, ctypes.c_int, [w.HWND]),
                     (ctypes.windll.advapi32.RegDeleteTreeW, ctypes.c_long, [w.HKEY, w.LPCWSTR])):
    f.restype, f.argtypes = res, args
ESC, ANCHO, ALTO = "BlocVista", 640, 400
# La clave de registro de las pruebas de editar (BLOC_REGISTRO): ni la guardia ni la vista tocan la de verdad.
RAIZ = r"Software\BlocPruebasVista"
SOLO_VER = "Solo lectura: para editar aquí, marca «Editar en la vista previa» en Opciones"
fallos = 0


def ok(bien, que):
    global fallos
    fallos += not bien
    print(("ok    " if bien else "FALLO ") + que, flush=True)


def huella(b):
    """FNV-1a de 64 bits, como guardia::huella."""
    h = 0xCBF29CE484222325
    for x in b:
        h = ((h ^ x) * 0x100000001B3) & 0xFFFFFFFFFFFFFFFF
    return h


def guardia_puesta():
    """La tubería que publica la guardia de prueba en su clave."""
    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, RAIZ + r"\Software\Bloc") as k:
            return winreg.QueryValueEx(k, "Guardia")[0]
    except OSError:
        return None


def confirmacion(segundos=10):
    """La confirmación de la guardia en este escritorio: «Bloc», con el control de las líneas (22)."""
    esc, fin = u32.GetThreadDesktop(k32.GetCurrentThreadId()), time.time() + segundos
    encontrados = []

    def cada(h, _):
        clase, titulo = ctypes.create_unicode_buffer(64), ctypes.create_unicode_buffer(64)
        u32.GetClassNameW(h, clase, 64)
        u32.GetWindowTextW(h, titulo, 64)
        # El estilo y no IsWindowVisible: en la estación de ventanas aparte el escritorio no cuenta como visible.
        if clase.value == "#32770" and titulo.value == "Bloc" and u32.GetWindowLongW(h, -16) & 0x10000000 and u32.GetDlgItem(h, 22):
            encontrados.append(h)
        return True
    while not encontrados and time.time() < fin:
        bombear(0.05)
        u32.EnumDesktopWindows(esc, ENUM(cada), 0)
    return encontrados[0] if encontrados else None


def metodo(p, n, *tipos):
    """El método n de la interfaz p (sus primeros argumentos, el propio p)."""
    tabla = ctypes.cast(ctypes.cast(p, ctypes.POINTER(ctypes.c_void_p))[0], ctypes.POINTER(ctypes.c_void_p))
    return ctypes.WINFUNCTYPE(ctypes.c_long, ctypes.c_void_p, *tipos)(tabla[n])


def bombear(segundos):
    m, fin = w.MSG(), time.time() + segundos
    while time.time() < fin:
        while u32.PeekMessageW(ctypes.byref(m), None, 0, 0, 1):
            u32.TranslateMessage(ctypes.byref(m)); u32.DispatchMessageW(ctypes.byref(m))
        time.sleep(0.01)


def foto(h):
    u32.RedrawWindow(h, None, None, 0x100 | 0x80)   # RDW_UPDATENOW | RDW_ALLCHILDREN
    dc = u32.GetDC(h)
    m = g32.CreateCompatibleDC(dc)
    b = g32.CreateCompatibleBitmap(dc, ANCHO, ALTO)
    viejo = g32.SelectObject(m, b)
    g32.BitBlt(m, 0, 0, ANCHO, ALTO, dc, 0, 0, 0x00CC0020)
    datos = ctypes.create_string_buffer(ANCHO * ALTO * 4)
    bi = (ctypes.c_uint32 * 10)(40, ANCHO, (-ALTO) & 0xFFFFFFFF, 1 | (32 << 16), 0, 0, 0, 0, 0, 0)
    g32.GetDIBits(m, b, 0, ALTO, datos, bi, 0)
    g32.SelectObject(m, viejo); g32.DeleteObject(b); g32.DeleteDC(m); u32.ReleaseDC(h, dc)
    return datos.raw


def vista(clsid, archivo):
    """La captura de la vista previa de `archivo` pedida por esa clase, y si la sirvió el Bloc arrancado aquí."""
    si = SI(); si.cb = ctypes.sizeof(SI); si.lpDesktop = ESC; pi = PI()
    k32.CreateProcessW(None, ctypes.create_unicode_buffer('"%s" -Embedding' % exe), None, None, False, 0, None, None, ctypes.byref(si), ctypes.byref(pi))
    time.sleep(1.5)   # que ofrezca sus clases antes de pedirlas: así no arranca el Bloc instalado
    host = u32.CreateWindowExW(0, "STATIC", "vista", 0x10000000 | 0x02000000, 0, 0, ANCHO, ALTO, None, None, None, None)   # WS_VISIBLE | WS_CLIPCHILDREN
    iniciar, flujo, previa = ctypes.c_void_p(), ctypes.c_void_p(), ctypes.c_void_p()
    r = ole.CoCreateInstance(ctypes.byref(clsid), None, 4, ctypes.byref(IID_INICIAR), ctypes.byref(iniciar))   # CLSCTX_LOCAL_SERVER
    datos, mio = None, False
    if r == 0:
        ctypes.windll.shlwapi.SHCreateStreamOnFileEx(os.path.join(caja, archivo), 0, 0, False, None, ctypes.byref(flujo))
        metodo(iniciar, 3, ctypes.c_void_p, w.DWORD)(iniciar, flujo, 0)
        metodo(iniciar, 0, ctypes.c_void_p, ctypes.c_void_p)(iniciar, ctypes.byref(IID_VISTA), ctypes.byref(previa))
        rect = w.RECT(0, 0, ANCHO, ALTO)
        metodo(previa, 3, w.HWND, ctypes.c_void_p)(previa, host, ctypes.byref(rect))
        metodo(previa, 5)(previa)
        bombear(1.5)
        hijos = []
        u32.EnumChildWindows(host, ENUM(lambda x, _: hijos.append(x) or True), 0)
        pid = w.DWORD()
        mio = any(u32.GetWindowThreadProcessId(x, ctypes.byref(pid)) and pid.value == pi.pid for x in hijos)
        datos = foto(host)
        metodo(previa, 6)(previa)   # Unload
        for p in (previa, flujo, iniciar):
            if p:
                metodo(p, 2)(p)
    u32.DestroyWindow(host)
    k32.TerminateProcess(pi.hProcess, 0)
    k32.WaitForSingleObject(pi.hProcess, 5000)
    return r, mio, datos


def tamano():
    """M0 (1.3.2): cambiar el tamaño no hace esperar al Explorador (cada SetRect vuelve enseguida, también con un .md de
    1 MB) y la vista acaba con el último tamaño."""
    trozo = "## Apartado\r\n\r\nUn párrafo con **negrita** y `código` que sigue un rato.\r\n\r\n| a | b |\r\n|---|---|\r\n| 1 | 2 |\r\n\r\n"
    with open(os.path.join(caja, "grande.md"), "w", encoding="utf-8", newline="") as f:
        f.write(trozo * ((1 << 20) // len(trozo.encode("utf-8"))))
    si = SI(); si.cb = ctypes.sizeof(SI); si.lpDesktop = ESC; pi = PI()
    k32.CreateProcessW(None, ctypes.create_unicode_buffer('"%s" -Embedding' % exe), None, None, False, 0, None, None, ctypes.byref(si), ctypes.byref(pi))
    time.sleep(1.5)
    host = u32.CreateWindowExW(0, "STATIC", "vista", 0x10000000 | 0x02000000, 0, 0, 900, 600, None, None, None, None)
    iniciar, flujo, previa = ctypes.c_void_p(), ctypes.c_void_p(), ctypes.c_void_p()
    ole.CoCreateInstance(ctypes.byref(CLSID_MD), None, 4, ctypes.byref(IID_INICIAR), ctypes.byref(iniciar))
    ctypes.windll.shlwapi.SHCreateStreamOnFileEx(os.path.join(caja, "grande.md"), 0, 0, False, None, ctypes.byref(flujo))
    metodo(iniciar, 3, ctypes.c_void_p, w.DWORD)(iniciar, flujo, 0)
    metodo(iniciar, 0, ctypes.c_void_p, ctypes.c_void_p)(iniciar, ctypes.byref(IID_VISTA), ctypes.byref(previa))
    rect = w.RECT(0, 0, 900, 600)
    metodo(previa, 3, w.HWND, ctypes.c_void_p)(previa, host, ctypes.byref(rect))
    metodo(previa, 5)(previa)
    bombear(2)
    peor = 0.0
    for k in range(20):
        rect = w.RECT(0, 0, 880 - k * 15, 600)
        t = time.perf_counter()
        metodo(previa, 4, ctypes.c_void_p)(previa, ctypes.byref(rect))
        peor = max(peor, (time.perf_counter() - t) * 1000)
        bombear(0.016)
    hijos = []
    u32.EnumChildWindows(host, ENUM(lambda x, _: hijos.append(x) or True), 0)
    puesto, fin = w.RECT(), time.time() + 3
    while hijos and time.time() < fin:
        u32.GetWindowRect(hijos[0], ctypes.byref(puesto))
        if puesto.right - puesto.left == rect.right:
            break
        bombear(0.01)
    ok(peor < 30, "con un .md de 1 MB, cada cambio de tamaño vuelve enseguida al Explorador (el peor, %.0f ms)" % peor)
    ok(bool(hijos) and puesto.right - puesto.left == rect.right, "y la vista acaba con el último tamaño")
    metodo(previa, 6)(previa)
    for p in (previa, flujo, iniciar):
        if p:
            metodo(p, 2)(p)
    u32.DestroyWindow(host)
    k32.TerminateProcess(pi.hProcess, 0)
    k32.WaitForSingleObject(pi.hProcess, 5000)


def texto_grande():
    """M0 (1.3.4): un .txt de casi 1 MB (el tope de la vista) sale enseguida (el principio) y el resto llega a trozos sin hacer esperar a los
    cambios de tamaño, hasta quedar entero."""
    lineas = "".join("Línea %d de un registro largo, con algo de texto para que ocupe.\r\n" % i for i in range(14000))
    lineas += "FIN DEL ARCHIVO"
    with open(os.path.join(caja, "grande.txt"), "w", encoding="utf-8", newline="") as f:
        f.write(lineas)
    si = SI(); si.cb = ctypes.sizeof(SI); si.lpDesktop = ESC; pi = PI()
    k32.CreateProcessW(None, ctypes.create_unicode_buffer('"%s" -Embedding' % exe), None, None, False, 0, None, None, ctypes.byref(si), ctypes.byref(pi))
    time.sleep(1.5)
    host = u32.CreateWindowExW(0, "STATIC", "vista", 0x10000000 | 0x02000000, 0, 0, 900, 600, None, None, None, None)
    iniciar, flujo, previa = ctypes.c_void_p(), ctypes.c_void_p(), ctypes.c_void_p()
    ole.CoCreateInstance(ctypes.byref(CLSID_TEXTO), None, 4, ctypes.byref(IID_INICIAR), ctypes.byref(iniciar))
    ctypes.windll.shlwapi.SHCreateStreamOnFileEx(os.path.join(caja, "grande.txt"), 0, 0, False, None, ctypes.byref(flujo))
    metodo(iniciar, 3, ctypes.c_void_p, w.DWORD)(iniciar, flujo, 0)
    metodo(iniciar, 0, ctypes.c_void_p, ctypes.c_void_p)(iniciar, ctypes.byref(IID_VISTA), ctypes.byref(previa))
    rect = w.RECT(0, 0, 900, 600)
    metodo(previa, 3, w.HWND, ctypes.c_void_p)(previa, host, ctypes.byref(rect))
    t = time.perf_counter()
    metodo(previa, 5)(previa)
    abrir = (time.perf_counter() - t) * 1000
    peor = 0.0
    for k in range(20):
        rect = w.RECT(0, 0, 880 - k * 15, 600)
        t = time.perf_counter()
        metodo(previa, 4, ctypes.c_void_p)(previa, ctypes.byref(rect))
        peor = max(peor, (time.perf_counter() - t) * 1000)
        bombear(0.016)
    def es_texto(x):
        b = ctypes.create_unicode_buffer(64)
        u32.GetClassNameW(x, b, 64)
        return "RICHEDIT" in b.value.upper()
    cajas = []
    u32.EnumChildWindows(host, ENUM(lambda x, _: (cajas.append(x) if es_texto(x) else None) or True), 0)
    leido, fin = "", time.time() + 5
    while cajas and time.time() < fin and not leido.endswith("FIN DEL ARCHIVO"):
        bombear(0.1)
        n = u32.SendMessageW(cajas[0], 0x0E, 0, 0)   # WM_GETTEXTLENGTH
        b = ctypes.create_unicode_buffer(n + 1)
        u32.SendMessageW(cajas[0], 0x0D, n + 1, ctypes.addressof(b))   # WM_GETTEXT
        leido = b.value
    ok(abrir < 80, "un .txt de 1 MB se enseña enseguida (%.0f ms)" % abrir)
    ok(peor < 30, "y mientras llega el resto, cada cambio de tamaño vuelve enseguida (el peor, %.0f ms)" % peor)
    ok(leido.replace("\r\n", "\r") == lineas.replace("\r\n", "\r"), "y acaba entero y en orden (%d de %d caracteres)" % (len(leido), len(lineas)))
    metodo(previa, 6)(previa)
    for p in (previa, flujo, iniciar):
        if p:
            metodo(p, 2)(p)
    u32.DestroyWindow(host)
    k32.TerminateProcess(pi.hProcess, 0)
    k32.WaitForSingleObject(pi.hProcess, 5000)


def seleccionar(escritorio, copiar, editar=False):
    """V0 (1.5): en la vista previa se selecciona sin errores con clic y Mayús+clic, con doble clic, con Mayús y las
    flechas y con Ctrl+A, y Ctrl+C copia lo seleccionado. Lo de copiar solo con copiar: en el escritorio oculto de siempre
    el portapapeles es el de quien usa el PC, y no se toca. Sin guardia, escribir no cambia nada y sale la línea de solo
    lectura. Con `editar`, una guardia de prueba en el mismo escritorio: una letra pasa la vista a editar, lo de
    seleccionar se repite así, y Ctrl+S con Guardar deja el archivo en disco."""
    palabra = "Supercalifragilisticoexpialidoso"
    texto = palabra + " y más texto en la primera línea\r\nSegunda línea con algo\r\nTercera línea\r\n"
    ruta = os.path.join(caja, "sel.txt")
    with open(ruta, "w", encoding="utf-8", newline="") as f:
        f.write(texto)
    # La guardia no escribe nada de la carpeta temporal ni de LocalAppData: las de la caja.
    for d in ("Temp", "Local"):
        os.makedirs(os.path.join(caja, d), exist_ok=True)
    os.environ.update(BLOC_REGISTRO=RAIZ, BLOC_IDIOMA="0A", TEMP=os.path.join(caja, "Temp"), TMP=os.path.join(caja, "Temp"),
                      LOCALAPPDATA=os.path.join(caja, "Local"), BLOC_GUARDIA_PRUEBA=os.path.join(caja, "gancho.txt"))
    guardia = None
    if editar:
        with winreg.CreateKey(winreg.HKEY_CURRENT_USER, RAIZ + r"\Software\Bloc") as k:
            winreg.SetValueEx(k, "Vista", 0, winreg.REG_SZ, ".txt .md")
        with open(os.environ["BLOC_GUARDIA_PRUEBA"], "w", encoding="utf-8") as f:
            f.write(ruta)
        si = SI(); si.cb = ctypes.sizeof(SI); si.lpDesktop = escritorio; guardia = PI()
        k32.CreateProcessW(None, ctypes.create_unicode_buffer('"%s" /guardia' % exe), None, None, False, 0, None, None, ctypes.byref(si), ctypes.byref(guardia))
        fin = time.time() + 10
        while not guardia_puesta() and time.time() < fin:
            time.sleep(0.1)
        ok(bool(guardia_puesta()), "la guardia de prueba está en marcha")
    si = SI(); si.cb = ctypes.sizeof(SI); si.lpDesktop = escritorio; pi = PI()
    k32.CreateProcessW(None, ctypes.create_unicode_buffer('"%s" -Embedding' % exe), None, None, False, 0, None, None, ctypes.byref(si), ctypes.byref(pi))
    time.sleep(1.5)
    host = u32.CreateWindowExW(0, "STATIC", "vista", 0x10000000 | 0x02000000, 0, 0, ANCHO, ALTO, None, None, None, None)
    iniciar, flujo, previa = ctypes.c_void_p(), ctypes.c_void_p(), ctypes.c_void_p()
    ole.CoCreateInstance(ctypes.byref(CLSID_TEXTO), None, 4, ctypes.byref(IID_INICIAR), ctypes.byref(iniciar))
    ctypes.windll.shlwapi.SHCreateStreamOnFileEx(os.path.join(caja, "sel.txt"), 0, 0, False, None, ctypes.byref(flujo))
    metodo(iniciar, 3, ctypes.c_void_p, w.DWORD)(iniciar, flujo, 0)
    metodo(iniciar, 0, ctypes.c_void_p, ctypes.c_void_p)(iniciar, ctypes.byref(IID_VISTA), ctypes.byref(previa))
    rect = w.RECT(0, 0, ANCHO, ALTO)
    metodo(previa, 3, w.HWND, ctypes.c_void_p)(previa, host, ctypes.byref(rect))
    metodo(previa, 5)(previa)
    bombear(1.5)
    if editar:
        # El flujo de aquí tendría abierto el archivo al guardar; la vista ya ha soltado el suyo.
        metodo(flujo, 2)(flujo)
        flujo = ctypes.c_void_p()
    cajas = []

    def es_texto(x):
        b = ctypes.create_unicode_buffer(64)
        u32.GetClassNameW(x, b, 64)
        return "RICHEDIT" in b.value.upper()
    u32.EnumChildWindows(host, ENUM(lambda x, _: (cajas.append(x) if es_texto(x) else None) or True), 0)
    ok(bool(cajas), "la vista de un .txt tiene su caja de texto")
    if cajas:
        e = cajas[0]

        def leer():
            n = u32.SendMessageW(e, 0x0E, 0, 0)   # WM_GETTEXTLENGTH
            b = ctypes.create_unicode_buffer(n + 1)
            u32.SendMessageW(e, 0x0D, n + 1, ctypes.addressof(b))   # WM_GETTEXT
            return b.value
        contenido = leer()

        def sel():
            r = u32.SendMessageW(e, 0xB0, 0, 0) & 0xFFFFFFFF   # EM_GETSEL: las dos posiciones en uno
            return r & 0xFFFF, r >> 16

        def con(pulsadas, mensajes):
            # Bloc y su caja miran Mayús y Ctrl con GetKeyState: se comparte el estado del teclado con su hilo, se pulsan
            # y los mensajes van a su cola.
            yo, suyo = k32.GetCurrentThreadId(), u32.GetWindowThreadProcessId(e, None)
            u32.AttachThreadInput(yo, suyo, True)
            estado = (ctypes.c_ubyte * 256)()
            u32.GetKeyboardState(estado)
            for k in pulsadas:
                estado[k] |= 0x80
            u32.SetKeyboardState(estado)
            try:
                for m, wp, lp in mensajes:
                    u32.PostMessageW(e, m, wp, lp)
                bombear(0.3)
                u32.SendMessageW(e, 0, 0, 0)
            finally:
                for k in pulsadas:
                    estado[k] &= 0x7F
                u32.SetKeyboardState(estado)
                u32.AttachThreadInput(yo, suyo, False)

        def raton(*pasos):
            con([], [(m, k, y << 16 | x) for m, k, x, y in pasos])

        def teclas(pulsadas, vk, veces=1):
            lp = u32.MapVirtualKeyW(vk, 0) << 16
            con(pulsadas, [(0x100, vk, lp | 1), (0x101, vk, lp | 0xC0000001)] * veces)

        def escribir_x():
            fin = len(contenido.replace("\r\n", "\r"))
            u32.SendMessageW(e, 0xB1, fin, fin)   # EM_SETSEL: el cursor al final
            con([], [(0x102, ord("x"), 1)])   # WM_CHAR

        if editar:
            escribir_x()
            limite = time.time() + 5
            while not leer().endswith("x") and time.time() < limite:
                bombear(0.1)
            contenido = leer()
            texto += "x"
            ok(contenido.endswith("x"), "con la guardia, una letra pasa la vista a editar y se escribe")
            copia = os.path.join(caja, "aparte-%016x.bloc" % huella(ruta.lower().encode("utf-8")))
            limite = time.time() + 5
            while not os.path.exists(copia) and time.time() < limite:
                bombear(0.1)
            ok(os.path.exists(copia), "a los 2 s de la última tecla, lo escrito queda aparte por si se pierde la vista")
        total = len(contenido.replace("\r\n", "\r"))
        uno = contenido.replace("\r\n", "\r").index("\r")

        # Arrastrar de verdad no se puede imitar: la caja mira el botón físico (GetAsyncKeyState), y moverlo sería tocar
        # el ratón de quien usa el PC. Clic y Mayús+clic pasan por lo mismo de Bloc: pulsar, mover el cursor y soltar.
        def linea_en(y):
            raton((0x201, 1, 60, y), (0x202, 0, 60, y))
            return u32.SendMessageW(e, 0xC9, sel()[0], 0)   # EM_LINEFROMCHAR

        # Dónde cae la última línea se busca a clics: EM_POSFROMCHAR pide un puntero, y la caja está en otro proceso.
        tercera = next((y for y in range(8, ALTO - 10, 4) if linea_en(y) == 2), ALTO - 10)
        abajo = tercera << 16 | 60
        empieza = u32.SendMessageW(e, 0xBB, 2, 0)   # EM_LINEINDEX: donde empieza la tercera línea
        raton((0x201, 1, 60, 8), (0x202, 0, 60, 8))
        con([0x10], [(0x201, 1 | 4, abajo), (0x202, 4, abajo)])   # MK_SHIFT
        a, z = sel()
        ok(0 < a < len(palabra) and z > empieza, "un clic en la primera palabra y Mayús+clic abajo seleccionan hasta la última línea (%d-%d, que empieza en %d)" % (a, z, empieza))
        raton((0x201, 1, 60, 8), (0x202, 0, 60, 8), (0x203, 1, 60, 8), (0x202, 0, 60, 8))
        a, z = sel()
        ok(contenido.replace("\r\n", "\r")[a:z].strip() == palabra, "el doble clic selecciona la palabra (%d-%d)" % (a, z))
        u32.SendMessageW(e, 0xB1, 0, 0)   # EM_SETSEL: el cursor al principio
        teclas([0x10], 0x27, 5)   # Mayús y la flecha derecha
        ok(sel() == (0, 5), "Mayús con la flecha derecha selecciona letra a letra (%d-%d)" % sel())
        teclas([0x10], 0x28)   # Mayús y la flecha abajo
        a, z = sel()
        ok(a == 0 and uno < z, "y con la flecha abajo llega a la segunda línea (%d-%d)" % (a, z))
        teclas([0x11], ord("A"))
        a, z = sel()
        ok(a == 0 and z >= total - 1, "Ctrl+A lo selecciona todo (%d-%d de %d)" % (a, z, total))
        if not copiar:
            print("saltada: copiar (no se ha podido crear la estación de ventanas aparte, y el portapapeles de quien usa el PC no se toca)")
        else:
            antes = u32.GetClipboardSequenceNumber()
            teclas([0x11], ord("C"))
            copiado = None
            if u32.GetClipboardSequenceNumber() != antes and u32.OpenClipboard(None):
                m = u32.GetClipboardData(13)   # CF_UNICODETEXT
                p = k32.GlobalLock(m) if m else None
                copiado = ctypes.wstring_at(p) if p else None
                if p:
                    k32.GlobalUnlock(m)
                u32.CloseClipboard()

            def limpio(t):
                return (t or "").replace("\r\n", "\r").rstrip("\r")
            ok(limpio(copiado) == limpio(texto), "y Ctrl+C lo copia entero (%d caracteres)" % len(copiado or ""))
        if editar:
            teclas([0x11], ord("S"))
            dialogo = confirmacion()
            franja = []

            def leer_franja(x, _):
                b = ctypes.create_unicode_buffer(256)
                u32.GetClassNameW(x, b, 256)
                t = ctypes.create_unicode_buffer(256)
                u32.GetWindowTextW(x, t, 256)
                hijos = []

                def hijo(y, _):
                    c = ctypes.create_unicode_buffer(120)
                    u32.GetWindowTextW(y, c, 120)
                    hijos.append((u32.GetDlgCtrlID(y), c.value[:60]))
                    return True
                if b.value == "#32770":
                    u32.EnumChildWindows(x, ENUM(hijo), 0)
                franja.append((b.value, t.value[:40], bool(u32.IsWindowVisible(x)), hijos))
                return True
            if not dialogo:
                u32.EnumDesktopWindows(u32.GetThreadDesktop(k32.GetCurrentThreadId()), ENUM(leer_franja), 0)
            ok(bool(dialogo), "Ctrl+S pide confirmar a la guardia" + ("" if dialogo else " (en la vista: %s)" % franja))
            if dialogo:
                bombear(1.15)   # el primer segundo, Guardar está apagado
                u32.PostMessageW(dialogo, 0x111, 1, 0)   # WM_COMMAND, IDOK: Guardar

            def en_disco():
                with open(ruta, "rb") as f:
                    return f.read()
            limite = time.time() + 5
            while en_disco() != texto.encode("utf-8") and time.time() < limite:
                bombear(0.1)
            ok(en_disco() == texto.encode("utf-8"), "y con Guardar el archivo queda en disco con lo escrito")
            limite = time.time() + 5
            while os.path.exists(copia) and time.time() < limite:
                bombear(0.1)
            ok(not os.path.exists(copia), "y lo de aparte se borra")
        else:
            escribir_x()
            bombear(1.5)
            lineas = []

            def linea(x, _):
                b = ctypes.create_unicode_buffer(256)
                u32.GetClassNameW(x, b, 256)
                if b.value.upper() == "STATIC" and u32.GetWindowLongW(x, -16) & 0x10000000:   # GWL_STYLE, WS_VISIBLE
                    u32.GetWindowTextW(x, b, 256)
                    lineas.append(b.value)
                return True
            u32.EnumChildWindows(host, ENUM(linea), 0)
            ok(leer() == contenido and SOLO_VER in lineas, "sin guardia, escribir no cambia nada y sale la línea de solo lectura (%s)" % lineas)
    log = os.path.join(caja, "AppData", "Bloc", "errores.log")
    errores = ""
    if os.path.exists(log):
        with open(log, encoding="utf-8", errors="replace") as f:
            errores = f.read()[-300:]
    ok(not errores, "sin errores al seleccionar" + (": " + errores if errores else ""))
    metodo(previa, 6)(previa)
    for p in (previa, flujo, iniciar):
        if p:
            metodo(p, 2)(p)
    u32.DestroyWindow(host)
    k32.TerminateProcess(pi.hProcess, 0)
    k32.WaitForSingleObject(pi.hProcess, 5000)
    if guardia:
        aviso = k32.OpenEventW(0x2, False, "Local\\Bloc.Guardia.Cerrar.%016x" % huella(RAIZ.encode("utf-8")))   # EVENT_MODIFY_STATE
        if aviso:
            k32.SetEvent(aviso)
            k32.CloseHandle(aviso)
        if k32.WaitForSingleObject(guardia.hProcess, 5000):
            k32.TerminateProcess(guardia.hProcess, 0)
        # Sus sesiones son hijas suyas y no acaban con ella si se han quedado esperando una confirmación.
        subprocess.run(["powershell", "-NoProfile", "-Command", "Get-CimInstance Win32_Process | Where-Object { $_.ExecutablePath -eq '%s' -and $_.CommandLine -like '*/guardia-sesion*' } | ForEach-Object { Stop-Process -Id $_.ProcessId -Force }" % exe],
                       capture_output=True, check=False)
    ctypes.windll.advapi32.RegDeleteTreeW(winreg.HKEY_CURRENT_USER, RAIZ)


def aparte():
    """Lo de seleccionar se repite en otro proceso dentro de otra estación de ventanas, que tiene su propio portapapeles:
    su Ctrl+C no llega al de quien usa el PC. False si no se puede."""
    # Con nombre, Windows niega crearla (acceso denegado); sin nombre le pone uno propio («Service-0x0-…$»).
    estacion = u32.CreateWindowStationW(None, 0, 0x37F, None)   # WINSTA_ALL_ACCESS
    if not estacion:
        return False
    nombre = ctypes.create_unicode_buffer(256)
    u32.GetUserObjectInformationW(estacion, 2, nombre, ctypes.sizeof(nombre), None)   # UOI_NAME
    mia = u32.GetProcessWindowStation()
    u32.SetProcessWindowStation(estacion)
    esc = u32.CreateDesktopW("BlocSel", None, None, 0, 0x10000000, None)
    u32.SetProcessWindowStation(mia)
    if not esc or not nombre.value:
        return False
    escritorio = nombre.value + "\\BlocSel"
    otra = os.path.join(dir, "aparte")
    os.makedirs(otra, exist_ok=True)
    salida = os.path.join(otra, "salida.txt")
    orden = '"%s" -I "%s" "%s" "%s" --sel "%s" "%s"' % (sys.executable, os.path.abspath(__file__), exe, otra, salida, escritorio)
    si = SI(); si.cb = ctypes.sizeof(SI); si.lpDesktop = escritorio; pi = PI()
    if not k32.CreateProcessW(None, ctypes.create_unicode_buffer(orden), None, None, False, 0x08000000, None, None, ctypes.byref(si), ctypes.byref(pi)):
        return False
    if k32.WaitForSingleObject(pi.hProcess, 120000):
        k32.TerminateProcess(pi.hProcess, 1)
    codigo = w.DWORD()
    k32.GetExitCodeProcess(pi.hProcess, ctypes.byref(codigo))
    if os.path.exists(salida):
        with open(salida, encoding="utf-8", errors="replace") as f:
            print(f.read(), end="", flush=True)
    global fallos
    if codigo.value < 50:
        fallos += codigo.value
    else:
        ok(False, "la prueba de seleccionar aparte no acabó bien (0x%08X)" % codigo.value)
    shutil.rmtree(otra, ignore_errors=True)
    return True


def trabajo():
    esc = u32.CreateDesktopW(ESC, None, None, 0, 0x10000000, None)
    u32.SetThreadDesktop(esc)
    ole.CoInitializeEx(None, 2)
    fotos = {}
    for nombre, clsid in (("texto", CLSID_TEXTO), ("md", CLSID_MD)):
        for archivo in ("igual.md", "igual.json"):
            r, mio, datos = vista(clsid, archivo)
            ok(r == 0 and mio and datos is not None, "%s por la clase de %s: la sirve este Bloc (0x%08X)" % (archivo, nombre, r & 0xFFFFFFFF))
            fotos[(nombre, archivo)] = datos
    md, json = fotos[("texto", "igual.md")], fotos[("texto", "igual.json")]
    ok(md is not None and md == fotos[("md", "igual.md")], "un .md, igual por la clase de texto que por la de Markdown")
    ok(json is not None and json == fotos[("md", "igual.json")], "un .json, igual por las dos clases")
    ok(md != json, "y el .md con formato, distinto del .json con el mismo texto")
    tamano()
    texto_grande()
    if not aparte():
        seleccionar(ESC, False)
        seleccionar(ESC, False, True)


def solo_seleccionar():
    ole.CoInitializeEx(None, 2)
    seleccionar(sys.argv[5], True)
    seleccionar(sys.argv[5], True, True)


hijo = sys.argv[3:4] == ["--sel"]
if hijo:
    sys.stdout = sys.stderr = open(sys.argv[4], "w", encoding="utf-8")   # noqa: SIM115 (se cierra al salir)
hilo = threading.Thread(target=solo_seleccionar if hijo else trabajo)
hilo.start()
hilo.join()
shutil.rmtree(caja, ignore_errors=True)
if not hijo:
    print("\nTodo bien." if not fallos else "\n%d fallos." % fallos)
sys.exit(fallos)
