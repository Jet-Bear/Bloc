// V0 (1.5): guardar desde la vista previa del Explorador. La vista va con integridad baja y no puede escribir los
// archivos del usuario; lo hace por ella la guardia, «Bloc.exe /guardia», que arranca con Windows (el valor Bloc.Guardia
// de Run, instalar.rs) y no tiene ventanas ni icono. En reposo solo espera a un cliente en su tubería; a cada uno le
// abre una sesión, «Bloc.exe /guardia-sesion <tubería>», que hace las comprobaciones, pide confirmar y escribe. Ninguna
// petición se cree: la ruta la saca la sesión de lo seleccionado en el Explorador, y la primera escritura de cada
// archivo la confirma el usuario en una ventana que un proceso de integridad baja no puede pulsar. Diseño en
// privado\DISENO-V0-GUARDIA.md. La guardia y sus sesiones solo van con integridad media.
//
// La tubería: su nombre completo (\\.\pipe\Bloc.Guardia.<azar>) está en HKCU\Software\Bloc, valor Guardia. Todo en
// little-endian. Cada mensaje, en los dos sentidos, lleva delante su largo (u32, sin contarse a sí mismo), como mucho
// 2 × TOPE + CABECERA.
//   Petición: u8 orden y sus datos. Ninguna lleva ruta.
//     1 SESION   u64 HWND de la vista, u64 tamaño y u64 huella (`huella`) de lo leído, u8 1 si la vista ya editaba
//                (se ha vuelto a conectar: la copia aparte que haya es suya), y el nombre del archivo en UTF-16 (el
//                resto, sin cero al final).
//     2 GUARDAR  u32 identificador, u8 1 si es «Sustituirlo con lo mío» (confirma siempre y no mira si ha cambiado), y
//                los bytes del archivo tal cual se escriben (el resto, TOPE como mucho).
//     3 APARTE   u32 identificador y los cambios aparte, como en GUARDAR pero hasta 2 × TOPE; sin bytes, se borran.
//     4 SOLTAR   nada: contesta y la sesión acaba.
//     5 ABRIR    u32 identificador: abre el archivo en un Bloc normal (uno por segundo como mucho en toda la guardia).
//   GUARDAR, APARTE y ABRIR miran antes que el archivo siga seleccionado; APARTE vale también sin él si la copia es de
//   esta sesión: no había otra al dar la sesión, o ya la ha escrito o borrado (al irse a otro archivo, el Explorador
//   ya ha cambiado la selección).
//   Respuesta: u8 código, u32 valor (el identificador en SESION; los ms que faltan en CANCELADO; si no, 0) y un texto
//   corto en UTF-8 (el resto) con lo que ha fallado, para el registro y las pruebas: no es para enseñarlo.
//     0 Bien · 1 SoloVer (aquí no se edita) · 2 Cambiado (en disco ya no es lo leído) · 3 Cancelado (el usuario ha
//     dicho que no: en toda la guardia no se vuelve a preguntar por ese archivo hasta pasados 5 s tras el primer no,
//     30 s tras el segundo y 5 min desde el tercero) · 4 NoSePuede (no se ha podido escribir) ·
//     5 Ocupado (lo edita otro) · 6 NoVale (mensaje mal hecho o demasiado largo, orden o identificador que no existen)
//     · 7 MiosViejos (SESION: hay cambios aparte de antes de este archivo; con identificador, pero la vista no edita).
use std::ffi::{c_void, OsString};
use std::hash::{BuildHasher, Hasher};
use std::os::windows::ffi::OsStrExt;
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use windows_sys::core::GUID;
use windows_sys::Win32::Foundation::{
    CloseHandle, GetLastError, SetHandleInformation, ERROR_ALREADY_EXISTS, ERROR_IO_PENDING, ERROR_PIPE_CONNECTED, HANDLE, HANDLE_FLAG_INHERIT, HWND, INVALID_HANDLE_VALUE, LPARAM, RECT,
    WAIT_ABANDONED_0, WAIT_OBJECT_0, WPARAM,
};
use windows_sys::Win32::Security::Authorization::{ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW};
use windows_sys::Win32::Security::{
    EqualSid, GetSidSubAuthority, GetSidSubAuthorityCount, GetTokenInformation, TokenIntegrityLevel, TokenIsAppContainer, TokenSessionId, TokenUser, SECURITY_ATTRIBUTES, TOKEN_MANDATORY_LABEL, TOKEN_QUERY,
    TOKEN_USER,
};
use windows_sys::Win32::Storage::FileSystem::{FindClose, FindFirstFileW, ReadFile, WriteFile, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED, PIPE_ACCESS_DUPLEX, WIN32_FIND_DATAW};
use windows_sys::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_ALL, COINIT_APARTMENTTHREADED};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Pipes::{ConnectNamedPipe, CreateNamedPipeW, GetNamedPipeClientProcessId, GetNamedPipeServerProcessId, PeekNamedPipe, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES, PIPE_WAIT};
use windows_sys::Win32::System::StationsAndDesktops::{GetThreadDesktop, GetUserObjectInformationW, UOI_NAME};
use windows_sys::Win32::System::Threading::{
    CreateEventW, CreateMutexW, CreateProcessW, DeleteProcThreadAttributeList, GetCurrentProcess, GetCurrentThreadId, InitializeProcThreadAttributeList, OpenEventW, OpenMutexW, OpenProcess,
    OpenProcessToken, QueryFullProcessImageNameW, ReleaseMutex, ResetEvent, SetEvent, UpdateProcThreadAttribute, WaitForMultipleObjects, WaitForSingleObject, EXTENDED_STARTUPINFO_PRESENT,
    INFINITE, PROCESS_INFORMATION, PROC_THREAD_ATTRIBUTE_HANDLE_LIST, STARTUPINFOEXW,
};
use windows_sys::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, IsWindowEnabled, SetFocus};
use windows_sys::Win32::UI::Shell::AssocIsDangerous;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::com::Com;
use crate::dialogo::{Plantilla, BOTON, ESTATICO};
use crate::fichero;
use crate::nota::{self, Nota};
use crate::textos::{acortar, limpio, t};
use crate::w::{apuntar, con, seguro, ws, ws_os};

/// Lo más que se lee o se escribe: lo mismo que lee la vista.
pub const TOPE: usize = 1 << 20;
const CABECERA: usize = 16;

pub const SESION: u8 = 1;
pub const GUARDAR: u8 = 2;
pub const APARTE: u8 = 3;
pub const SOLTAR: u8 = 4;
pub const ABRIR: u8 = 5;

pub const BIEN: u8 = 0;
pub const SOLO_VER: u8 = 1;
pub const CAMBIADO: u8 = 2;
pub const CANCELADO: u8 = 3;
pub const NO_SE_PUEDE: u8 = 4;
pub const OCUPADO: u8 = 5;
pub const NO_VALE: u8 = 6;
pub const MIOS_VIEJOS: u8 = 7;

/// Cada sesión es un proceso: un cliente que abre muchas no llena el equipo.
const SESIONES: usize = 16;
/// Lo que pasa de esto, en %APPDATA%\Bloc, se borra al arrancar la guardia.
const VIEJA: std::time::Duration = std::time::Duration::from_secs(30 * 24 * 3600);

