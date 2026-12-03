"""V0 (1.5): qué pide de verdad el panel de vista previa del Explorador a la vista de Bloc, y en qué orden.

Un Explorador de verdad (el control ExplorerBrowser de Windows, el mismo panel de vista previa que el Explorador) en un
escritorio oculto, con una extensión y una clase de prueba que solo existen mientras dura: la vista previa de .txt y .md
de quien lo lanza no se toca. Para cada combinación de interfaces que da la copia de Bloc (flujo, elemento, archivo),
selecciona un archivo en una carpeta y otro dentro de un .zip, y apunta lo que pide el panel y con qué ruta.

Toca el registro de verdad (HKCU\\Software\\Classes, solo lo suyo, y lo quita al acabar): se lanza desde el panel
Terminal de la app.
Uso: python sonda_vista.py <Bloc.exe de prueba> <carpeta de trabajo vacía>"""
import ctypes
import ctypes.wintypes as w
import os
import shutil
import subprocess
import sys
import threading
import time
import uuid
import winreg
import zipfile

ole32, u32, shell32, k32 = ctypes.windll.ole32, ctypes.windll.user32, ctypes.windll.shell32, ctypes.windll.kernel32
for f, res, args in (
        (u32.CreateDesktopW, w.HANDLE, [w.LPCWSTR, ctypes.c_void_p, ctypes.c_void_p, w.DWORD, w.DWORD, ctypes.c_void_p]),
        (u32.SetThreadDesktop, w.BOOL, [w.HANDLE]),
        (u32.CreateWindowExW, w.HWND, [w.DWORD, w.LPCWSTR, w.LPCWSTR, w.DWORD, ctypes.c_int, ctypes.c_int, ctypes.c_int,
                                       ctypes.c_int, w.HWND, w.HMENU, w.HINSTANCE, ctypes.c_void_p]),
        (u32.DestroyWindow, w.BOOL, [w.HWND]),
        (u32.PeekMessageW, w.BOOL, [ctypes.c_void_p, w.HWND, w.UINT, w.UINT, w.UINT]),
        (u32.TranslateMessage, w.BOOL, [ctypes.c_void_p]), (u32.DispatchMessageW, w.LPARAM, [ctypes.c_void_p]),
        (ole32.CoCreateInstance, ctypes.c_long, [ctypes.c_void_p, ctypes.c_void_p, w.DWORD, ctypes.c_void_p, ctypes.c_void_p]),
        (shell32.SHParseDisplayName, ctypes.c_long, [w.LPCWSTR, ctypes.c_void_p, ctypes.c_void_p, w.ULONG, ctypes.c_void_p]),
        (shell32.SHChangeNotify, None, [w.LONG, w.UINT, ctypes.c_void_p, ctypes.c_void_p]),
        (ole32.CoTaskMemFree, None, [ctypes.c_void_p])):
    f.restype, f.argtypes = res, args

exe, dir = os.path.abspath(sys.argv[1]), os.path.abspath(sys.argv[2])
if os.path.basename(exe).lower() == "bloc.exe":
    sys.exit("Con una copia de prueba de otro nombre: al acabar se cierran todas las que tengan el suyo")
EXT, TIPO = ".blocsonda", "Bloc.SondaV0"
CLASE = "{6B1E2C4D-9A7F-4E21-B3C5-0D8F1A2B3C4D}"
VISTA = "{8895B1C6-B41F-4C1C-A562-0D564250836F}"
BAJO = os.path.join(os.environ["USERPROFILE"], "AppData", "LocalLow", "BlocSondaV0")
REGISTRO = (os.path.join(dir, "sonda.log"), os.path.join(BAJO, "sonda.log"))
MODOS = ("fia", "ia", "i", "a")


class GUID(ctypes.Structure):
    _fields_ = [("d1", w.DWORD), ("d2", w.WORD), ("d3", w.WORD), ("d4", ctypes.c_ubyte * 8)]

    @classmethod
    def de(cls, s):
        g = cls(); ctypes.memmove(ctypes.byref(g), uuid.UUID(s).bytes_le, 16); return g

    def __eq__(self, o):
        return bytes(self) == bytes(o)


