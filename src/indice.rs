// Ver › Índice (N6): los títulos de un Markdown en una lista a la izquierda del texto. Solo existe con el índice puesto y
// un Markdown delante: si no, ni la lista ni el cálculo.
use std::cell::{Cell, RefCell};

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::{DRAWITEMSTRUCT, EM_GETFIRSTVISIBLELINE, EM_LINEFROMCHAR, EM_LINESCROLL, ODS_SELECTED};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetFocus, SetFocus, VK_ESCAPE, VK_RETURN};
use windows_sys::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::ventana::{self, app};
use crate::w::{enviar, seguro, ws};
use crate::{barras, editor, md, tema};

/// Los títulos se vuelven a sacar cuando se lleva este rato sin escribir.
pub const RELOJ: usize = 5;
const ESPERA: u32 = 400;
pub const ID_INDICE: usize = 103;

thread_local! {
    static LISTA: Cell<HWND> = const { Cell::new(std::ptr::null_mut()) };
    /// Lo que enseña cada fila, su nivel y su texto: si no cambia, la lista no se toca.
    static TITULOS: RefCell<Vec<(u8, Vec<u16>)>> = const { RefCell::new(Vec::new()) };
    static PINCEL: Cell<(HBRUSH, u32)> = const { Cell::new((std::ptr::null_mut(), 0)) };
}

fn px(n: i32) -> i32 {
    n * barras::dpi() / 96
}

pub fn lista() -> HWND {
    LISTA.with(Cell::get)
}

/// Lo que ocupa a la izquierda del texto con este ancho de ventana: el 22 %, entre 140 y 280 píxeles a 100 %. Si pasaría
/// del 25 % (M3), nada: se esconde hasta que la ventana vuelva a ser más ancha.
pub fn ancho(w: i32) -> i32 {
    if lista().is_null() {
        return 0;
    }
    let x = (w * 22 / 100).clamp(px(140), px(280));
    if x * 4 > w { 0 } else { x }
}

/// El hueco de encima de la primera fila: la lista empieza ahí debajo.
pub fn hueco() -> i32 {
    px(6)
}

/// Ese hueco en la ventana, si se ve la lista: lo pinta el WM_ERASEBKGND de la ventana, que no tiene fondo propio.
pub fn franja() -> Option<RECT> {
    let l = lista();
    if l.is_null() || unsafe { IsWindowVisible(l) } == 0 {
        return None;
    }
    let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    unsafe {
        GetWindowRect(l, &mut r);
        MapWindowPoints(std::ptr::null_mut(), GetParent(l), &mut r as *mut RECT as *mut POINT, 2);
    }
    Some(RECT { top: r.top - hueco(), bottom: r.top, ..r })
}

/// Tras cargar un documento o cambiar Ver › Índice: crea y llena la lista o la quita. Quien llama coloca la ventana.
pub fn poner() {
    let a = app();
    let l = lista();
    if a.cfg.borrow().indice && a.md.get() {
        if l.is_null() {
            LISTA.with(|x| x.set(crear()));
        }
        llenar();
    } else if !l.is_null() {
        unsafe {
            if GetFocus() == l {
                SetFocus(a.ed.get());
            }
            KillTimer(a.hwnd.get(), RELOJ);
            DestroyWindow(l);
        }
        LISTA.with(|x| x.set(std::ptr::null_mut()));
        TITULOS.with(|t| t.borrow_mut().clear());
    }
}

fn crear() -> HWND {
    let a = app();
    let clase = ws("LISTBOX");
    let estilo = WS_CHILD | WS_VSCROLL | WS_TABSTOP | (LBS_NOTIFY | LBS_NOINTEGRALHEIGHT | LBS_OWNERDRAWFIXED | LBS_HASSTRINGS) as u32;
    unsafe {
        let h = CreateWindowExW(0, clase.as_ptr(), std::ptr::null(), estilo, 0, 0, 0, 0, a.hwnd.get(), ID_INDICE as _, GetModuleHandleW(std::ptr::null()), std::ptr::null());
        enviar(h, WM_SETFONT, barras::fuente_ui() as usize, 0);
        let dc = GetDC(std::ptr::null_mut());
        let antes = SelectObject(dc, barras::fuente_ui() as _);
        let mut tm: TEXTMETRICW = std::mem::zeroed();
        GetTextMetricsW(dc, &mut tm);
        SelectObject(dc, antes);
        ReleaseDC(std::ptr::null_mut(), dc);
        enviar(h, LB_SETITEMHEIGHT, 0, (tm.tmHeight + px(8)) as LPARAM);
        tema::nativo(h, a.cfg.borrow().noche, "DarkMode_Explorer");
        SetWindowSubclass(h, Some(subclase), 1, 0);
        h
    }
}

