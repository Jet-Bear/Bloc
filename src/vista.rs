// K14 con V0 (1.5): editar en la vista previa del Explorador. La vista va con integridad baja y no escribe: al primer
// intento de cambiar el texto pide una sesión a la guardia (guardia.rs) y, si se la da, deja editar. Guardar, los
// cambios aparte y «Abrir en Bloc» se le piden a ella, por la tubería y en un hilo aparte: la ventana nunca espera.
// Abajo, una franja con lo que pasa y sus botones. Diseño en privado\DISENO-K14.md y privado\DISENO-V0-GUARDIA.md.
use std::cell::RefCell;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, SIZE, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{CreateFontIndirectW, CreateSolidBrush, DeleteObject, GetDC, GetTextExtentPoint32W, InvalidateRect, ReleaseDC, SelectObject, SetBkColor, SetTextColor, HBRUSH, HDC, HFONT};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::fichero::{self, Cod};
use crate::guardia::{self, ABRIR, APARTE, BIEN, CAMBIADO, CANCELADO, GUARDAR, MIOS_VIEJOS, NO_VALE, SESION, SOLTAR};
use crate::textos::t;
use crate::w::{con, enviar, ws};
use crate::{barras, editor, previa, tema, ventana};

/// Ha llegado una respuesta de la guardia: el hilo la deja en el canal y avisa a la ventana de la vista.
pub const WM_GUARDIA: u32 = WM_APP + 23;

const SS_NOPREFIX: u32 = 0x80;
const SS_CENTERIMAGE: u32 = 0x200;
const SS_ENDELLIPSIS: u32 = 0x4000;

// La etiqueta de la franja y, a continuación, sus botones.
const ID: u16 = 0x7F00;
const B_GUARDAR: u16 = ID + 1;
const B_DESCARTAR: u16 = ID + 2;
const B_ABRIR: u16 = ID + 3;
const B_SUSTITUIR: u16 = ID + 4;
const B_REINTENTAR: u16 = ID + 5;
const B_UTF8: u16 = ID + 6;
const B_COPIAR: u16 = ID + 7;

/// Lo escrito va a los cambios aparte cuando se deja de escribir este rato, y sin seguir escribiendo más de `TOPE`
/// desde la primera tecla sin copiar.
const PAUSA: Duration = Duration::from_secs(2);
const TOPE: Duration = Duration::from_secs(30);

#[derive(Clone, Copy, PartialEq)]
enum Estado {
    Ver,
    Pidiendo,
    SoloVer,
    Editando,
    /// Hay cambios aparte de antes: hasta que se abran en Bloc o se descarten, no se edita.
    Viejos,
}

