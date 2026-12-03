// N0 (1.5): Ver › Opciones. Una casilla por cada función que se puede activar o desactivar, con una línea debajo que dice
// qué hace, con el aspecto de «Archivos y vista previa» (cuerpo claro y pie gris con los botones). Se guarda en bloc.ini.
use std::cell::Cell;

use windows_sys::Win32::Foundation::{HWND, LPARAM, RECT, SIZE, WPARAM};
use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::{
    CloseThemeData, GetThemePartSize, OpenThemeData, BP_CHECKBOX, CBS_UNCHECKEDNORMAL, HKM_GETHOTKEY, HKM_SETHOTKEY, HOTKEY_CLASSW, ICC_HOTKEY_CLASS, INITCOMMONCONTROLSEX, TS_TRUE,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetFocus, SetFocus};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::dialogo::{color_control, Plantilla, BOTON, ESTATICO};
use crate::eleccion::{alrededor, casilla, repintar_foco};
use crate::tema;
use crate::textos::t;
use crate::w::{enviar, seguro, ws};

const TITULO: i32 = 50;
// Cada fila suma su número a estos.
const CASILLA: i32 = 100;
const ETIQUETA: i32 = 200;
const NOTA: i32 = 300;
// El atajo de la nota rápida (N3), detrás de las casillas: su nombre, el control de Windows y su nota (gris, como las
// otras: va en el tramo de NOTA).
const ATAJO_ETIQUETA: i32 = 51;
const ATAJO: i32 = 52;
const ATAJO_NOTA: i32 = 390;
const SS_NOPREFIX: u32 = 0x80;
const SS_NOTIFY: u32 = 0x100;
const DWLP_USER: i32 = 16;

/// Una función que se puede activar o desactivar: su nombre, lo que hace y si está activada.
pub struct Opcion {
    pub nombre: String,
    pub nota: &'static str,
    pub si: bool,
}

struct Datos<'a> {
    opciones: &'a mut [Opcion],
    atajo: &'a mut u16,
    noche: bool,
    pie: Cell<i32>,
    titulo: Cell<HFONT>,
    cuerpo: Cell<HBRUSH>,
    gris: Cell<HBRUSH>,
}

/// Devuelve si se ha aceptado; entonces `opciones` y `atajo` traen lo elegido (con Cancelar, como estaba).
pub fn preguntar(padre: HWND, noche: bool, opciones: &mut [Opcion], atajo: &mut u16) -> bool {
    let t = t();
    let mut p = Plantilla::nueva("Bloc", 260, 120, 0);
    p.control(ESTATICO, t.opciones_titulo, TITULO, SS_NOPREFIX, 0, 0, 0, 0);
    for (i, o) in opciones.iter().enumerate() {
        let i = i as i32;
        p.control(ESTATICO, &o.nombre, ETIQUETA + i, SS_NOPREFIX | SS_NOTIFY, 0, 0, 0, 0);
        casilla(&mut p, &o.nombre, CASILLA + i);
        p.control(ESTATICO, o.nota, NOTA + i, SS_NOPREFIX, 0, 0, 0, 0);
    }
    p.control(ESTATICO, t.atajo_nota, ATAJO_ETIQUETA, SS_NOPREFIX, 0, 0, 0, 0);
    p.control(ESTATICO, t.atajo_nota_nota, ATAJO_NOTA, SS_NOPREFIX, 0, 0, 0, 0);
    for (i, (id, b)) in [(IDOK, t.aceptar), (IDCANCEL, t.cancelar)].iter().enumerate() {
        p.control(BOTON, b, *id, WS_TABSTOP | if i == 0 { BS_DEFPUSHBUTTON } else { BS_PUSHBUTTON } as u32, 0, 0, 0, 0);
    }
    let plantilla = p.hecha();
    let mut datos = Datos { opciones, atajo, noche, pie: Cell::new(0), titulo: Cell::new(std::ptr::null_mut()), cuerpo: Cell::new(std::ptr::null_mut()), gris: Cell::new(std::ptr::null_mut()) };
    let r = unsafe { DialogBoxIndirectParamW(GetModuleHandleW(std::ptr::null()), plantilla.as_ptr() as *const DLGTEMPLATE, padre, Some(proc_opciones), &mut datos as *mut Datos as isize) };
    unsafe {
        for o in [datos.titulo.get() as HGDIOBJ, datos.cuerpo.get() as _, datos.gris.get() as _] {
            if !o.is_null() {
                DeleteObject(o);
            }
        }
    }
    r == IDOK as isize
}