const SINCRONIZAR: u32 = 0x0010_0000; // SYNCHRONIZE
const CAMBIAR_ESTADO: u32 = 0x2; // EVENT_MODIFY_STATE

pub type Respuesta = (u8, u32, String);

fn r(codigo: u8, que: &str) -> Respuesta {
    (codigo, 0, que.to_string())
}

/// FNV-1a de 64 bits.
pub fn huella(b: &[u8]) -> u64 {
    b.iter().fold(0xCBF2_9CE4_8422_2325, |h, &x| (h ^ x as u64).wrapping_mul(0x0100_0000_01B3))
}

/// La del cerrojo de K14 (`Local\Bloc.Edita.<esta>`) y la de los cambios aparte: la misma ruta escrita con otras
/// mayúsculas es el mismo archivo.
pub fn huella_ruta(ruta: &Path) -> u64 {
    huella(ruta.to_string_lossy().to_lowercase().as_bytes())
}

/// Los cambios aparte de un archivo, junto al bloc.ini.
pub fn nombre_aparte(ruta: &Path) -> String {
    format!("aparte-{:016x}.bloc", huella_ruta(ruta))
}

fn azar() -> u64 {
    std::collections::hash_map::RandomState::new().build_hasher().finish()
}

/// Un objeto de Windows, que se cierra al acabar.
struct Mango(HANDLE);

impl Drop for Mango {
    fn drop(&mut self) {
        if !self.0.is_null() && self.0 != INVALID_HANDLE_VALUE {
            unsafe { CloseHandle(self.0) };
        }
    }
}

/// Con BLOC_REGISTRO (las pruebas), los nombres llevan su huella: una guardia de prueba no se cruza con la de verdad.
fn nombre(que: &str) -> Vec<u16> {
    let prueba = std::env::var("BLOC_REGISTRO").map_or(String::new(), |r| format!(".{:016x}", huella(r.as_bytes())));
    ws(&format!(r"Local\Bloc.Guardia{que}{prueba}"))
}

/// Si hay una guardia en marcha: Bloc lo mira al abrirse, y basta con abrir su mutex.
pub fn viva() -> bool {
    !Mango(unsafe { OpenMutexW(SINCRONIZAR, 0, nombre(".Viva").as_ptr()) }).0.is_null()
}

/// Desde un Bloc elevado (o de otra integridad), no: la guardia heredaría la suya.
pub fn arrancar(exe: &Path) {
    if !media() {
        return;
    }
    if let Err(e) = Command::new(exe).arg("/guardia").spawn() {
        apuntar(&format!("No se ha podido arrancar la guardia: {e}"));
    }
}

/// La cierra con sus sesiones, y espera a que acabe (5 s como mucho).
pub fn cerrar() {
    let aviso = Mango(unsafe { OpenEventW(CAMBIAR_ESTADO, 0, nombre(".Cerrar").as_ptr()) });
    if aviso.0.is_null() {
        return;
    }
    unsafe { SetEvent(aviso.0) };
    let viva = Mango(unsafe { OpenMutexW(SINCRONIZAR, 0, nombre(".Viva").as_ptr()) });
    if !viva.0.is_null() && matches!(unsafe { WaitForSingleObject(viva.0, 5000) }, WAIT_OBJECT_0 | WAIT_ABANDONED_0) {
        unsafe { ReleaseMutex(viva.0) };
    }
}

// --- La guardia: esperar y repartir ---

/// «Bloc.exe /guardia». Una por usuario; acaba cuando instalar.rs se lo pide.
pub fn guardia() {
    if !media() {
        return;
    }
    // Con Windows arranca en System32, y desde Bloc, en su carpeta: así no deja ninguna ocupada.
    let _ = std::env::set_current_dir(std::env::temp_dir());
    let n = nombre(".Viva");
    let unica = Mango(unsafe { CreateMutexW(std::ptr::null(), 1, n.as_ptr()) });
    if unica.0.is_null() || unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        return;
    }
    limpiar();
    let cerrar = Mango(unsafe { CreateEventW(std::ptr::null(), 1, 0, nombre(".Cerrar").as_ptr()) });
    let conectado = Mango(unsafe { CreateEventW(std::ptr::null(), 1, 0, std::ptr::null()) });
    let Some(sd) = descriptor() else { return };
    if cerrar.0.is_null() || conectado.0.is_null() {
        return;
    }
    // El aviso a la anterior sigue puesto si alguna de sus sesiones aún lo tiene abierto.
    unsafe { ResetEvent(cerrar.0) };
    let tubo = format!(r"\\.\pipe\Bloc.Guardia.{:016x}", azar());
    let nombre_tubo = ws(&tubo);
    let atributos = SECURITY_ATTRIBUTES { nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: sd, bInheritHandle: 0 };
    let Some(mut actual) = crear_tubo(&nombre_tubo, &atributos, true) else { return };
    crate::instalar::poner_valor("Guardia", &tubo);
    let mut sesiones: Vec<Mango> = Vec::new();
    loop {
        let mut ov: OVERLAPPED = unsafe { std::mem::zeroed() };
        ov.hEvent = conectado.0;
        let mut n = 0u32;
        let hecho = unsafe { ConnectNamedPipe(actual.0, &mut ov) } != 0
            || match unsafe { GetLastError() } {
                ERROR_PIPE_CONNECTED => true,
                ERROR_IO_PENDING => {
                    if unsafe { WaitForMultipleObjects(2, [conectado.0, cerrar.0].as_ptr(), 0, INFINITE) } != WAIT_OBJECT_0 {
                        unsafe {
                            CancelIoEx(actual.0, &ov);
                            GetOverlappedResult(actual.0, &ov, &mut n, 1);
                        }
                        break;
                    }
                    (unsafe { GetOverlappedResult(actual.0, &ov, &mut n, 0) }) != 0
                }
                _ => false,
            };
        // La siguiente antes de soltar esta: el nombre no se queda libre para otro en ningún momento.
        let Some(siguiente) = crear_tubo(&nombre_tubo, &atributos, false) else { break };
        if hecho {
            sesiones.retain(|s| unsafe { WaitForSingleObject(s.0, 0) } != WAIT_OBJECT_0);
            if sesiones.len() < SESIONES {
                sesiones.extend(abrir_sesion(&actual));
            }
        }
        actual = siguiente;
    }
    // Las sesiones también ven el aviso y acaban. Quien cierra la guardia (instalar.rs, antes de reemplazar Bloc.exe)
    // espera a su mutex, que así se suelta después de ellas.
    let h: Vec<HANDLE> = sesiones.iter().map(|s| s.0).take(64).collect();
    if !h.is_empty() {
        unsafe { WaitForMultipleObjects(h.len() as u32, h.as_ptr(), 1, 3000) };
    }
    if crate::instalar::valor("Guardia").as_deref() == Some(tubo.as_str()) {
        crate::instalar::borrar_valor("Guardia");
    }
}

fn crear_tubo(nombre: &[u16], atributos: &SECURITY_ATTRIBUTES, primera: bool) -> Option<Mango> {
    let modo = PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED | if primera { FILE_FLAG_FIRST_PIPE_INSTANCE } else { 0 };
    let h = unsafe { CreateNamedPipeW(nombre.as_ptr(), modo, PIPE_TYPE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS, PIPE_UNLIMITED_INSTANCES, 4096, 4096, 0, atributos) };
    (h != INVALID_HANDLE_VALUE).then_some(Mango(h))
}