#[derive(Clone, Copy, PartialEq)]
enum Franja {
    Nada,
    SinGuardar,
    Guardando,
    Guardado,
    Cambiado,
    NoSePuede,
    NoCabe,
    MiosViejos,
    /// La guardia ha dicho que no: Guardar vuelve cuando ella vuelva a preguntar.
    Cancelado,
    /// Sin la guardia ni otra sesión: solo queda llevarse lo escrito por el portapapeles, y luego ya se ha llevado.
    SinGuardia,
    Copiado,
    SoloVer(&'static str),
}

struct Vista {
    /// Lo leído del archivo, tal cual (lo último guardado, después de guardar).
    bytes: Vec<u8>,
    /// Su texto, desde que se edita: si lo escrito vuelve a ser esto, no hay nada que guardar.
    texto: Vec<u16>,
    nombre: String,
    md: bool,
    /// Si está entero y es texto: lo demás solo se ve.
    editable: bool,
    estado: Estado,
    franja: Franja,
    /// Las peticiones al hilo de la tubería y sus respuestas, mientras hay sesión.
    canal: Option<Canal>,
    hilo: Option<JoinHandle<()>>,
    /// Los mensajes que han pedido editar mientras se pedía la sesión: se repiten en su orden cuando la guardia la da.
    pendientes: Vec<(u32, WPARAM, LPARAM)>,
    /// Hay algo escrito que no se ha mandado a guardar.
    cambiado: bool,
    /// La primera tecla sin copiar, la última y el reloj que lleva lo escrito a los cambios aparte (0 si no hay).
    primera: Option<Instant>,
    ultima: Option<Instant>,
    reloj: usize,
    /// Lo mandado a guardar, hasta que la guardia conteste.
    enviado: Option<Vec<u8>>,
    /// Lo último que se ha intentado guardar (sustituir, en UTF-8): lo repite «Reintentar».
    ultimo: (bool, bool),
    /// «Descartar» pulsado una vez: la segunda descarta.
    seguro: bool,
    controles: Vec<HWND>,
    fuente: HFONT,
    pincel: (u32, HBRUSH),
}

type Canal = (Sender<(u8, Vec<u8>)>, Receiver<(u8, Option<(u8, u32)>)>);

thread_local!(static V: RefCell<Vista> = const { RefCell::new(Vista {
    bytes: Vec::new(),
    texto: Vec::new(),
    nombre: String::new(),
    md: false,
    editable: false,
    estado: Estado::Ver,
    franja: Franja::Nada,
    canal: None,
    hilo: None,
    pendientes: Vec::new(),
    cambiado: false,
    primera: None,
    ultima: None,
    reloj: 0,
    enviado: None,
    ultimo: (false, false),
    seguro: false,
    controles: Vec::new(),
    fuente: std::ptr::null_mut(),
    pincel: (0, std::ptr::null_mut()),
}) });

fn v<R>(f: impl FnOnce(&mut Vista) -> R) -> R {
    V.with(|x| f(&mut x.borrow_mut()))
}

/// Lo que enseña ahora la vista (previa.rs): los bytes leídos, el nombre del archivo y si se puede editar.
pub fn leido(bytes: Vec<u8>, nombre: String, md: bool, editable: bool) {
    v(|x| (x.bytes, x.nombre, x.md, x.editable) = (bytes, nombre, md, editable));
}

/// El hilo de la tubería: cada petición en su orden, y su respuesta a la ventana. Acaba cuando la vista suelta el canal.
fn trabajar(pedidos: Receiver<(u8, Vec<u8>)>, respuestas: Sender<(u8, Option<(u8, u32)>)>, ventana: usize) {
    let mut tubo = None;
    let mut id = 0u32;
    // Lo de SESION, al día con lo último guardado: con ello se pide otra si la tubería se rompe.
    let mut sesion = Vec::new();
    for (orden, datos) in pedidos {
        let r = if orden == SESION {
            sesion = datos.clone();
            tubo = guardia::conectar();
            tubo.as_mut().and_then(|f| guardia::pedir(f, SESION, &sesion))
        } else {
            let pedir = |tubo: &mut Option<std::fs::File>, id: u32| {
                let d = if orden == SOLTAR { Vec::new() } else { [&id.to_le_bytes()[..], &datos[..]].concat() };
                tubo.as_mut().and_then(|f| guardia::pedir(f, orden, &d))
            };
            let mut r = pedir(&mut tubo, id);
            // Sin respuesta, la guardia ya no está (se ha reiniciado al poner Bloc al día, o se ha quitado la opción); sin
            // el identificador, la tubería es de otra sesión que no llegó a darlo. Otra sesión, que sabe que la copia
            // aparte es de esta vista, y la orden otra vez.
            let rota = r.as_ref().is_none_or(|(c, _, que)| *c == NO_VALE && que == "identificador");
            if rota && orden != SOLTAR && sesion.len() > 24 {
                sesion[24] = 1;
                tubo = guardia::conectar();
                match tubo.as_mut().and_then(|f| guardia::pedir(f, SESION, &sesion)) {
                    Some((BIEN, nuevo, _)) => {
                        id = nuevo;
                        r = pedir(&mut tubo, id);
                    }
                    // Sin sesión, la orden siguiente lo vuelve a intentar desde el principio; y esta, sin respuesta.
                    _ => (tubo, r) = (None, None),
                }
            }
            r
        };
        match (orden, &r) {
            (SESION, Some((BIEN | MIOS_VIEJOS, valor, _))) => id = *valor,
            // Guardado: la copia aparte sobra, también si la vista ya no escucha. Lo escrito después va detrás en la cola.
            (GUARDAR, Some((BIEN, _, _))) if sesion.len() > 24 && !datos.is_empty() => {
                sesion[8..16].copy_from_slice(&(datos.len() as u64 - 1).to_le_bytes());
                sesion[16..24].copy_from_slice(&guardia::huella(&datos[1..]).to_le_bytes());
                if let Some(f) = tubo.as_mut() {
                    guardia::pedir(f, APARTE, &id.to_le_bytes());
                }
            }
            _ => {}
        }
        let _ = respuestas.send((orden, r.map(|r| (r.0, r.1))));
        unsafe { PostMessageW(ventana as HWND, WM_GUARDIA, 0, 0) };
    }
}

fn mandar(orden: u8, datos: Vec<u8>) {
    v(|x| {
        if let Some((pedidos, _)) = &x.canal {
            let _ = pedidos.send((orden, datos));
        }
    });
}

/// Un intento de cambiar el texto en la vista sin editar (editor.rs), con el mensaje que lo hace. Si se puede editar,
/// pide la sesión y el mensaje se repite cuando la guardia conteste. Verdadero si el mensaje no debe seguir.
pub fn editar(m: u32, wp: WPARAM, lp: LPARAM) -> bool {
    match v(|x| x.estado) {
        Estado::Pidiendo => {
            v(|x| {
                // El carácter de Intro o Retroceso que sigue a su tecla: al repetirla, ya lo hace ella.
                let de_su_tecla = m == WM_CHAR && matches!(wp, 8 | 13) && x.pendientes.last().is_some_and(|&(antes, tecla, _)| antes == WM_KEYDOWN && tecla == wp);
                if !de_su_tecla {
                    x.pendientes.push((m, wp, lp));
                }
            });
            return true;
        }
        Estado::Viejos => return true,
        Estado::SoloVer | Estado::Editando => return false,
        Estado::Ver => {}
    }
    let t = t();
    if !crate::instalar::editar_vista() {
        solo_ver(t.vista_solo_ver);
        return false;
    }
    previa::poner_todo();
    let Some(datos) = v(|x| fiel(x).then(|| sesion(x))) else {
        solo_ver(t.vista_no_comprobar);
        return false;
    };
    let h = ventana::app().hwnd.get() as usize;
    let (pedidos, de_la_vista) = channel();
    let (al_hilo, respuestas) = channel();
    let hilo = std::thread::spawn(move || trabajar(de_la_vista, al_hilo, h));
    let _ = pedidos.send((SESION, datos));
    v(|x| (x.canal, x.hilo, x.pendientes, x.estado) = (Some((pedidos, respuestas)), Some(hilo), vec![(m, wp, lp)], Estado::Pidiendo));
    true
}

/// Solo se edita lo que vuelve a dar los mismos bytes y se ve tal cual: si no, guardar cambiaría lo que no se ha tocado.
fn fiel(x: &mut Vista) -> bool {
    let l = fichero::decodificar(&x.bytes);
    let (bom, cuerpo, cod) = fichero::codificar(&l.texto, l.cod, l.saltos);
    let si = x.editable && cod == l.cod && [bom, cuerpo].concat() == x.bytes && ventana::texto() == l.texto;
    x.texto = l.texto;
    si
}

/// SESION: la ventana de la vista, el tamaño y la huella de lo leído y el nombre del archivo.
fn sesion(x: &Vista) -> Vec<u8> {
    let mut d = Vec::new();
    d.extend((ventana::app().hwnd.get() as u64).to_le_bytes());
    d.extend((x.bytes.len() as u64).to_le_bytes());
    d.extend(guardia::huella(&x.bytes).to_le_bytes());
    d.push(0);
    d.extend(x.nombre.encode_utf16().flat_map(u16::to_le_bytes));
    d
}

fn solo_ver(texto: &'static str) {
    v(|x| x.estado = Estado::SoloVer);
    poner(Franja::SoloVer(texto));
}

/// WM_GUARDIA.
pub fn respuesta() {
    while let Some((orden, codigo)) = v(|x| x.canal.as_ref().and_then(|(_, r)| r.try_recv().ok())) {
        match (orden, codigo.map(|c| c.0)) {
            (SESION, Some(BIEN)) => {
                let p = v(|x| {
                    x.estado = Estado::Editando;
                    std::mem::take(&mut x.pendientes)
                });
                ventana::vista_editar(true);
                // De una en una y ya atendida cada una: puestas en la cola, un Intro o Retroceso que atiende Bloc se
                // llevaría las letras de detrás.
                for (m, wp, lp) in p {
                    unsafe { SendMessageW(ventana::app().ed.get(), m, wp, lp) };
                }
            }
            (SESION, Some(MIOS_VIEJOS)) => {
                v(|x| (x.estado, x.pendientes) = (Estado::Viejos, Vec::new()));
                poner(Franja::MiosViejos);
            }
            (SESION, c) => {
                soltar();
                let t = t();
                solo_ver(if c.is_none() { t.vista_solo_ver } else { t.vista_no_comprobar });
            }
            (GUARDAR, _) => guardado(codigo),
            // Ni la guardia ni otra sesión: lo escrito no va a ningún sitio, y que no lo parezca.
            (APARTE | ABRIR, None) if v(|x| x.estado == Estado::Editando) => poner(Franja::SinGuardia),
            (APARTE | ABRIR, Some(NO_VALE)) if v(|x| x.estado == Estado::Editando) => poner(Franja::NoSePuede),
            _ => {}
        }
    }
}

fn guardado(c: Option<(u8, u32)>) {
    let enviado = v(|x| x.enviado.take());
    let f = if c.is_some_and(|c| c.0 == BIEN) {
        // La copia aparte ya la ha borrado el hilo de la tubería.
        let cambiado = v(|x| {
            x.bytes = enviado.unwrap_or_default();
            x.texto = fichero::decodificar(&x.bytes).texto;
            x.cambiado
        });
        if cambiado {
            Franja::SinGuardar
        } else {
            reloj(2000, sin_guardado);
            Franja::Guardado
        }
    } else {
        v(|x| x.cambiado = true);
        match c {
            Some((CAMBIADO, _)) => Franja::Cambiado,
            // Hasta que pase el plazo, Guardar no haría nada: la guardia contestaría que no sin preguntar.
            Some((CANCELADO, falta)) => {
                reloj(falta.max(1), sin_cancelado);
                Franja::Cancelado
            }
            None => Franja::SinGuardia,
            _ => Franja::NoSePuede,
        }
    };
    poner(f);
}

unsafe extern "system" fn sin_cancelado(_: HWND, _: u32, id: usize, _: u32) {
    unsafe { KillTimer(std::ptr::null_mut(), id) };
    if v(|x| x.franja == Franja::Cancelado) {
        poner(Franja::SinGuardar);
    }
}

/// Lo escrito ha cambiado (ventana::al_cambiar).
pub fn cambio() {
    // Deshacer hasta como estaba: nada que guardar ni que tener aparte. El largo primero, que es lo barato.
    let igual = v(|x| x.estado == Estado::Editando && ventana::largo() == x.texto.len()) && v(|x| ventana::texto() == x.texto);
    if igual {
        let (antes, f) = v(|x| {
            x.seguro = false;
            (std::mem::replace(&mut x.cambiado, false), x.franja)
        });
        if antes {
            mandar(APARTE, Vec::new());
        }
        if f == Franja::SinGuardar {
            poner(Franja::Nada);
        }
        return;
    }
    let (f, armar) = v(|x| {
        let ahora = Instant::now();
        x.cambiado = true;
        x.seguro = false;
        x.primera = x.primera.or(Some(ahora));
        x.ultima = Some(ahora);
        (x.franja, x.reloj == 0)
    });
    if armar {
        let r = reloj(PAUSA.as_millis() as u32, copiar);
        v(|x| x.reloj = r);
    }
    if matches!(f, Franja::Nada | Franja::Guardado) {
        poner(Franja::SinGuardar);
    }
}

/// El reloj de los cambios aparte: si se ha seguido escribiendo, espera a la pausa (sin pasar de 30 s desde la primera
/// tecla); si no, lo escrito va aparte, por si la vista acaba de golpe.
unsafe extern "system" fn copiar(_: HWND, _: u32, id: usize, _: u32) {
    unsafe { KillTimer(std::ptr::null_mut(), id) };
    let falta = v(|x| PAUSA.saturating_sub(x.ultima.map_or(PAUSA, |u| u.elapsed())).min(TOPE.saturating_sub(x.primera.map_or(TOPE, |p| p.elapsed()))));
    if !falta.is_zero() {
        let r = reloj(falta.as_millis().max(1) as u32, copiar);
        v(|x| x.reloj = r);
        return;
    }
    v(|x| (x.reloj, x.primera) = (0, None));
    if v(|x| x.estado == Estado::Editando && x.cambiado) {
        aparte();
    }
}

/// Ctrl+S: sin cambios no hace nada.
pub fn guardar() {
    if v(|x| x.estado == Estado::Editando && x.cambiado) {
        guardar_como(false, false);
    }
}

fn guardar_como(sustituir: bool, utf8: bool) {
    if v(|x| x.enviado.is_some()) {
        return;
    }
    let Some(bytes) = codificado(utf8) else {
        poner(Franja::NoCabe);
        return;
    };
    if bytes.len() > guardia::TOPE {
        poner(Franja::NoSePuede);
        return;
    }
    // La confirmación la saca la sesión de la guardia, que es otro proceso: sin esto se quedaría detrás.
    unsafe { AllowSetForegroundWindow(ASFW_ANY) };
    let d = [&[sustituir as u8][..], &bytes[..]].concat();
    // Aparte antes de guardar: si la vista se va con la confirmación abierta, lo escrito no se pierde.
    mandar(APARTE, bytes.clone());
    v(|x| (x.enviado, x.cambiado, x.ultimo) = (Some(bytes), false, (sustituir, utf8)));
    mandar(GUARDAR, d);
    reloj(300, con_guardando);
}

/// El texto de ahora como se escribiría: con la codificación y los saltos del archivo, o en UTF-8. Nada si no cabe.
fn codificado(utf8: bool) -> Option<Vec<u8>> {
    let l = v(|x| fichero::decodificar(&x.bytes));
    let cod = if utf8 { Cod::Utf8 } else { l.cod };
    let (bom, cuerpo, usada) = fichero::codificar(&ventana::texto(), cod, l.saltos);
    (usada == cod).then(|| [bom, cuerpo].concat())
}

/// Lo escrito, a los cambios aparte de la guardia.
fn aparte() {
    if let Some(b) = codificado(false).or_else(|| codificado(true)).filter(|b| b.len() <= 2 * guardia::TOPE) {
        mandar(APARTE, b);
    }
}

fn reloj(ms: u32, f: unsafe extern "system" fn(HWND, u32, usize, u32)) -> usize {
    unsafe { SetTimer(std::ptr::null_mut(), 0, ms, Some(f)) }
}

/// «Guardando…» solo si tarda.
unsafe extern "system" fn con_guardando(_: HWND, _: u32, id: usize, _: u32) {
    unsafe { KillTimer(std::ptr::null_mut(), id) };
    if v(|x| x.enviado.is_some()) {
        poner(Franja::Guardando);
    }
}

unsafe extern "system" fn sin_guardado(_: HWND, _: u32, id: usize, _: u32) {
    unsafe { KillTimer(std::ptr::null_mut(), id) };
    if v(|x| x.franja == Franja::Guardado) {
        poner(Franja::Nada);
    }
}

/// Un botón de la franja.
pub fn boton(id: u16) {
    let seguro = v(|x| std::mem::replace(&mut x.seguro, false));
    match id {
        B_GUARDAR => guardar_como(false, false),
        B_SUSTITUIR => guardar_como(true, false),
        B_UTF8 => guardar_como(false, true),
        B_REINTENTAR => {
            let (sustituir, utf8) = v(|x| x.ultimo);
            guardar_como(sustituir, utf8);
        }
        B_DESCARTAR if seguro => descartar(),
        B_DESCARTAR => {
            v(|x| x.seguro = true);
            poner(v(|x| x.franja));
        }
        B_ABRIR => {
            // Lo escrito pasa a Bloc: si no, al soltar volvería a los cambios aparte encima de lo que se haga allí.
            if v(|x| x.cambiado) {
                aparte();
                v(|x| x.cambiado = false);
            }
            unsafe { AllowSetForegroundWindow(ASFW_ANY) };
            mandar(ABRIR, Vec::new());
        }
        B_COPIAR => {
            let a = ventana::app();
            if editor::copiar_texto(a.hwnd.get(), &fichero::con_saltos(&ventana::texto(), fichero::Saltos::Crlf)) {
                poner(Franja::Copiado);
            }
        }
        _ => return,
    }
    unsafe { SetFocus(ventana::app().ed.get()) };
}

/// Vuelve a lo leído. Si el archivo ha cambiado fuera, además deja de editar: lo que hay en disco ya no es lo que se ve.
fn descartar() {
    // Los cambios aparte de antes, fuera: ya se puede editar.
    if v(|x| x.estado == Estado::Viejos) {
        mandar(APARTE, Vec::new());
        v(|x| x.estado = Estado::Editando);
        ventana::vista_editar(true);
        poner(Franja::Nada);
        return;
    }
    let (l, md, fuera) = v(|x| (fichero::decodificar(&x.bytes), x.md, x.franja == Franja::Cambiado));
    ventana::vista_cargar(l, md);
    v(|x| x.cambiado = false);
    mandar(APARTE, Vec::new());
    if fuera {
        soltar();
    } else {
        poner(Franja::Nada);
    }
}

/// Otro archivo, ninguno o la vista se va: deja de editar, y lo que no se ha guardado queda en los cambios aparte.
pub fn soltar() {
    let (estado, cambiado, franja) = v(|x| (x.estado, x.cambiado, x.franja));
    if estado == Estado::Editando && cambiado {
        aparte();
    }
    mandar(SOLTAR, Vec::new());
    v(|x| {
        if x.reloj != 0 {
            unsafe { KillTimer(std::ptr::null_mut(), x.reloj) };
        }
        (x.canal, x.hilo, x.pendientes, x.enviado, x.cambiado, x.seguro, x.estado, x.reloj, x.primera, x.ultima) = (None, None, Vec::new(), None, false, false, Estado::Ver, 0, None, None);
    });
    if estado == Estado::Editando {
        ventana::vista_editar(false);
    }
    if franja != Franja::Nada {
        poner(Franja::Nada);
    }
}

/// La ventana de la vista se va (WM_DESTROY, o al apagar): como soltar, pero espera un poco a que el hilo de la tubería
/// mande lo que tenga en la cola; el proceso acaba enseguida.
pub fn irse() {
    let hilo = v(|x| x.hilo.take());
    soltar();
    if let Some(h) = hilo {
        let fin = Instant::now() + Duration::from_secs(1);
        while !h.is_finished() && Instant::now() < fin {
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

// --- La franja ---

/// Los botones de cada estado, en su orden.
fn botones(f: Franja) -> &'static [u16] {
    match f {
        Franja::SinGuardar => &[B_GUARDAR, B_DESCARTAR, B_ABRIR],
        Franja::Cambiado => &[B_SUSTITUIR, B_ABRIR, B_DESCARTAR],
        Franja::NoSePuede => &[B_REINTENTAR, B_ABRIR],
        Franja::NoCabe => &[B_UTF8, B_ABRIR],
        Franja::MiosViejos => &[B_ABRIR, B_DESCARTAR],
        Franja::Cancelado => &[B_DESCARTAR, B_ABRIR],
        Franja::SinGuardia | Franja::Copiado => &[B_REINTENTAR, B_COPIAR],
        _ => &[],
    }
}

fn poner(f: Franja) {
    let (vacia, seguro, nombre) = v(|x| {
        x.franja = f;
        (x.controles.is_empty(), x.seguro, x.nombre.clone())
    });
    if vacia && f == Franja::Nada {
        return;
    }
    let a = ventana::app();
    if vacia {
        crear(a.hwnd.get(), a.cfg.borrow().noche);
    }
    let t = t();
    let texto = match f {
        Franja::Nada => String::new(),
        Franja::SinGuardar => t.franja_sin_guardar.into(),
        Franja::Guardando => t.guardando.into(),
        Franja::Guardado => t.guardado.into(),
        Franja::Cambiado => t.franja_cambiado.into(),
        Franja::NoSePuede | Franja::SinGuardia => con(t.no_guardar, nombre),
        Franja::Copiado => t.franja_copiado.into(),
        Franja::NoCabe => t.franja_no_cabe.into(),
        Franja::MiosViejos => t.franja_mios_viejos.into(),
        Franja::Cancelado => t.franja_cancelado.into(),
        Franja::SoloVer(s) => s.into(),
    };
    let rotulos = [t.b_guardar, if seguro { t.b_descartar_seguro } else { t.b_descartar }, t.b_abrir_en_bloc, t.b_sustituir_mio, t.b_reintentar, t.b_guardar_utf8, t.b_copiar_escrito];
    let c = v(|x| x.controles.clone());
    unsafe {
        SetWindowTextW(c[0], ws(&texto).as_ptr());
        ShowWindow(c[0], if f == Franja::Nada { SW_HIDE } else { SW_SHOWNA });
        for (i, r) in rotulos.iter().enumerate() {
            SetWindowTextW(c[i + 1], ws(r).as_ptr());
            ShowWindow(c[i + 1], if botones(f).contains(&(ID + 1 + i as u16)) { SW_SHOWNA } else { SW_HIDE });
        }
    }
    ventana::colocar();
}

fn crear(padre: HWND, noche: bool) {
    let mut ncm: NONCLIENTMETRICSW = unsafe { std::mem::zeroed() };
    ncm.cbSize = std::mem::size_of::<NONCLIENTMETRICSW>() as u32;
    let fuente = unsafe {
        SystemParametersInfoW(SPI_GETNONCLIENTMETRICS, ncm.cbSize, &mut ncm as *mut _ as *mut _, 0);
        CreateFontIndirectW(&ncm.lfMessageFont)
    };
    let (estatico, pulsador) = (ws("STATIC"), ws("BUTTON"));
    let controles: Vec<HWND> = (0..8u16)
        .map(|i| {
            let (clase, estilo) = if i == 0 { (&estatico, SS_NOPREFIX | SS_CENTERIMAGE | SS_ENDELLIPSIS) } else { (&pulsador, BS_PUSHBUTTON as u32 | WS_TABSTOP) };
            let h = unsafe { CreateWindowExW(0, clase.as_ptr(), std::ptr::null(), WS_CHILD | estilo, 0, 0, 0, 0, padre, (ID + i) as usize as HMENU, GetModuleHandleW(std::ptr::null()), std::ptr::null()) };
            enviar(h, WM_SETFONT, fuente as usize, 0);
            if i > 0 {
                tema::nativo(h, noche, "DarkMode_Explorer");
            }
            h
        })
        .collect();
    v(|x| (x.controles, x.fuente) = (controles, fuente));
}

/// Lo que ocupa la franja abajo de la vista: nada si no hay nada que decir.
pub fn alto() -> i32 {
    if v(|x| x.franja == Franja::Nada) { 0 } else { 32 * barras::dpi() / 96 }
}

/// La franja en la vista de `ancho` × `alto`: el texto a la izquierda y los botones a la derecha.
pub fn colocar(ancho: i32, abajo: i32) {
    let (f, c, fuente) = v(|x| (x.franja, x.controles.clone(), x.fuente));
    if c.is_empty() {
        return;
    }
    let px = |n: i32| n * barras::dpi() / 96;
    let alto = alto();
    let y = abajo - alto;
    let mut x = ancho - px(6);
    for &id in botones(f).iter().rev() {
        let b = c[(id - ID) as usize];
        let w = medir(b, fuente) + px(24);
        x -= w;
        unsafe { MoveWindow(b, x, y + px(4), w, alto - px(8), 1) };
        x -= px(6);
    }
    unsafe {
        MoveWindow(c[0], px(10), y, (x - px(10)).max(0), alto, 1);
        InvalidateRect(ventana::app().hwnd.get(), &RECT { left: 0, top: y, right: ancho, bottom: abajo }, 1);
    }
}

/// Lo que mide el rótulo de un botón, sin la «&» de su tecla.
fn medir(h: HWND, fuente: HFONT) -> i32 {
    let mut b = [0u16; 128];
    let n = unsafe { GetWindowTextW(h, b.as_mut_ptr(), b.len() as i32) }.max(0) as usize;
    let rotulo: Vec<u16> = b[..n].iter().copied().filter(|&c| c != '&' as u16).collect();
    let mut s = SIZE { cx: 0, cy: 0 };
    unsafe {
        let dc = GetDC(h);
        let antes = SelectObject(dc, fuente as _);
        GetTextExtentPoint32W(dc, rotulo.as_ptr(), rotulo.len() as i32, &mut s);
        SelectObject(dc, antes);
        ReleaseDC(h, dc);
    }
    s.cx
}

/// WM_CTLCOLORSTATIC y WM_CTLCOLORBTN de la franja: el fondo de la barra, y el texto de solo ver, apagado.
pub fn color(dc: HDC, noche: bool) -> LRESULT {
    let p = tema::paleta(noche);
    let apagado = v(|x| matches!(x.franja, Franja::SoloVer(_)));
    unsafe {
        SetTextColor(dc, if apagado { p.apagado } else { p.texto });
        SetBkColor(dc, p.barra);
    }
    v(|x| {
        if x.pincel.1.is_null() || x.pincel.0 != p.barra {
            if !x.pincel.1.is_null() {
                unsafe { DeleteObject(x.pincel.1 as _) };
            }
            x.pincel = (p.barra, unsafe { CreateSolidBrush(p.barra) });
        }
        x.pincel.1 as LRESULT
    })
}