IID_IUNKNOWN = GUID.de("00000000-0000-0000-C000-000000000046")
IID_SERVICIOS = GUID.de("6D5140C1-7436-11CE-8034-00AA006009FA")
IID_PANELES = GUID.de("E07010EC-BC17-44C0-97B0-46C7C95B9EDC")
EP_VISTA_PREVIA = GUID.de("D27524A8-C9F2-4834-A106-DF8889FD4F37")
CLSID_EXPLORADOR = GUID.de("71F96385-DDD6-48D3-A0C1-AE06E8B055FB")
IID_EXPLORADOR = GUID.de("DFD3B6B5-C10C-4BE9-85F6-A66969F402F6")
IID_CON_SITIO = GUID.de("FC4801A3-2BA9-11CF-A229-00AA003D7352")
IID_VISTA_CARPETA = GUID.de("1AF3A467-214F-4298-908E-06B03E0B39F9")
E_NOINTERFACE = 0x80004002 - (1 << 32)

# --- El sitio: IServiceProvider que da un IExplorerPaneVisibility con la vista previa puesta ---
QI = ctypes.WINFUNCTYPE(ctypes.c_long, ctypes.c_void_p, ctypes.POINTER(GUID), ctypes.POINTER(ctypes.c_void_p))
CUENTA = ctypes.WINFUNCTYPE(w.ULONG, ctypes.c_void_p)
SERVICIO = ctypes.WINFUNCTYPE(ctypes.c_long, ctypes.c_void_p, ctypes.POINTER(GUID), ctypes.POINTER(GUID), ctypes.POINTER(ctypes.c_void_p))
PANEL = ctypes.WINFUNCTYPE(ctypes.c_long, ctypes.c_void_p, ctypes.POINTER(GUID), ctypes.POINTER(w.DWORD))


class Objeto(ctypes.Structure):
    _fields_ = [("vt", ctypes.c_void_p)]


def uno(_):
    return 1


def qi_servicios(this, iid, salida):
    if iid[0] == IID_IUNKNOWN or iid[0] == IID_SERVICIOS:
        salida[0] = this; return 0
    salida[0] = None; return E_NOINTERFACE


def qi_paneles(this, iid, salida):
    if iid[0] == IID_IUNKNOWN or iid[0] == IID_PANELES:
        salida[0] = this; return 0
    salida[0] = None; return E_NOINTERFACE


def pedir_servicio(_, servicio, iid, salida):
    if iid[0] == IID_PANELES:
        salida[0] = ctypes.addressof(PANELES); return 0
    salida[0] = None; return E_NOINTERFACE


def estado_panel(_, panel, estado):
    # EPS_DEFAULT_ON o EPS_DEFAULT_OFF, con EPS_FORCE: la vista previa sí y los demás no.
    estado[0] = (1 if panel[0] == EP_VISTA_PREVIA else 2) | 0x20000
    return 0


FUNCIONES = (QI(qi_servicios), CUENTA(uno), CUENTA(uno), SERVICIO(pedir_servicio),
             QI(qi_paneles), CUENTA(uno), CUENTA(uno), PANEL(estado_panel))
VT_SERVICIOS = (ctypes.c_void_p * 4)(*[ctypes.cast(f, ctypes.c_void_p) for f in FUNCIONES[:4]])
VT_PANELES = (ctypes.c_void_p * 4)(*[ctypes.cast(f, ctypes.c_void_p) for f in FUNCIONES[4:]])
SERVICIOS = Objeto(ctypes.addressof(VT_SERVICIOS))
PANELES = Objeto(ctypes.addressof(VT_PANELES))


def metodo(p, n, *tipos):
    vt = ctypes.cast(ctypes.cast(p, ctypes.POINTER(ctypes.c_void_p))[0], ctypes.POINTER(ctypes.c_void_p))
    return ctypes.WINFUNCTYPE(ctypes.c_long, ctypes.c_void_p, *tipos)(vt[n])