/// Al arrancar, junto al bloc.ini: lo apuntado por guardias de antes (confirmados, cancelados y el último ABRIR) y los
/// cambios aparte de hace más de 30 días.
fn limpiar() {
    let Some(lista) = crate::config::carpeta().and_then(|d| std::fs::read_dir(d).ok()) else { return };
    for e in lista.flatten() {
        let n = e.file_name().to_string_lossy().into_owned();
        let viejo = || e.metadata().and_then(|m| m.modified()).ok().and_then(|f| f.elapsed().ok()).is_some_and(|d| d > VIEJA);
        let de_otra = ["confirmados-", "cancelados-", "abierto-"].iter().any(|p| n.starts_with(p));
        if de_otra || n.starts_with("aparte-") && n.ends_with(".bloc") && viejo() {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// La información de un token, en memoria alineada.
fn de_token(proceso: HANDLE, clase: i32) -> Option<Vec<u64>> {
    let mut t: HANDLE = std::ptr::null_mut();
    if proceso.is_null() || unsafe { OpenProcessToken(proceso, TOKEN_QUERY, &mut t) } == 0 {
        return None;
    }
    let t = Mango(t);
    let mut n = 0u32;
    unsafe { GetTokenInformation(t.0, clase, std::ptr::null_mut(), 0, &mut n) };
    let mut b = vec![0u64; (n as usize).div_ceil(8).max(1)];
    (unsafe { GetTokenInformation(t.0, clase, b.as_mut_ptr().cast(), (b.len() * 8) as u32, &mut n) } != 0).then_some(b)
}

/// El nivel de integridad de un proceso: 0x1000 baja, 0x2000 media (SECURITY_MANDATORY_MEDIUM_RID), 0x3000 elevada.
fn integridad(proceso: HANDLE) -> Option<u32> {
    let nivel = de_token(proceso, TokenIntegrityLevel)?;
    Some(unsafe {
        let sid = (*(nivel.as_ptr() as *const TOKEN_MANDATORY_LABEL)).Label.Sid;
        *GetSidSubAuthority(sid, (*GetSidSubAuthorityCount(sid)).saturating_sub(1) as u32)
    })
}

/// Este proceso va con integridad media.
fn media() -> bool {
    integridad(unsafe { GetCurrentProcess() }) == Some(0x2000)
}

fn sid(usuario: &[u64]) -> *mut c_void {
    unsafe { (*(usuario.as_ptr() as *const TOKEN_USER)).User.Sid }
}

/// Solo este usuario, para leer y escribir, también con integridad baja (la de la vista).
fn descriptor() -> Option<*mut c_void> {
    let yo = de_token(unsafe { GetCurrentProcess() }, TokenUser)?;
    let mut texto = std::ptr::null_mut();
    if unsafe { ConvertSidToStringSidW(sid(&yo), &mut texto) } == 0 {
        return None;
    }
    let largo = (0..).take_while(|&i| unsafe { *texto.add(i) } != 0).count();
    let s = String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(texto, largo) });
    unsafe { windows_sys::Win32::Foundation::LocalFree(texto.cast()) };
    let mut sd = std::ptr::null_mut();
    let d = ws(&format!("D:(A;;GRGW;;;{s})S:(ML;;NW;;;LW)"));
    (unsafe { ConvertStringSecurityDescriptorToSecurityDescriptorW(d.as_ptr(), 1, &mut sd, std::ptr::null_mut()) } != 0).then_some(sd)
}

/// Cada cliente, a una sesión que hereda solo su tubería: la guardia se queda en lo mínimo.
fn abrir_sesion(tubo: &Mango) -> Option<Mango> {
    let exe = std::env::current_exe().ok()?;
    let mut linea = OsString::from("\"");
    linea.push(&exe);
    linea.push(format!("\" /guardia-sesion {} {}", tubo.0 as usize, std::process::id()));
    let mut linea = ws_os(&linea);
    unsafe {
        SetHandleInformation(tubo.0, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT);
        let mut largo = 0usize;
        InitializeProcThreadAttributeList(std::ptr::null_mut(), 1, 0, &mut largo);
        let mut lista = vec![0u64; largo.div_ceil(8)];
        let l = lista.as_mut_ptr().cast();
        if InitializeProcThreadAttributeList(l, 1, 0, &mut largo) == 0 {
            return None;
        }
        let h = tubo.0;
        let mut si: STARTUPINFOEXW = std::mem::zeroed();
        si.StartupInfo.cb = std::mem::size_of::<STARTUPINFOEXW>() as u32;
        si.lpAttributeList = l;
        let mut pi: PROCESS_INFORMATION = std::mem::zeroed();
        let puesto = UpdateProcThreadAttribute(l, 0, PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize, &h as *const HANDLE as *const c_void, std::mem::size_of::<HANDLE>(), std::ptr::null_mut(), std::ptr::null()) != 0;
        let hecho = puesto && CreateProcessW(std::ptr::null(), linea.as_mut_ptr(), std::ptr::null(), std::ptr::null(), 1, EXTENDED_STARTUPINFO_PRESENT, std::ptr::null(), std::ptr::null(), &si.StartupInfo, &mut pi) != 0;
        DeleteProcThreadAttributeList(l);
        if !hecho {
            return None;
        }
        CloseHandle(pi.hThread);
        Some(Mango(pi.hProcess))
    }
}

// --- El cliente: la vista ---

/// La tubería de la guardia, si quien la sirve es de verdad ella: con GRGW, cualquier proceso de integridad baja puede
/// crear otra instancia con el mismo nombre y hacerse pasar por la guardia. Tiene que ser de integridad media o más y
/// el mismo Bloc.exe que esta vista.
pub fn conectar() -> Option<std::fs::File> {
    use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
    let tubo = crate::instalar::valor("Guardia").filter(|t| t.starts_with(r"\\.\pipe\Bloc.Guardia."))?;
    // 0 = SECURITY_ANONYMOUS: el otro lado no puede hacerse pasar por la vista.
    let f = std::fs::OpenOptions::new().read(true).write(true).security_qos_flags(0).open(&tubo).ok()?;
    let mut pid = 0u32;
    if unsafe { GetNamedPipeServerProcessId(f.as_raw_handle(), &mut pid) } == 0 {
        return None;
    }
    let p = Mango(unsafe { OpenProcess(0x1000, 0, pid) }); // PROCESS_QUERY_LIMITED_INFORMATION
    let rid = integridad(p.0)?;
    let (yo, suyo) = (std::env::current_exe().ok()?, imagen(pid)?);
    (rid >= 0x2000 &&suyo.to_string_lossy().eq_ignore_ascii_case(&yo.to_string_lossy())).then_some(f)
}

/// Una petición y su respuesta; None si la tubería falla o la respuesta está mal hecha.
pub fn pedir(f: &mut std::fs::File, orden: u8, datos: &[u8]) -> Option<Respuesta> {
    use std::io::{Read, Write};
    let mut m = Vec::with_capacity(5 + datos.len());
    m.extend(((1 + datos.len()) as u32).to_le_bytes());
    m.push(orden);
    m.extend(datos);
    f.write_all(&m).ok()?;
    let mut largo = [0u8; 4];
    f.read_exact(&mut largo).ok()?;
    let largo = u32::from_le_bytes(largo) as usize;
    if !(5..=4096).contains(&largo) {
        return None;
    }
    let mut r = vec![0u8; largo];
    f.read_exact(&mut r).ok()?;
    Some((r[0], n32(&r, 1)?, String::from_utf8_lossy(&r[5..]).into_owned()))
}

// --- La sesión: un cliente ---

/// Lo que ha pasado las comprobaciones de SESION.
struct Apuntado {
    id: u32,
    ruta: PathBuf,
    fecha: Option<SystemTime>,
    tam: u64,
    ventana: usize,
    _cerrojo: Mango,
    /// La copia aparte es de esta sesión: no había otra al darla, o ya la ha escrito o borrado.
    escrita: bool,
}

struct Sesion {
    tubo: Mango,
    listo: Mango,
    cerrar: Mango,
    cliente: u32,
    apuntados: Vec<Apuntado>,
    /// Los archivos ya confirmados en la vida de la guardia, una huella de ruta por línea: solo se pregunta la primera
    /// vez, también desde otra sesión.
    confirmados: Option<PathBuf>,
    /// Cada «no» a la confirmación, en toda la guardia: la huella de la ruta y cuándo (ms desde 1970), por línea. Una
    /// vista que vuelve a conectarse no se salta así el plazo.
    cancelados: Option<PathBuf>,
    /// Cuándo fue el último ABRIR de toda la guardia (ms desde 1970).
    abierto: Option<PathBuf>,
}

/// «Bloc.exe /guardia-sesion <tubería> <pid de la guardia>»: atiende a su cliente hasta SOLTAR, hasta que cierra la
/// tubería o hasta que la guardia se cierra.
pub fn sesion(arg: Option<&OsString>, guardia: Option<&OsString>) {
    if !media() {
        return;
    }
    let Some(h) = arg.and_then(|a| a.to_str()?.parse::<usize>().ok()) else { return };
    let Some(pid) = guardia.and_then(|a| a.to_str()?.parse::<u32>().ok()) else { return };
    let tubo = Mango(h as HANDLE);
    let mut cliente = 0u32;
    if unsafe { GetNamedPipeClientProcessId(tubo.0, &mut cliente) } == 0 {
        return;
    }
    // Lo que abra la sesión (ABRIR) no se lleva la tubería.
    unsafe { SetHandleInformation(tubo.0, HANDLE_FLAG_INHERIT, 0) };
    let listo = Mango(unsafe { CreateEventW(std::ptr::null(), 1, 0, std::ptr::null()) });
    if listo.0.is_null() {
        return;
    }
    unsafe { CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32) };
    let cerrar = Mango(unsafe { OpenEventW(SINCRONIZAR, 0, nombre(".Cerrar").as_ptr()) });
    let de_la_guardia = |que: &str| crate::config::carpeta().map(|d| d.join(format!("{que}-{pid}")));
    let (confirmados, cancelados, abierto) = (de_la_guardia("confirmados"), de_la_guardia("cancelados"), de_la_guardia("abierto"));
    let mut s = Sesion { tubo, listo, cerrar, cliente, apuntados: Vec::new(), confirmados, cancelados, abierto };
    while let Some(m) = s.recibir() {
        let (respuesta, seguir) = match m.split_first() {
            None => (r(NO_VALE, "largo"), true),
            Some((&SESION, d)) => (s.empezar(d), true),
            Some((&GUARDAR, d)) => (s.guardar(d), true),
            Some((&APARTE, d)) => (s.aparte(d), true),
            Some((&SOLTAR, _)) => (r(BIEN, ""), false),
            Some((&ABRIR, d)) => (s.abrir(d), true),
            _ => (r(NO_VALE, "orden"), true),
        };
        if !s.mandar(&respuesta) || !seguir {
            break;
        }
    }
}