unsafe extern "system" fn proc_opciones(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> isize {
    seguro(|| mensaje(h, m, wp, lp), || 0)
}

fn datos(h: HWND) -> Option<&'static mut Datos<'static>> {
    let p = unsafe { GetWindowLongPtrW(h, DWLP_USER) } as *mut Datos<'static>;
    unsafe { p.as_mut() }
}

fn es_casilla(d: &Datos, id: i32) -> bool {
    (CASILLA..CASILLA + d.opciones.len() as i32).contains(&id)
}

fn colores(d: &Datos) -> (u32, u32, u32) {
    let p = tema::paleta(d.noche);
    if d.noche { (p.fondo, p.barra, p.texto) } else { (p.fondo, p.barra, unsafe { GetSysColor(COLOR_WINDOWTEXT) }) }
}

fn mensaje(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> isize {
    match m {
        WM_INITDIALOG => {
            unsafe { SetWindowLongPtrW(h, DWLP_USER, lp) };
            let Some(d) = datos(h) else { return 0 };
            let (cuerpo, gris, _) = colores(d);
            d.cuerpo.set(unsafe { CreateSolidBrush(cuerpo) });
            d.gris.set(unsafe { CreateSolidBrush(gris) });
            for (i, o) in d.opciones.iter().enumerate() {
                enviar(unsafe { GetDlgItem(h, CASILLA + i as i32) }, BM_SETCHECK, o.si as usize, 0);
            }
            // El control de atajos de Windows no va en la plantilla (solo admite las clases de siempre por número).
            if let Some(f) = crate::w::funcion("comctl32.dll", "InitCommonControlsEx") {
                let iniciar: unsafe extern "system" fn(*const INITCOMMONCONTROLSEX) -> i32 = unsafe { std::mem::transmute(f) };
                unsafe { iniciar(&INITCOMMONCONTROLSEX { dwSize: std::mem::size_of::<INITCOMMONCONTROLSEX>() as u32, dwICC: ICC_HOTKEY_CLASS }) };
            }
            let atajo = unsafe {
                CreateWindowExW(WS_EX_CLIENTEDGE, HOTKEY_CLASSW, std::ptr::null(), WS_CHILD | WS_VISIBLE | WS_TABSTOP, 0, 0, 0, 0, h, ATAJO as usize as HMENU, GetModuleHandleW(std::ptr::null()), std::ptr::null())
            };
            enviar(atajo, WM_SETFONT, enviar(h, WM_GETFONT, 0, 0) as usize, 0);
            enviar(atajo, HKM_SETHOTKEY, *d.atajo as usize, 0);
            // En el orden de Tab, detrás de su nombre.
            unsafe { SetWindowPos(atajo, GetDlgItem(h, ATAJO_ETIQUETA), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
            colocar(h, d);
            tema::titulo(h, d.noche);
            for id in (0..d.opciones.len() as i32).map(|i| CASILLA + i).chain([IDOK, IDCANCEL]) {
                tema::nativo(unsafe { GetDlgItem(h, id) }, d.noche, "DarkMode_Explorer");
            }
            tema::nativo(atajo, d.noche, "DarkMode_CFD");
            let si: i32 = 1;
            unsafe { DwmSetWindowAttribute(h, 3, &si as *const i32 as *const _, 4) }; // DWMWA_TRANSITIONS_FORCEDISABLED
            unsafe { SetFocus(GetDlgItem(h, IDOK)) };
            0
        }
        WM_COMMAND => {
            let (id, aviso) = ((wp & 0xFFFF) as i32, (wp >> 16) as u32);
            let Some(d) = datos(h) else { return 0 };
            match (id, aviso) {
                (_, STN_CLICKED) if es_casilla(d, id - ETIQUETA + CASILLA) => {
                    let c = unsafe { GetDlgItem(h, id - ETIQUETA + CASILLA) };
                    enviar(c, BM_SETCHECK, (enviar(c, BM_GETCHECK, 0, 0) != 1) as usize, 0);
                    unsafe { SetFocus(c) };
                }
                (_, BN_SETFOCUS | BN_KILLFOCUS) if es_casilla(d, id) => repintar_foco(h, id),
                (IDOK, BN_CLICKED) => {
                    let control = unsafe { GetDlgItem(h, ATAJO) };
                    let atajo = enviar(control, HKM_GETHOTKEY, 0, 0) as u16;
                    if atajo != *d.atajo && !crate::instalar::atajo_vale(atajo) {
                        enviar(control, HKM_SETHOTKEY, *d.atajo as usize, 0);
                        unsafe {
                            SetWindowTextW(GetDlgItem(h, ATAJO_NOTA), ws(t().atajo_no_vale).as_ptr());
                            SetFocus(control);
                        }
                        return 1;
                    }
                    *d.atajo = atajo;
                    for (i, o) in d.opciones.iter_mut().enumerate() {
                        o.si = enviar(unsafe { GetDlgItem(h, CASILLA + i as i32) }, BM_GETCHECK, 0, 0) == 1;
                    }
                    unsafe { EndDialog(h, IDOK as isize) };
                }
                (IDCANCEL, BN_CLICKED) => unsafe {
                    EndDialog(h, IDCANCEL as isize);
                },
                _ => {}
            }
            1
        }
        WM_CTLCOLOREDIT => match datos(h) {
            Some(d) if d.noche => color_control(m, wp as HDC),
            _ => 0,
        },
        WM_ERASEBKGND => {
            let Some(d) = datos(h) else { return 0 };
            let dc = wp as HDC;
            let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
            unsafe {
                GetClientRect(h, &mut r);
                let pie = RECT { top: d.pie.get(), ..r };
                FillRect(dc, &RECT { bottom: d.pie.get(), ..r }, d.cuerpo.get());
                FillRect(dc, &pie, d.gris.get());
                let raya = CreateSolidBrush(tema::paleta(d.noche).borde);
                FillRect(dc, &RECT { bottom: pie.top + 1, ..pie }, raya);
                DeleteObject(raya as HGDIOBJ);
                // Las casillas son solo el cuadro: el foco se dibuja alrededor, en el diálogo.
                let f = GetFocus();
                if GetParent(f) == h && es_casilla(d, GetDlgCtrlID(f)) && enviar(h, WM_QUERYUISTATE, 0, 0) & 1 == 0 {
                    SetTextColor(dc, colores(d).2);
                    SetBkColor(dc, colores(d).0);
                    DrawFocusRect(dc, &alrededor(h, f));
                }
            }
            1
        }
        WM_CTLCOLORDLG | WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => {
            let Some(d) = datos(h) else { return 0 };
            let id = unsafe { GetDlgCtrlID(lp as HWND) };
            let dc = wp as HDC;
            let (cuerpo, gris, texto) = colores(d);
            let en_pie = m == WM_CTLCOLORBTN && matches!(id, IDOK | IDCANCEL);
            if m == WM_CTLCOLORDLG {
                return d.cuerpo.get() as isize;
            }
            if d.noche && en_pie {
                return color_control(m, dc);
            }
            unsafe {
                SetBkColor(dc, if en_pie { gris } else { cuerpo });
                SetTextColor(
                    dc,
                    match () {
                        _ if id == TITULO && !d.noche => crate::w::rgb(0, 51, 153),
                        _ if id >= NOTA => tema::paleta(d.noche).apagado,
                        _ => texto,
                    },
                );
            }
            (if en_pie { d.gris.get() } else { d.cuerpo.get() }) as isize
        }
        _ => 0,
    }
}

/// En píxeles, según lo que mida cada texto: el título, cada casilla con su nombre y su nota debajo, y el pie con los
/// botones a la derecha.
fn colocar(h: HWND, d: &Datos) {
    let du = |x: i32, y: i32| {
        let mut r = RECT { left: 0, top: 0, right: x, bottom: y };
        unsafe { MapDialogRect(h, &mut r) };
        (r.right, r.bottom)
    };
    let (m, my) = du(7, 7);
    let (hueco, alto_boton) = du(4, 14);
    let (minimo, _) = du(50, 0);
    let (relleno, _) = du(8, 0);
    unsafe {
        let dc = GetDC(h);
        let letra = enviar(h, WM_GETFONT, 0, 0) as HFONT;
        let mut lf: LOGFONTW = std::mem::zeroed();
        GetObjectW(letra as HGDIOBJ, std::mem::size_of::<LOGFONTW>() as i32, &mut lf as *mut LOGFONTW as *mut _);
        lf.lfHeight = lf.lfHeight * 4 / 3;
        d.titulo.set(CreateFontIndirectW(&lf));
        enviar(GetDlgItem(h, TITULO), WM_SETFONT, d.titulo.get() as usize, 0);
        let antes = SelectObject(dc, letra as HGDIOBJ);
        let medir = |t: &str, ancho: i32, formato: u32| {
            let s = ws(t);
            let mut r = RECT { left: 0, top: 0, right: ancho, bottom: 0 };
            DrawTextW(dc, s.as_ptr(), -1, &mut r, DT_CALCRECT | DT_NOPREFIX | formato);
            (r.right, r.bottom)
        };
        let tema_boton = OpenThemeData(h, ws("Button").as_ptr());
        let mut caja = SIZE { cx: du(10, 0).0, cy: du(0, 10).1 };
        if tema_boton != 0 {
            GetThemePartSize(tema_boton, dc, BP_CHECKBOX, CBS_UNCHECKEDNORMAL, std::ptr::null(), TS_TRUE, &mut caja);
            CloseThemeData(tema_boton);
        }
        let t = t();
        let sangria = caja.cx + hueco;
        let botones = [IDOK, IDCANCEL];
        let ancho_boton: Vec<i32> = [t.aceptar, t.cancelar].iter().map(|b| (medir(b, 0, DT_SINGLELINE).0 + 2 * relleno).max(minimo)).collect();
        let nombres = d.opciones.iter().map(|o| sangria + medir(&o.nombre, 0, DT_SINGLELINE).0).max().unwrap_or(0);
        let (ancho_atajo, alto_atajo) = du(90, 13);
        let (nombre_atajo, _) = medir(t.atajo_nota, 0, DT_SINGLELINE);
        let ancho = nombres.max(sangria + nombre_atajo + 2 * hueco + ancho_atajo).max(ancho_boton.iter().sum::<i32>() + hueco).max(du(260, 0).0);

        let mover = |id: i32, x: i32, y: i32, w: i32, a: i32| MoveWindow(GetDlgItem(h, id), x, y, w, a, 0);
        let mut y = my;
        SelectObject(dc, d.titulo.get() as HGDIOBJ);
        let (_, alto_titulo) = medir(t.opciones_titulo, ancho, DT_WORDBREAK);
        SelectObject(dc, letra as HGDIOBJ);
        mover(TITULO, m, y, ancho, alto_titulo);
        y += alto_titulo + my;
        let (_, alto_letra) = medir("Ág", 0, DT_SINGLELINE);
        let fila = alto_letra.max(caja.cy);
        for (i, o) in d.opciones.iter().enumerate() {
            let i = i as i32;
            mover(CASILLA + i, m, y + (fila - caja.cy) / 2, caja.cx, caja.cy);
            let (w, _) = medir(&o.nombre, 0, DT_SINGLELINE);
            mover(ETIQUETA + i, m + sangria, y + (fila - alto_letra) / 2, w, alto_letra);
            y += fila;
            let (_, alto) = medir(o.nota, ancho - sangria, DT_WORDBREAK);
            mover(NOTA + i, m + sangria, y, ancho - sangria, alto);
            y += alto + my;
        }
        let fila_atajo = fila.max(alto_atajo);
        mover(ATAJO_ETIQUETA, m + sangria, y + (fila_atajo - alto_letra) / 2, nombre_atajo, alto_letra);
        mover(ATAJO, m + sangria + nombre_atajo + 2 * hueco, y + (fila_atajo - alto_atajo) / 2, ancho_atajo, alto_atajo);
        y += fila_atajo;
        // Con sitio para el aviso de un atajo que no vale, que va en su lugar.
        let alto = [t.atajo_nota_nota, t.atajo_no_vale].iter().map(|s| medir(s, ancho - sangria, DT_WORDBREAK).1).max().unwrap_or(0);
        mover(ATAJO_NOTA, m + sangria, y, ancho - sangria, alto);
        y += alto + my;
        d.pie.set(y);
        y += my;
        let mut x = m + ancho - ancho_boton.iter().sum::<i32>() - hueco;
        for (b, a) in botones.iter().zip(&ancho_boton) {
            mover(*b, x, y, *a, alto_boton);
            x += a + hueco;
        }
        y += alto_boton + my;
        SelectObject(dc, antes);
        ReleaseDC(h, dc);

        let estilo = GetWindowLongW(h, GWL_STYLE) as u32;
        let extendido = GetWindowLongW(h, GWL_EXSTYLE) as u32;
        let mut r = RECT { left: 0, top: 0, right: ancho + 2 * m, bottom: y };
        AdjustWindowRectEx(&mut r, estilo, 0, extendido);
        let (w, a) = (r.right - r.left, r.bottom - r.top);
        let mut v = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        GetWindowRect(GetParent(h), &mut v);
        SetWindowPos(h, std::ptr::null_mut(), (v.left + v.right - w) / 2, (v.top + v.bottom - a) / 2, w, a, SWP_NOZORDER | SWP_NOACTIVATE);
    }
}