def pedir(p, iid):
    q = ctypes.c_void_p()
    r = metodo(p, 0, ctypes.POINTER(GUID), ctypes.POINTER(ctypes.c_void_p))(p, ctypes.byref(iid), ctypes.byref(q))
    return q.value if r == 0 else None


def soltar(p):
    if p:
        metodo(p, 2)(p)


# --- El registro de prueba ---
def poner(ruta, valor):
    with winreg.CreateKey(winreg.HKEY_CURRENT_USER, ruta) as k:
        winreg.SetValueEx(k, "", 0, winreg.REG_SZ, valor)


def borrar_arbol(ruta):
    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, ruta, 0, winreg.KEY_ALL_ACCESS) as k:
            while True:
                try:
                    sub = winreg.EnumKey(k, 0)
                except OSError:
                    break
                borrar_arbol(ruta + "\\" + sub)
        winreg.DeleteKey(winreg.HKEY_CURRENT_USER, ruta)
    except FileNotFoundError:
        pass


def registrar(modo):
    c = r"Software\Classes"
    poner(rf"{c}\{EXT}", TIPO)
    poner(rf"{c}\{EXT}\shellex\{VISTA}", CLASE)
    poner(rf"{c}\{TIPO}\shellex\{VISTA}", CLASE)
    poner(rf"{c}\CLSID\{CLASE}", "Bloc (sonda de la vista previa)")
    poner(rf"{c}\CLSID\{CLASE}\LocalServer32", f'"{exe}" /sonda-vista {CLASE} {modo} "{REGISTRO[0]}" "{REGISTRO[1]}"')
    with winreg.CreateKey(winreg.HKEY_CURRENT_USER, r"Software\Microsoft\Windows\CurrentVersion\PreviewHandlers") as k:
        winreg.SetValueEx(k, CLASE, 0, winreg.REG_SZ, "Bloc (sonda)")
    shell32.SHChangeNotify(0x08000000, 0, None, None)   # SHCNE_ASSOCCHANGED


def desregistrar():
    c = r"Software\Classes"
    for r in (rf"{c}\{EXT}", rf"{c}\{TIPO}", rf"{c}\CLSID\{CLASE}"):
        borrar_arbol(r)
    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, r"Software\Microsoft\Windows\CurrentVersion\PreviewHandlers", 0, winreg.KEY_SET_VALUE) as k:
            winreg.DeleteValue(k, CLASE)
    except FileNotFoundError:
        pass
    shell32.SHChangeNotify(0x08000000, 0, None, None)


def matar_sonda():
    subprocess.run(["taskkill", "/F", "/IM", os.path.basename(exe)], capture_output=True)


# --- El Explorador en el escritorio oculto ---
def bombear(segundos):
    m = w.MSG()
    fin = time.time() + segundos
    while time.time() < fin:
        while u32.PeekMessageW(ctypes.byref(m), None, 0, 0, 1):
            u32.TranslateMessage(ctypes.byref(m)); u32.DispatchMessageW(ctypes.byref(m))
        time.sleep(0.02)