fn n32(d: &[u8], i: usize) -> Option<u32> {
    Some(u32::from_le_bytes(d.get(i..i + 4)?.try_into().ok()?))
}

fn n64(d: &[u8], i: usize) -> Option<u64> {
    Some(u64::from_le_bytes(d.get(i..i + 8)?.try_into().ok()?))
}

fn minusculas(p: &Path) -> PathBuf {
    PathBuf::from(p.to_string_lossy().to_lowercase())
}

fn ahora_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

/// Lo que no se vuelve a preguntar tras `veces` «no» por el mismo archivo.
fn plazo(veces: usize) -> u64 {
    match veces {
        0 => 0,
        1 => 5_000,
        2 => 30_000,
        _ => 300_000,
    }
}

/// Como mucho TOPE + 1 bytes: lo que pase de TOPE ya no vale, y no hace falta leerlo entero.
fn leer(ruta: &Path) -> std::io::Result<Vec<u8>> {
    use std::io::Read;
    let mut b = Vec::new();
    std::fs::File::open(ruta)?.take(TOPE as u64 + 1).read_to_end(&mut b)?;
    Ok(b)
}

impl Sesion {
    /// Lee o escribe todo `b`; falso si la tubería se ha cerrado o ha fallado, o si la guardia se cierra.
    fn pasar(&self, b: &mut [u8], leer: bool) -> bool {
        let mut hecho = 0;
        while hecho < b.len() {
            let mut ov: OVERLAPPED = unsafe { std::mem::zeroed() };
            ov.hEvent = self.listo.0;
            let (p, falta) = (b[hecho..].as_mut_ptr(), (b.len() - hecho) as u32);
            let ido = unsafe { if leer { ReadFile(self.tubo.0, p, falta, std::ptr::null_mut(), &mut ov) } else { WriteFile(self.tubo.0, p, falta, std::ptr::null_mut(), &mut ov) } };
            if ido == 0 && unsafe { GetLastError() } != ERROR_IO_PENDING {
                return false;
            }
            let esperas = [self.listo.0, self.cerrar.0];
            let cuantas = if self.cerrar.0.is_null() { 1 } else { 2 };
            let mut n = 0u32;
            if unsafe { WaitForMultipleObjects(cuantas, esperas.as_ptr(), 0, INFINITE) } != WAIT_OBJECT_0 {
                unsafe {
                    CancelIoEx(self.tubo.0, &ov);
                    GetOverlappedResult(self.tubo.0, &ov, &mut n, 1);
                }
                return false;
            }
            if unsafe { GetOverlappedResult(self.tubo.0, &ov, &mut n, 0) } == 0 || n == 0 {
                return false;
            }
            hecho += n as usize;
        }
        true
    }

    fn recibir(&self) -> Option<Vec<u8>> {
        let mut largo = [0u8; 4];
        if !self.pasar(&mut largo, true) {
            return None;
        }
        let largo = u32::from_le_bytes(largo) as usize;
        // Demasiado largo: se lee y se tira a trozos, y la sesión sigue (vacío es «no vale»).
        if largo > 2 * TOPE + CABECERA {
            let mut trozo = vec![0u8; 1 << 16];
            let mut falta = largo;
            while falta > 0 {
                let n = falta.min(trozo.len());
                if !self.pasar(&mut trozo[..n], true) {
                    return None;
                }
                falta -= n;
            }
            return Some(Vec::new());
        }
        let mut m = vec![0u8; largo];
        self.pasar(&mut m, true).then_some(m)
    }