fn llenar() {
    let l = lista();
    let nuevos: Vec<(u8, Vec<u16>)> = md::titulos(&ventana::texto()).into_iter().map(|(_, n, t)| (n, t)).collect();
    if TITULOS.with(|t| *t.borrow() == nuevos) {
        return;
    }
    let (elegido, arriba) = (enviar(l, LB_GETCURSEL, 0, 0), enviar(l, LB_GETTOPINDEX, 0, 0));
    enviar(l, WM_SETREDRAW, 0, 0);
    enviar(l, LB_RESETCONTENT, 0, 0);
    for (nivel, t) in &nuevos {
        let fila: Vec<u16> = t.iter().copied().chain([0]).collect();
        let i = enviar(l, LB_ADDSTRING, 0, fila.as_ptr() as LPARAM);
        enviar(l, LB_SETITEMDATA, i as usize, *nivel as LPARAM);
    }
    enviar(l, LB_SETTOPINDEX, arriba.max(0) as usize, 0);
    if (0..nuevos.len() as isize).contains(&elegido) {
        enviar(l, LB_SETCURSEL, elegido as usize, 0);
    }
    enviar(l, WM_SETREDRAW, 1, 0);
    unsafe { InvalidateRect(l, std::ptr::null(), 1) };
    TITULOS.with(|t| *t.borrow_mut() = nuevos);
}

/// Tras cada cambio del texto, con la lista abierta: se vuelve a llenar cuando se deja de escribir.
pub fn cambiado() {
    if !lista().is_null() {
        unsafe { SetTimer(app().hwnd.get(), RELOJ, ESPERA, None) };
    }
}

pub fn reloj() {
    unsafe { KillTimer(app().hwnd.get(), RELOJ) };
    if !lista().is_null() {
        llenar();
    }
}

/// Al abrirlo con Ver › Índice, el teclado pasa a la lista, en el título del cursor o el de antes.
pub fn enfocar() {
    let l = lista();
    if l.is_null() || unsafe { IsWindowVisible(l) } == 0 {
        return;
    }
    let (s, _) = editor::seleccion(app().ed.get());
    if let Some(i) = md::titulos(&ventana::texto()).iter().rposition(|x| x.0 <= s) {
        enviar(l, LB_SETCURSEL, i, 0);
    }
    unsafe { SetFocus(l) };
}

/// Al título de la fila `i`, con su línea arriba del todo. Las posiciones se sacan ahora: la lista puede ir hasta 400 ms
/// por detrás de lo escrito.
fn ir(i: usize) {
    let Some(pos) = md::titulos(&ventana::texto()).get(i).map(|x| x.0) else { return };
    let ed = app().ed.get();
    unsafe { SetFocus(ed) };
    editor::seleccionar(ed, pos, pos);
    let linea = enviar(ed, EM_LINEFROMCHAR, pos, 0);
    enviar(ed, EM_LINESCROLL, 0, linea - enviar(ed, EM_GETFIRSTVISIBLELINE, 0, 0));
    ventana::estado();
}

/// Al cambiar de modo.
pub fn pintar() {
    let l = lista();
    if !l.is_null() {
        tema::nativo(l, app().cfg.borrow().noche, "DarkMode_Explorer");
    }
    if let Some(f) = franja() {
        unsafe { InvalidateRect(app().hwnd.get(), &f, 1) };
    }
}