def ver(ventana, carpeta, nombre):
    """Abre `carpeta` en un ExplorerBrowser con el panel de vista previa y selecciona `nombre`."""
    nav = ctypes.c_void_p()
    r = ole32.CoCreateInstance(ctypes.byref(CLSID_EXPLORADOR), None, 1, ctypes.byref(IID_EXPLORADOR), ctypes.byref(nav))
    if r != 0:
        return f"sin ExplorerBrowser ({r & 0xFFFFFFFF:#x})"
    nav = nav.value
    sitio = pedir(nav, IID_CON_SITIO)
    metodo(sitio, 3, ctypes.c_void_p)(sitio, ctypes.addressof(SERVICIOS)); soltar(sitio)
    caja = w.RECT(0, 0, 1000, 700)
    ajustes = (ctypes.c_uint * 2)(4, 0)   # FVM_DETAILS
    metodo(nav, 3, w.HWND, ctypes.c_void_p, ctypes.c_void_p)(nav, ventana, ctypes.byref(caja), ajustes)
    metodo(nav, 11, w.DWORD)(nav, 0x4)   # SetOptions(EBO_SHOWFRAMES)
    pidl = ctypes.c_void_p()
    shell32.SHParseDisplayName(carpeta, None, ctypes.byref(pidl), 0, None)
    r = metodo(nav, 13, ctypes.c_void_p, w.UINT)(nav, pidl, 0)
    ole32.CoTaskMemFree(pidl)
    bombear(3)
    vista = ctypes.c_void_p()
    metodo(nav, 17, ctypes.POINTER(GUID), ctypes.POINTER(ctypes.c_void_p))(nav, ctypes.byref(IID_VISTA_CARPETA), ctypes.byref(vista))
    hecho = "no encuentra el archivo"
    if vista.value:
        n = ctypes.c_int()
        metodo(vista.value, 7, w.UINT, ctypes.POINTER(ctypes.c_int))(vista.value, 2, ctypes.byref(n))   # ItemCount(SVGIO_ALLVIEW)
        for i in range(n.value):
            item = ctypes.c_void_p()
            # IFolderView2::GetItem(i, IID_IShellItem)
            metodo(vista.value, 29, ctypes.c_int, ctypes.POINTER(GUID), ctypes.POINTER(ctypes.c_void_p))(
                vista.value, i, ctypes.byref(GUID.de("43826D1E-E718-42EE-BC55-A1E261C37BFE")), ctypes.byref(item))
            if not item.value:
                continue
            s = ctypes.c_wchar_p()
            metodo(item.value, 5, w.DWORD, ctypes.POINTER(ctypes.c_wchar_p))(item.value, 0, ctypes.byref(s))   # SIGDN_NORMALDISPLAY
            visto = s.value or ""
            ole32.CoTaskMemFree(s); soltar(item.value)
            if visto.lower().startswith(os.path.splitext(nombre)[0].lower()):
                metodo(vista.value, 15, ctypes.c_int, w.DWORD)(vista.value, i, 0x1 | 0x4 | 0x10)   # SVSI_SELECT|DESELECTOTHERS|FOCUSED
                hecho = "seleccionado"
                break
        soltar(vista.value)
    bombear(6)
    metodo(nav, 4)(nav)   # Destroy
    soltar(nav)
    bombear(0.5)
    return hecho


def lineas():
    for r in REGISTRO:
        try:
            with open(r, encoding="utf-8") as f:
                return [l.rstrip() for l in f if l.strip()]
        except FileNotFoundError:
            continue
    return []


def vaciar_registro():
    for r in REGISTRO:
        try:
            os.remove(r)
        except FileNotFoundError:
            pass


def trabajo(salida):
    escritorio = u32.CreateDesktopW("BlocSondaV0", None, None, 0, 0x10000000, None)
    u32.SetThreadDesktop(escritorio)
    ole32.OleInitialize(None)
    ventana = u32.CreateWindowExW(0, "STATIC", "sonda", 0x10CF0000, 0, 0, 1000, 700, None, None, None, None)
    suelto = os.path.join(dir, "carpeta"); os.makedirs(suelto, exist_ok=True)
    with open(os.path.join(suelto, "a" + EXT), "w", encoding="utf-8") as f:
        f.write("hola desde la sonda\n")
    zipeado = os.path.join(dir, "b.zip")
    with zipfile.ZipFile(zipeado, "w") as z:
        z.writestr("b" + EXT, "hola desde dentro del zip\n")
    try:
        for modo in MODOS:
            for donde, carpeta, nombre in (("carpeta", suelto, "a" + EXT), ("zip", zipeado, "b" + EXT)):
                matar_sonda(); vaciar_registro(); registrar(modo)
                hecho = ver(ventana, carpeta, nombre)
                salida.append(f"== {modo} en {donde}: {hecho}")
                salida.extend("   " + l for l in lineas() or ["(la sonda no ha apuntado nada)"])
    finally:
        matar_sonda(); desregistrar(); vaciar_registro()
        shutil.rmtree(BAJO, ignore_errors=True)
        u32.DestroyWindow(ventana)


salida = []
hilo = threading.Thread(target=trabajo, args=(salida,))
hilo.start(); hilo.join()
print("\n".join(salida))