    fn mandar(&self, (codigo, valor, texto): &Respuesta) -> bool {
        let mut m = Vec::with_capacity(9 + texto.len());
        m.extend(((5 + texto.len()) as u32).to_le_bytes());
        m.push(*codigo);
        m.extend(valor.to_le_bytes());
        m.extend(texto.as_bytes());
        self.pasar(&mut m, false)
    }

    /// Comprobaciones 2 y 3: la ventana es del cliente y está en el Explorador en primer plano, y lo seleccionado en su
    /// pestaña es un archivo de disco.
    fn seleccion(&self, ventana: usize) -> Result<PathBuf, &'static str> {
        let h = ventana as HWND;
        let mut suyo = 0u32;
        if unsafe { IsWindow(h) } == 0 || unsafe { GetWindowThreadProcessId(h, &mut suyo) } == 0 || suyo != self.cliente {
            return Err("ventana");
        }
        if let Some(ruta) = prueba() {
            return Ok(ruta);
        }
        let raiz = unsafe { GetAncestor(h, GA_ROOT) };
        if clase(raiz) != "CabinetWClass" || unsafe { GetForegroundWindow() } != raiz || !de_explorer(raiz) {
            return Err("explorador");
        }
        seleccionado(h).ok_or("selección")
    }

    /// El archivo de este identificador sigue seleccionado en la pestaña de su vista.
    fn sigue(&self, k: usize) -> bool {
        let a = &self.apuntados[k];
        self.seleccion(a.ventana).ok().as_ref() == Some(&a.ruta)
    }

    fn de(&self, d: &[u8]) -> Option<usize> {
        n32(d, 0).and_then(|id| self.apuntados.iter().position(|a| a.id == id))
    }

    fn confirmado(&self, ruta: &Path) -> bool {
        let clave = format!("{:016x}", huella_ruta(ruta));
        self.confirmados.as_ref().and_then(|f| std::fs::read_to_string(f).ok()).is_some_and(|t| t.lines().any(|l| l == clave))
    }

    fn apuntar_confirmado(&self, ruta: &Path) {
        use std::io::Write;
        if let Some(f) = &self.confirmados {
            let _ = std::fs::OpenOptions::new().create(true).append(true).open(f).and_then(|mut f| writeln!(f, "{:016x}", huella_ruta(ruta)));
        }
    }

    /// Las horas de los «no» por `ruta`.
    fn noes(&self, ruta: &Path) -> Vec<u64> {
        let clave = format!("{:016x}", huella_ruta(ruta));
        let texto = self.cancelados.as_ref().and_then(|f| std::fs::read_to_string(f).ok()).unwrap_or_default();
        texto.lines().filter_map(|l| l.split_once(' ').filter(|(h, _)| *h == clave).and_then(|(_, t)| t.parse().ok())).collect()
    }

    /// Si el usuario ha dicho que no hace poco, lo que falta para volver a preguntar (ms).
    fn cancelado(&self, ruta: &Path) -> Option<u32> {
        let noes = self.noes(ruta);
        let ultimo = *noes.iter().max()?;
        // Con el reloj atrasado después, como mucho el plazo entero.
        let falta = (ultimo + plazo(noes.len())).saturating_sub(ahora_ms()).min(plazo(noes.len()));
        (falta > 0).then_some(falta as u32)
    }

    /// Apunta un «no» y devuelve su plazo (ms).
    fn apuntar_cancelado(&self, ruta: &Path) -> u32 {
        use std::io::Write;
        let veces = self.noes(ruta).len() + 1;
        if let Some(f) = &self.cancelados {
            let _ = std::fs::OpenOptions::new().create(true).append(true).open(f).and_then(|mut f| writeln!(f, "{:016x} {}", huella_ruta(ruta), ahora_ms()));
        }
        plazo(veces) as u32
    }

    /// SESION, con las comprobaciones 1 a 7 de V0.
    fn empezar(&mut self, d: &[u8]) -> Respuesta {
        let (Some(ventana), Some(tam), Some(leida), Some(&ya_editaba)) = (n64(d, 0), n64(d, 8), n64(d, 16), d.get(24)) else { return r(NO_VALE, "sesion") };
        let nombre: Vec<u16> = d[25..].as_chunks::<2>().0.iter().map(|p| u16::from_le_bytes(*p)).collect();
        if !cliente_bueno(self.cliente) {
            return r(SOLO_VER, "token");
        }
        let ruta = match self.seleccion(ventana as usize) {
            Ok(x) => x,
            Err(que) => return r(SOLO_VER, que),
        };
        if let Err(que) = ruta_buena(&ruta) {
            return r(SOLO_VER, que);
        }
        let Ok(datos) = leer(&ruta) else { return r(SOLO_VER, "leer") };
        if datos.len() > TOPE {
            return r(SOLO_VER, "grande");
        }
        let igual =ruta.file_name().is_some_and(|n| n.encode_wide().eq(nombre.iter().copied())) && datos.len() as u64 == tam && huella(&datos) == leida;
        if !igual {
            return r(SOLO_VER, "distinto");
        }
        let fecha = std::fs::metadata(&ruta).and_then(|m| m.modified()).ok();
        if let Some(a) = self.apuntados.iter_mut().find(|a| a.ruta == ruta) {
            (a.fecha, a.tam, a.ventana) = (fecha, tam, ventana as usize);
            return (BIEN, a.id, String::new());
        }
        let n = ws(&format!(r"Local\Bloc.Edita.{:016x}", huella_ruta(&ruta)));
        let cerrojo = Mango(unsafe { CreateMutexW(std::ptr::null(), 1, n.as_ptr()) });
        if cerrojo.0.is_null() || unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
            return r(OCUPADO, "cerrojo");
        }
        let id = loop {
            let id = azar() as u32;
            if id != 0 && !self.apuntados.iter().any(|a| a.id == id) {
                break id;
            }
        };
        // Lo que se dejó sin guardar la otra vez: la vista no edita encima, que se perdería.
        let viejos = ya_editaba == 0 && nota::leer_como(&nombre_aparte(&ruta)).is_some();
        // Sin copia de antes, la que haya será de esta sesión: el cerrojo impide que otra la escriba. Así lo que se manda
        // aparte al irse a otro archivo, ya sin la selección, no se pierde aunque sea antes de la primera copia.
        self.apuntados.push(Apuntado { id, ruta, fecha, tam, ventana: ventana as usize, _cerrojo: cerrojo, escrita: !viejos });
        (if viejos { MIOS_VIEJOS } else { BIEN }, id, String::new())
    }

    fn guardar(&mut self, d: &[u8]) -> Respuesta {
        let (Some(k), Some(&sustituir)) = (self.de(d), d.get(4)) else { return r(NO_VALE, "identificador") };
        let bytes = &d[5..];
        if bytes.len() > TOPE {
            return r(NO_VALE, "grande");
        }
        let (ruta, ventana) = (self.apuntados[k].ruta.clone(), self.apuntados[k].ventana);
        if !self.sigue(k) {
            return r(SOLO_VER, "selección");
        }
        // Se escribe lo que se lee de los bytes: si no vuelven a dar los mismos, no se escribiría lo que se pide.
        let l = fichero::decodificar(bytes);
        let (bom, cuerpo, _) = fichero::codificar(&l.texto, l.cod, l.saltos);
        if [bom, cuerpo].concat() != bytes {
            return r(NO_SE_PUEDE, "codificación");
        }
        let cambiado = |a: &Apuntado| std::fs::metadata(&a.ruta).map_or(true, |m| m.len() != a.tam || m.modified().ok() != a.fecha);
        if sustituir == 0 && cambiado(&self.apuntados[k]) {
            return r(CAMBIADO, "cambiado");
        }
        let disco = leer(&ruta).ok();
        // Lo mismo que hay: ni se escribe ni cuenta como confirmado.
        if disco.as_deref() == Some(bytes) {
            return r(BIEN, "");
        }
        let disco = disco.unwrap_or_default();
        let mut confirmado = false;
        if sustituir != 0 || !self.confirmado(&ruta) {
            if let Some(falta) = self.cancelado(&ruta) {
                return (CANCELADO, falta, "cancelado".into());
            }
            let antes = fichero::decodificar(&disco[..disco.len().min(TOPE)]).texto;
            let lineas = cambiadas(&antes, &l.texto);
            // También cuenta como no si la vista se va con la ventana abierta: si no, cerrar la tubería y volver a
            // pedir sacaría el aviso sin fin.
            if !confirmar(&ruta, ventana, lineas, (self.tubo.0, self.cerrar.0)) {
                return (CANCELADO, self.apuntar_cancelado(&ruta), "cancelado".into());
            }
            // Mientras se pensaba, otro lo ha podido cambiar.
            if sustituir == 0 && cambiado(&self.apuntados[k]) {
                return r(CAMBIADO, "cambiado");
            }
            // Un cambio sin líneas distintas (solo la codificación) no da por confirmado lo que venga después.
            confirmado = lineas > 0;
        }
        match fichero::escribir(&ruta, &l.texto, l.cod, l.saltos) {
            Ok(_) => {
                if confirmado {
                    self.apuntar_confirmado(&ruta);
                }
                let a = &mut self.apuntados[k];
                if let Ok(m) = std::fs::metadata(&ruta) {
                    (a.tam, a.fecha) = (m.len(), m.modified().ok());
                }
                r(BIEN, "")
            }
            Err(fichero::ErrorGuardar::SoloLectura) => r(NO_SE_PUEDE, "solo lectura"),
            Err(fichero::ErrorGuardar::Io(e)) => (NO_SE_PUEDE, 0, e.to_string()),
            Err(fichero::ErrorGuardar::Apartado { .. }) => r(NO_SE_PUEDE, "apartado"),
        }
    }

    /// Los cambios aparte de K14, junto al bloc.ini (%APPDATA%\Bloc): nunca en LocalLow, donde escribe cualquier proceso
    /// de integridad baja.
    fn aparte(&mut self, d: &[u8]) -> Respuesta {
        let Some(k) = self.de(d) else { return r(NO_VALE, "identificador") };
        let bytes = &d[4..];
        if bytes.len() > 2 * TOPE {
            return r(NO_VALE, "grande");
        }
        if !self.apuntados[k].escrita && !self.sigue(k) {
            return r(SOLO_VER, "selección");
        }
        let a = &mut self.apuntados[k];
        let nombre = nombre_aparte(&a.ruta);
        if bytes.is_empty() {
            nota::borrar_como(&nombre);
            a.escrita = true;
            return r(BIEN, "");
        }
        let l = fichero::decodificar(bytes);
        let md = a.ruta.extension().is_some_and(|e| e.eq_ignore_ascii_case("md") || e.eq_ignore_ascii_case("markdown"));
        let n = Nota { texto: l.texto, ruta: Some(a.ruta.clone()), cod: l.cod, saltos: l.saltos, escrito: a.fecha, md, sel: (0, 0), arriba: 0, fecha: SystemTime::now(), serie: 0 };
        match nota::escribir_como(&nombre, &n) {
            Ok(()) => {
                a.escrita = true;
                r(BIEN, "")
            }
            Err(e) => (NO_SE_PUEDE, 0, e.to_string()),
        }
    }

    /// «Abrir en Bloc», con la ruta que apuntó la sesión.
    fn abrir(&mut self, d: &[u8]) -> Respuesta {
        let Some(k) = self.de(d) else { return r(NO_VALE, "identificador") };
        if !self.sigue(k) {
            return r(SOLO_VER, "selección");
        }
        let antes = self.abierto.as_ref().and_then(|f| std::fs::read_to_string(f).ok()).and_then(|t| t.trim().parse::<u64>().ok());
        let ahora = ahora_ms();
        if antes.is_some_and(|t| ahora.checked_sub(t).is_some_and(|d| d < 1000)) {
            return r(NO_SE_PUEDE, "deprisa");
        }
        if let Some(f) = &self.abierto {
            let _ = std::fs::write(f, ahora.to_string());
        }
        match std::env::current_exe().and_then(|exe| Command::new(exe).arg(&self.apuntados[k].ruta).spawn()) {
            Ok(_) => r(BIEN, ""),
            Err(e) => (NO_SE_PUEDE, 0, e.to_string()),
        }
    }
}