/// Cada fila: sangrada por su nivel, recortada con «…» si no cabe y, la elegida, con el resaltado de Windows solo si la
/// lista tiene el foco. Sin el rectángulo de puntos del foco.
pub fn dibujar(d: &DRAWITEMSTRUCT) {
    if d.itemID == u32::MAX {
        return;
    }
    let noche = app().cfg.borrow().noche;
    let p = tema::paleta(noche);
    let elegida = d.itemState & ODS_SELECTED != 0;
    let (fondo, letra) = unsafe {
        if elegida && GetFocus() == d.hwndItem {
            (GetSysColor(COLOR_HIGHLIGHT), GetSysColor(COLOR_HIGHLIGHTTEXT))
        } else if elegida {
            (p.resalte, p.texto)
        } else {
            (p.barra, tema::texto_barra(noche))
        }
    };
    let i = d.itemID as usize;
    let nivel = enviar(d.hwndItem, LB_GETITEMDATA, i, 0).clamp(1, 6) as i32;
    let mut t = vec![0u16; enviar(d.hwndItem, LB_GETTEXTLEN, i, 0).max(0) as usize + 1];
    let n = enviar(d.hwndItem, LB_GETTEXT, i, t.as_mut_ptr() as LPARAM).max(0);
    let mut r = RECT { left: d.rcItem.left + px(12) + px(14) * (nivel - 1), right: d.rcItem.right - px(4), ..d.rcItem };
    unsafe {
        let pincel = CreateSolidBrush(fondo);
        FillRect(d.hDC, &d.rcItem, pincel);
        DeleteObject(pincel as _);
        SetBkMode(d.hDC, TRANSPARENT as i32);
        SetTextColor(d.hDC, letra);
        let antes = SelectObject(d.hDC, barras::fuente_ui() as _);
        DrawTextW(d.hDC, t.as_ptr(), n as i32, &mut r, DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | DT_NOPREFIX);
        SelectObject(d.hDC, antes);
    }
}

/// El fondo de las barras de Bloc, en claro y en oscuro: así se lee como un panel.
pub fn color(dc: HDC) -> LRESULT {
    let noche = app().cfg.borrow().noche;
    let p = tema::paleta(noche);
    let pincel = PINCEL.with(|c| {
        let (b, color) = c.get();
        if b.is_null() || color != p.barra {
            if !b.is_null() {
                unsafe { DeleteObject(b as _) };
            }
            c.set((unsafe { CreateSolidBrush(p.barra) }, p.barra));
        }
        c.get().0
    });
    unsafe {
        SetTextColor(dc, p.texto);
        SetBkColor(dc, p.barra);
    }
    pincel as LRESULT
}

unsafe extern "system" fn subclase(h: HWND, m: u32, wp: WPARAM, lp: LPARAM, _: usize, _: usize) -> LRESULT {
    seguro(|| mensaje(h, m, wp, lp), || 0)
}

fn mensaje(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match m {
        WM_KEYDOWN if wp == VK_RETURN as usize => {
            let i = enviar(h, LB_GETCURSEL, 0, 0);
            if i >= 0 {
                ir(i as usize);
            }
            0
        }
        WM_KEYDOWN if wp == VK_ESCAPE as usize => {
            unsafe { SetFocus(app().ed.get()) };
            0
        }
        // Si no, la lista buscaría una fila que empiece por ese carácter.
        WM_CHAR if wp == 13 || wp == 27 => 0,
        // Al soltar y no al pulsar: la fila ya está elegida, también si era la que ya lo estaba (no avisa de cambio).
        WM_LBUTTONUP => {
            let r = unsafe { DefSubclassProc(h, m, wp, lp) };
            let (x, y) = ((lp & 0xFFFF) as i16 as i32, ((lp >> 16) & 0xFFFF) as i16 as i32);
            let i = enviar(h, LB_ITEMFROMPOINT, 0, lp) as usize;
            let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
            if (i >> 16) & 0xFFFF == 0
                && enviar(h, LB_GETITEMRECT, i & 0xFFFF, &mut rc as *mut RECT as LPARAM) != LB_ERR as LRESULT
                && (rc.left..rc.right).contains(&x)
                && (rc.top..rc.bottom).contains(&y)
            {
                ir(i & 0xFFFF);
            }
            r
        }
        _ => unsafe { DefSubclassProc(h, m, wp, lp) },
    }
}