/// Comprobación 1: el cliente es de este usuario y de esta sesión de Windows, y no va en un AppContainer.
fn cliente_bueno(pid: u32) -> bool {
    let p = Mango(unsafe { OpenProcess(0x1000, 0, pid) }); // PROCESS_QUERY_LIMITED_INFORMATION
    let yo = unsafe { GetCurrentProcess() };
    match (de_token(p.0, TokenUser), de_token(yo, TokenUser), de_token(p.0, TokenSessionId), de_token(yo, TokenSessionId), de_token(p.0, TokenIsAppContainer)) {
        (Some(suyo), Some(mio), Some(su_sesion), Some(mi_sesion), Some(caja)) => {
            (unsafe { EqualSid(sid(&suyo), sid(&mio)) }) != 0 && su_sesion[0] as u32 == mi_sesion[0] as u32 && caja[0] as u32 == 0
        }
        _ => false,
    }
}

/// El gancho de las pruebas: el ExplorerBrowser con el que prueban no sale en IShellWindows, así que
/// BLOC_GUARDIA_PRUEBA apunta a un archivo con la ruta que hace de seleccionada (y no se mira el Explorador). Solo fuera
/// del escritorio «Default»: las pruebas van en uno oculto, y la guardia de verdad arranca con Windows en
/// WinSta0\Default, donde una variable de entorno no le puede cambiar lo que escribe.
fn prueba() -> Option<PathBuf> {
    let archivo = std::env::var_os("BLOC_GUARDIA_PRUEBA")?;
    let mut b = [0u16; 64];
    let esc = unsafe { GetThreadDesktop(GetCurrentThreadId()) };
    if unsafe { GetUserObjectInformationW(esc, UOI_NAME, b.as_mut_ptr().cast(), 128, &mut 0) } == 0 {
        return None;
    }
    if String::from_utf16_lossy(&b).trim_end_matches('\0').eq_ignore_ascii_case("Default") {
        return None;
    }
    Some(PathBuf::from(std::fs::read_to_string(archivo).ok()?.trim()))
}

fn clase(h: HWND) -> String {
    let mut b = [0u16; 64];
    let n = unsafe { GetClassNameW(h, b.as_mut_ptr(), b.len() as i32) }.max(0) as usize;
    String::from_utf16_lossy(&b[..n])
}

/// El .exe de un proceso.
fn imagen(pid: u32) -> Option<PathBuf> {
    let p = Mango(unsafe { OpenProcess(0x1000, 0, pid) }); // PROCESS_QUERY_LIMITED_INFORMATION
    let mut b = [0u16; 1024];
    let mut n = b.len() as u32;
    (!p.0.is_null() && unsafe { QueryFullProcessImageNameW(p.0, 0, b.as_mut_ptr(), &mut n) } != 0).then(|| crate::w::ruta(&b[..n as usize]))
}

fn de_explorer(h: HWND) -> bool {
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(h, &mut pid) };
    imagen(pid).is_some_and(|i| i.file_name().is_some_and(|f| f.eq_ignore_ascii_case("explorer.exe")))
}

const CLSID_VENTANAS: GUID = GUID::from_u128(0x9BA05972_F6A8_11CF_A442_00A0C90A8F39);
const IID_VENTANAS: GUID = GUID::from_u128(0x85CB6900_4D95_11CF_960C_0080C7F4EE85);
const IID_SERVICIOS: GUID = GUID::from_u128(0x6D5140C1_7436_11CE_8034_00AA006009FA);
const SID_NAVEGADOR: GUID = GUID::from_u128(0x4C96BE40_915C_11CF_99D3_00AA004AE837);
const IID_NAVEGADOR: GUID = GUID::from_u128(0x000214E2_0000_0000_C000_000000000046);
const IID_CARPETA: GUID = GUID::from_u128(0x1AF3A467_214F_4298_908E_06B03E0B39F9);

/// Un VARIANT de 64 bits con un número (VT_I4).
#[repr(C)]
struct Variante {
    vt: u16,
    reservado: [u16; 3],
    valor: i64,
    resto: usize,
}

fn ventana_de(c: &Com) -> HWND {
    let f: unsafe extern "system" fn(*mut c_void, *mut HWND) -> i32 = unsafe { std::mem::transmute(c.metodo(3)) };
    let mut h = std::ptr::null_mut();
    unsafe { f(c.0, &mut h) };
    h
}

/// IShellWindows: 7 get_Count, 8 Item; IServiceProvider: 3 QueryService; IShellBrowser e IShellView: 3 GetWindow;
/// IShellBrowser: 15 QueryActiveShellView.
fn seleccionado(h: HWND) -> Option<PathBuf> {
    let mut p = std::ptr::null_mut();
    let ventanas = Com::de(unsafe { CoCreateInstance(&CLSID_VENTANAS, std::ptr::null_mut(), CLSCTX_ALL, &IID_VENTANAS, &mut p) }, p)?;
    let cuantas: unsafe extern "system" fn(*mut c_void, *mut i32) -> i32 = unsafe { std::mem::transmute(ventanas.metodo(7)) };
    let item: unsafe extern "system" fn(*mut c_void, Variante, *mut *mut c_void) -> i32 = unsafe { std::mem::transmute(ventanas.metodo(8)) };
    let mut n = 0;
    unsafe { cuantas(ventanas.0, &mut n) };
    for i in 0..n {
        let mut p = std::ptr::null_mut();
        let Some(d) = Com::de(unsafe { item(ventanas.0, Variante { vt: 3, reservado: [0; 3], valor: i as i64, resto: 0 }, &mut p) }, p) else { continue };
        let Some(servicios) = d.pedir(&IID_SERVICIOS) else { continue };
        let pedir: unsafe extern "system" fn(*mut c_void, *const GUID, *const GUID, *mut *mut c_void) -> i32 = unsafe { std::mem::transmute(servicios.metodo(3)) };
        let mut p = std::ptr::null_mut();
        let Some(navegador) = Com::de(unsafe { pedir(servicios.0, &SID_NAVEGADOR, &IID_NAVEGADOR, &mut p) }, p) else { continue };
        let Some(vista) = navegador.dar(15) else { continue };
        let panel = ventana_de(&vista);
        // Con pestañas, cada una tiene la suya (ShellTabWindowClass), y solo se ve la de la activa.
        let mut pestana = unsafe { GetParent(panel) };
        while !pestana.is_null() && clase(pestana) != "ShellTabWindowClass" {
            pestana = unsafe { GetParent(pestana) };
        }
        if pestana.is_null() {
            pestana = ventana_de(&navegador);
        }
        if unsafe { IsWindowVisible(panel) } != 0 && (pestana == h || unsafe { IsChild(pestana, h) } != 0) {
            return uno_de_disco(&vista.pedir(&IID_CARPETA)?);
        }
    }
    None
}

/// Lo seleccionado, si es uno solo y de disco. IFolderView2: 32 GetSelection; IShellItemArray: 7 GetCount, 8 GetItemAt;
/// IShellItem: 5 GetDisplayName.
fn uno_de_disco(carpeta: &Com) -> Option<PathBuf> {
    let seleccion: unsafe extern "system" fn(*mut c_void, i32, *mut *mut c_void) -> i32 = unsafe { std::mem::transmute(carpeta.metodo(32)) };
    let mut p = std::ptr::null_mut();
    let lista = Com::de(unsafe { seleccion(carpeta.0, 0, &mut p) }, p)?;
    let cuantos: unsafe extern "system" fn(*mut c_void, *mut u32) -> i32 = unsafe { std::mem::transmute(lista.metodo(7)) };
    let mut n = 0u32;
    if unsafe { cuantos(lista.0, &mut n) } < 0 || n != 1 {
        return None;
    }
    let en: unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> i32 = unsafe { std::mem::transmute(lista.metodo(8)) };
    let mut p = std::ptr::null_mut();
    let item = Com::de(unsafe { en(lista.0, 0, &mut p) }, p)?;
    let nombre: unsafe extern "system" fn(*mut c_void, u32, *mut *mut u16) -> i32 = unsafe { std::mem::transmute(item.metodo(5)) };
    let mut s = std::ptr::null_mut();
    if unsafe { nombre(item.0, 0x8005_8000, &mut s) } < 0 || s.is_null() {
        return None; // SIGDN_FILESYSPATH: solo lo que está en disco
    }
    let largo = (0..).take_while(|&i| unsafe { *s.add(i) } != 0).count();
    let ruta = crate::w::ruta(unsafe { std::slice::from_raw_parts(s, largo) });
    unsafe { CoTaskMemFree(s.cast()) };
    Some(ruta)
}

/// Comprobaciones 4 a 6: dice qué falla.
fn ruta_buena(ruta: &Path) -> Result<(), &'static str> {
    // Solo C:\… o \\servidor\…: \\?\ y \\.\ se saltan lo que Windows hace con las rutas.
    let w: Vec<u16> = ruta.as_os_str().encode_wide().collect();
    let unidad = w.len() > 3 && matches!(w[0], 65..=90 | 97..=122) && w[1] == b':' as u16 && w[2] == b'\\' as u16;
    let red = w.starts_with(&[92, 92]) && !matches!(w.get(2), Some(&63) | Some(&46));
    if !(unidad || red) || ruta.components().any(|c| matches!(c, Component::ParentDir | Component::CurDir)) {
        return Err("ruta");
    }
    for a in ruta.ancestors().filter(|a| a.parent().is_some()) {
        let mut d: WIN32_FIND_DATAW = unsafe { std::mem::zeroed() };
        let b = unsafe { FindFirstFileW(ws_os(a.as_os_str()).as_ptr(), &mut d) };
        if b == INVALID_HANDLE_VALUE {
            return Err("ruta");
        }
        unsafe { FindClose(b) };
        // Fuera los enlaces simbólicos (también los de WSL) y las uniones; lo demás con reparse point (OneDrive y otras
        // nubes) es un archivo de verdad.
        if d.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0 && matches!(d.dwReserved0, 0xA000_000C | 0xA000_0003 | 0xA000_001D) {
            return Err("enlace");
        }
    }
    let real = minusculas(&std::fs::canonicalize(ruta).map_err(|_| "ruta")?);
    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    let fuera = [
        Some(std::env::temp_dir()),
        local.as_ref().map(|l| l.join(r"Microsoft\Windows\INetCache")),
        local.as_ref().and_then(|l| Some(l.parent()?.join("LocalLow"))),
    ];
    if fuera.into_iter().flatten().filter_map(|p| std::fs::canonicalize(p).ok()).any(|p| real.starts_with(minusculas(&p))) {
        return Err("temporal");
    }
    let ext = ruta.extension().map(|e| format!(".{}", e.to_string_lossy().to_lowercase()));
    // Fuera las de guiones y de instalar, que se ejecutan: decidido en V0 por seguridad, se puede cambiar. Y lo que
    // Windows tiene por peligroso al abrirlo.
    let ejecutable = |e: &str| matches!(e, ".ps1" | ".psm1" | ".psd1" | ".ps1xml" | ".pssc" | ".psrc" | ".cdxml" | ".inf") || unsafe { AssocIsDangerous(ws(e).as_ptr()) } != 0;
    if !ext.is_some_and(|e| !ejecutable(&e) && crate::instalar::vistas().contains(&e)) {
        return Err("extensión");
    }
    let m = std::fs::metadata(ruta).map_err(|_| "ruta")?;
    if !m.is_file() {
        return Err("ruta");
    }
    if m.permissions().readonly() {
        return Err("solo lectura");
    }
    if m.len() > TOPE as u64 {
        return Err("grande");
    }
    Ok(())
}

/// Cuántas líneas cambian: las de en medio, entre lo que empieza y acaba igual.
pub fn cambiadas(antes: &[u16], ahora: &[u16]) -> usize {
    let a: Vec<&[u16]> = antes.split(|&c| c == 13).collect();
    let b: Vec<&[u16]> = ahora.split(|&c| c == 13).collect();
    let ini = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let fin = a[ini..].iter().rev().zip(b[ini..].iter().rev()).take_while(|(x, y)| x == y).count();
    (a.len() - ini - fin).max(b.len() - ini - fin)
}

// --- La confirmación ---

const TEXTO: i32 = 20;
const CARPETA: i32 = 21;
const LINEAS: i32 = 22;
const SS_NOPREFIX: u32 = 0x80;

thread_local!(static VIGILAR: std::cell::Cell<(HANDLE, HANDLE)> = const { std::cell::Cell::new((std::ptr::null_mut(), std::ptr::null_mut())) });

/// Una ventana de la sesión, encima de todo y sin dueño (no deshabilita el Explorador). Se cancela sola si la vista
/// cierra la tubería o la guardia se cierra: si no, la sesión se quedaría esperando a alguien que ya no está.
fn confirmar(ruta: &Path, ventana: usize, lineas: usize, vigilar: (HANDLE, HANDLE)) -> bool {
    VIGILAR.set(vigilar);
    let t = t();
    let nombre = ruta.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    let carpeta = ruta.parent().map_or_else(String::new, |c| acortar(&c.to_string_lossy()));
    let cuantas = if lineas == 1 { t.confirmar_linea.to_string() } else { con(t.confirmar_lineas, lineas) };
    let mut p = Plantilla::nueva("Bloc", 250, 82, 0);
    p.control(ESTATICO, &con(t.confirmar, nombre), TEXTO, SS_NOPREFIX, 7, 7, 236, 26);
    p.control(ESTATICO, &con(t.confirmar_carpeta, carpeta), CARPETA, SS_NOPREFIX, 7, 36, 236, 10);
    p.control(ESTATICO, &cuantas, LINEAS, SS_NOPREFIX, 7, 48, 236, 10);
    // Sin la «&»: pasado el segundo, una «g» que se venía tecleando no guarda.
    p.control(BOTON, &limpio(t.b_guardar), IDOK, WS_TABSTOP | WS_DISABLED | BS_PUSHBUTTON as u32, 139, 62, 50, 14);
    p.control(BOTON, t.cancelar, IDCANCEL, WS_TABSTOP | BS_DEFPUSHBUTTON as u32, 193, 62, 50, 14);
    let plantilla = p.hecha();
    let r = unsafe { DialogBoxIndirectParamW(GetModuleHandleW(std::ptr::null()), plantilla.as_ptr() as *const DLGTEMPLATE, std::ptr::null_mut(), Some(proc_confirmar), ventana as isize) };
    r == IDOK as isize
}

unsafe extern "system" fn proc_confirmar(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> isize {
    seguro(|| confirmacion(h, m, wp, lp), || 0)
}

fn confirmacion(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> isize {
    match m {
        WM_INITDIALOG => unsafe {
            let mut v = RECT { left: 0, top: 0, right: 0, bottom: 0 };
            let mut d = v;
            if GetWindowRect(GetAncestor(lp as HWND, GA_ROOT), &mut v) == 0 {
                SystemParametersInfoW(SPI_GETWORKAREA, 0, (&raw mut v).cast(), 0);
            }
            GetWindowRect(h, &mut d);
            let (ancho, alto) = (d.right - d.left, d.bottom - d.top);
            SetWindowPos(h, HWND_TOPMOST, (v.left + v.right - ancho) / 2, (v.top + v.bottom - alto) / 2, 0, 0, SWP_NOSIZE);
            SetForegroundWindow(h);
            // Cancelar, el de por defecto y con el foco; Guardar, apagado el primer segundo: lo que se estaba tecleando o
            // pulsando en la vista no guarda.
            SendMessageW(h, DM_SETDEFID, IDCANCEL as usize, 0);
            SetFocus(GetDlgItem(h, IDCANCEL));
            SetTimer(h, 1, 1000, None);
            SetTimer(h, 2, 500, None);
            0
        },
        WM_TIMER if wp == 2 => unsafe {
            let (tubo, cerrar) = VIGILAR.get();
            let ida = PeekNamedPipe(tubo, std::ptr::null_mut(), 0, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut()) == 0;
            if ida || !cerrar.is_null() && WaitForSingleObject(cerrar, 0) == WAIT_OBJECT_0 {
                EndDialog(h, IDCANCEL as isize);
            }
            0
        },
        WM_TIMER => unsafe {
            KillTimer(h, 1);
            EnableWindow(GetDlgItem(h, IDOK), 1);
            0
        },
        // Guardar tampoco vale con otra tecla mientras está apagado; cancelar, siempre.
        WM_COMMAND => {
            let id = (wp & 0xFFFF) as i32;
            if id == IDCANCEL || id == IDOK && unsafe { IsWindowEnabled(GetDlgItem(h, IDOK)) } != 0 {
                unsafe { EndDialog(h, id as isize) };
            }
            1
        }
        _ => 0,
    }
}
