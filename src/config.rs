// Preferencias en %APPDATA%\Bloc\bloc.ini. Si no se pueden leer o guardar, se sigue con las de siempre.
use std::path::{Path, PathBuf};

use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, WAIT_ABANDONED, WAIT_OBJECT_0};
use windows_sys::Win32::System::Threading::{CreateMutexW, ReleaseMutex, WaitForSingleObject};

/// Archivo › Recientes, como mucho.
pub const MAX_RECIENTES: usize = 8;

pub struct Config {
    pub ajuste: bool,
    pub barra: bool,
    pub max: bool,
    pub noche: bool,
    pub corrector: bool,
    /// Las marcas de Markdown a la vista; si no, se ve solo el resultado.
    pub marcas: bool,
    /// Los documentos sin archivo empiezan como Markdown, con formato.
    pub nuevos_md: bool,
    /// Archivo › Guardar copia mientras escribes (ver copia.rs).
    pub copia: bool,
    /// Ver › Ventanas nuevas del color contrario a la de delante (M10).
    pub contrario: bool,
    /// Opciones › Tab con varias líneas seleccionadas las sangra (N9).
    pub tab_sangra: bool,
    /// Opciones › Abrir los enlaces con Ctrl+clic (N4).
    pub enlaces: bool,
    /// Lo elegido en el panel de buscar, que se recuerda (N7).
    pub buscar_mayus: bool,
    pub buscar_palabra: bool,
    pub buscar_comodines: bool,
    /// Opciones › Resaltar todas las que se encuentran (N7).
    pub resaltar: bool,
    /// Opciones › Volver al mismo sitio y reabrir lo que estaba abierto (N8).
    pub recordar: bool,
    /// Ver › Índice, la lista de títulos de los Markdown (N6).
    pub indice: bool,
    /// 0 estrechos, 1 normales, 2 anchos, 3 muy anchos.
    pub margenes: u16,
    pub zoom: i32,
    /// Posición y tamaño de la ventana sin maximizar: x, y, ancho, alto.
    pub marco: Option<(i32, i32, i32, i32)>,
    pub letra: String,
    pub tamano: i32,
    /// Archivo › Recientes, el último arriba. No es de cada ventana: se escribe enseguida (ver `cambiar_recientes`).
    recientes: Vec<String>,
    /// Lo que había en el archivo: si no cambia nada, al cerrar no se vuelve a escribir.
    leido: String,
}

// Las pruebas ponen BLOC_INI para no tocar la configuración de quien usa Bloc a la vez.
pub fn ruta() -> Option<PathBuf> {
    std::env::var_os("BLOC_INI")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("APPDATA").map(|d| PathBuf::from(d).join("Bloc").join("bloc.ini")))
}

/// La carpeta de Bloc del perfil (la del bloc.ini): ahí va también la nota para la próxima vez.
pub fn carpeta() -> Option<PathBuf> {
    ruta()?.parent().map(Path::to_path_buf)
}

impl Config {
    pub fn cargar() -> Config {
        Config::leer(ruta().and_then(|r| std::fs::read_to_string(r).ok()).unwrap_or_default())
    }

    fn leer(leido: String) -> Config {
        let mut c = Config {
            ajuste: true,
            barra: true,
            max: false,
            noche: false,
            corrector: true,
            marcas: false,
            nuevos_md: false,
            copia: true,
            contrario: true,
            tab_sangra: true,
            enlaces: true,
            buscar_mayus: false,
            buscar_palabra: false,
            buscar_comodines: false,
            resaltar: false,
            recordar: true,
            indice: false,
            margenes: 1,
            zoom: 100,
            marco: None,
            letra: "Consolas".into(),
            tamano: 11,
            recientes: Vec::new(),
            leido,
        };
        let mut noche = None;
        for l in c.leido.lines() {
            let Some((k, v)) = l.split_once('=') else { continue };
            let n: i32 = v.trim().parse().unwrap_or(0);
            match k {
                "ajuste" => c.ajuste = n != 0,
                "barra" => c.barra = n != 0,
                "max" => c.max = n != 0,
                "noche" => noche = Some(n != 0),
                "corrector" => c.corrector = n != 0,
                "marcas" => c.marcas = n != 0,
                "nuevos_md" => c.nuevos_md = n != 0,
                "copia" => c.copia = n != 0,
                "contrario" => c.contrario = n != 0,
                "tab_sangra" => c.tab_sangra = n != 0,
                "enlaces" => c.enlaces = n != 0,
                "buscar_mayus" => c.buscar_mayus = n != 0,
                "buscar_palabra" => c.buscar_palabra = n != 0,
                "buscar_comodines" => c.buscar_comodines = n != 0,
                "resaltar" => c.resaltar = n != 0,
                "recordar" => c.recordar = n != 0,
                "indice" => c.indice = n != 0,
                "margenes" if (0..4).contains(&n) => c.margenes = n as u16,
                "zoom" if (30..=500).contains(&n) => c.zoom = n,
                "tamano" if (6..=72).contains(&n) => c.tamano = n,
                "letra" if !v.trim().is_empty() && v.len() < 32 => c.letra = v.trim().into(),
                "reciente" if !v.trim().is_empty() && c.recientes.len() < MAX_RECIENTES => c.recientes.push(v.trim().into()),
                "marco" => {
                    let p: Vec<i32> = v.split(',').filter_map(|x| x.trim().parse().ok()).collect();
                    if p.len() == 4 {
                        c.marco = Some((p[0], p[1], p[2], p[3]));
                    }
                }
                _ => {}
            }
        }
        // La primera vez, como tenga Windows las aplicaciones.
        c.noche = noche.unwrap_or_else(crate::tema::como_windows);
        c
    }

    /// Escribe lo que ha cambiado esta ventana encima de lo que haya ahora en el archivo: así no se pierde lo que haya
    /// cambiado otra ventana cerrada antes. Primero en otro archivo, para que un corte no deje el ini vacío.
    pub fn guardar(&self) {
        let Some(r) = ruta() else { return };
        let antes = Config::leer(self.leido.clone());
        let mut c = Config::leer(std::fs::read_to_string(&r).unwrap_or_default());
        macro_rules! mios {
            ($($x:ident),*) => { $( if self.$x != antes.$x { c.$x = self.$x; } )* };
        }
        mios!(ajuste, barra, max, noche, corrector, marcas, nuevos_md, copia, contrario, tab_sangra, enlaces, buscar_mayus, buscar_palabra, buscar_comodines, resaltar, recordar, indice, margenes, zoom, marco, tamano);
        if self.letra != antes.letra {
            c.letra = self.letra.clone();
        }
        c.escribir(&r);
    }

    fn escribir(&self, r: &Path) {
        let texto = self.texto();
        if texto == self.leido {
            return;
        }
        if let Some(d) = r.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        // Uno por proceso: dos ventanas que se cierran a la vez no escriben en el mismo.
        let nuevo = r.with_extension(format!("ini.{}.nuevo", std::process::id()));
        if std::fs::write(&nuevo, texto).is_ok() && std::fs::rename(&nuevo, r).is_err() {
            let _ = std::fs::remove_file(&nuevo);
        }
    }

    fn texto(&self) -> String {
        let (x, y, w, h) = self.marco.unwrap_or_default();
        let b = |v: bool| v as u8;
        format!(
            "ajuste={}\r\nbarra={}\r\nmax={}\r\nzoom={}\r\nmarco={x},{y},{w},{h}\r\nnoche={}\r\ncorrector={}\r\nmarcas={}\r\nnuevos_md={}\r\ncopia={}\r\ncontrario={}\r\ntab_sangra={}\r\nenlaces={}\r\nbuscar_mayus={}\r\nbuscar_palabra={}\r\nbuscar_comodines={}\r\nresaltar={}\r\nrecordar={}\r\nindice={}\r\nmargenes={}\r\nletra={}\r\ntamano={}\r\n",
            b(self.ajuste), b(self.barra), b(self.max), self.zoom, b(self.noche), b(self.corrector), b(self.marcas), b(self.nuevos_md), b(self.copia), b(self.contrario), b(self.tab_sangra), b(self.enlaces), b(self.buscar_mayus), b(self.buscar_palabra), b(self.buscar_comodines), b(self.resaltar), b(self.recordar), b(self.indice), self.margenes, self.letra, self.tamano
        ) + &self.recientes.iter().map(|r| format!("reciente={r}\r\n")).collect::<String>()
    }
}

/// La lista de ahora, con lo que haya puesto cualquier ventana. Sin mirar si siguen ahí: una carpeta de red apagada
/// congelaría el menú.
pub fn recientes() -> Vec<PathBuf> {
    Config::cargar().recientes.iter().map(PathBuf::from).collect()
}

/// Cambia la lista en el archivo en el momento, sobre la que haya: así la ven las demás ventanas, y lo que guarde
/// cualquiera al cerrar no la toca.
fn cambiar_recientes(f: impl FnOnce(&mut Vec<String>)) {
    let Some(r) = ruta() else { return };
    let mut c = Config::leer(std::fs::read_to_string(&r).unwrap_or_default());
    f(&mut c.recientes);
    c.recientes.truncate(MAX_RECIENTES);
    c.escribir(&r);
}

fn es(a: &str, b: &Path) -> bool {
    b.to_str().is_some_and(|b| a.to_lowercase() == b.to_lowercase())
}

// --- N8 (1.5): el sitio de cada archivo y lo que estaba abierto. Junto a bloc.ini, solo en este PC: nunca va en un
// informe de fallo. ---

/// Los 50 últimos archivos, con dónde estaba el cursor y la primera línea a la vista.
const MAX_SITIOS: usize = 50;

fn junto_al_ini(nombre: &str) -> Option<PathBuf> {
    ruta()?.parent().map(|d| d.join(nombre))
}

/// Mientras una ventana cambia estas listas o decide si es la primera: dos Bloc que arrancan juntos no se pisan. Espera
/// a la otra hasta 2 s y, si no, se sigue sin él. El mismo hilo lo puede volver a tomar teniéndolo ya.
pub struct Cerrojo(HANDLE);

impl Drop for Cerrojo {
    fn drop(&mut self) {
        unsafe {
            ReleaseMutex(self.0);
            CloseHandle(self.0);
        }
    }
}

pub fn cerrojo_listas() -> Option<Cerrojo> {
    let m = unsafe { CreateMutexW(std::ptr::null(), 0, crate::w::ws("Local\\Bloc.Listas").as_ptr()) };
    if m.is_null() {
        return None;
    }
    if matches!(unsafe { WaitForSingleObject(m, 2000) }, WAIT_OBJECT_0 | WAIT_ABANDONED) {
        Some(Cerrojo(m))
    } else {
        unsafe { CloseHandle(m) };
        None
    }
}

fn leer_lineas(nombre: &str) -> Vec<String> {
    junto_al_ini(nombre).and_then(|r| std::fs::read_to_string(r).ok()).map(|s| s.lines().filter(|l| !l.is_empty()).map(str::to_string).collect()).unwrap_or_default()
}

/// Por un temporal y renombrar, uno por proceso: dos ventanas que escriben a la vez no se pisan a medias.
fn escribir_lineas(nombre: &str, lineas: &[String]) {
    let Some(r) = junto_al_ini(nombre) else { return };
    if let Some(d) = r.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let nuevo = r.with_extension(format!("{}.nuevo", std::process::id()));
    let texto: String = lineas.iter().map(|l| format!("{l}\r\n")).collect();
    if std::fs::write(&nuevo, texto).is_ok() && std::fs::rename(&nuevo, &r).is_err() {
        let _ = std::fs::remove_file(&nuevo);
    }
}

/// El cursor y la primera línea a la vista de la última vez que se cerró `p`.
pub fn sitio(p: &Path) -> Option<(usize, usize)> {
    leer_lineas("sitios.txt").iter().find_map(|l| {
        let mut x = l.splitn(3, '\t');
        let (pos, linea, r) = (x.next()?.parse().ok()?, x.next()?.parse().ok()?, x.next()?);
        es(r, p).then_some((pos, linea))
    })
}

pub fn poner_sitio(p: &Path, pos: usize, linea: usize) {
    let Some(s) = p.to_str() else { return };
    let _c = cerrojo_listas();
    if !recordar_en_disco() {
        return;
    }
    let mut l = leer_lineas("sitios.txt");
    l.retain(|x| x.splitn(3, '\t').nth(2).is_none_or(|r| !es(r, p)));
    l.insert(0, format!("{pos}\t{linea}\t{s}"));
    l.truncate(MAX_SITIOS);
    escribir_lineas("sitios.txt", &l);
}

/// Lo que estaba abierto: cada ventana se apunta al abrir un archivo y se quita al cerrarse, salvo la última (y al
/// apagar): eso es lo que vuelve la próxima vez.
pub fn abiertas() -> Vec<PathBuf> {
    leer_lineas("abiertas.txt").into_iter().map(PathBuf::from).collect()
}

pub fn cambiar_abierta(quitar: Option<&Path>, poner: Option<&Path>) {
    let _c = cerrojo_listas();
    if !recordar_en_disco() {
        return;
    }
    let mut l = leer_lineas("abiertas.txt");
    if let Some(p) = quitar
        && let Some(k) = l.iter().position(|x| es(x, p))
    {
        l.remove(k);
    }
    if let Some(s) = poner.and_then(Path::to_str) {
        l.push(s.to_string());
    }
    escribir_lineas("abiertas.txt", &l);
}

/// Sin el cerrojo, no: otra ventana puede estar leyéndola para reabrir lo que tenía.
pub fn vaciar_abiertas() {
    let Some(_c) = cerrojo_listas() else { return };
    escribir_lineas("abiertas.txt", &[]);
}

/// Lo guardado y no lo de esta ventana: otra abierta desde antes de desmarcar «recordar» volvería a llenar las listas.
fn recordar_en_disco() -> bool {
    Config::cargar().recordar
}

/// Al desmarcar «recordar» y con Borrar recientes: fuera los sitios y lo que estaba abierto.
pub fn olvidar_listas() {
    let _c = cerrojo_listas();
    for nombre in ["sitios.txt", "abiertas.txt"] {
        if let Some(r) = junto_al_ini(nombre) {
            let _ = std::fs::remove_file(r);
        }
    }
}

/// Abierto o guardado con otro nombre: arriba del todo.
pub fn poner_reciente(p: &Path) {
    let Some(s) = p.to_str() else { return };
    cambiar_recientes(|l| {
        l.retain(|x| !es(x, p));
        l.insert(0, s.to_string());
    });
}

pub fn quitar_reciente(p: &Path) {
    cambiar_recientes(|l| l.retain(|x| !es(x, p)));
}

pub fn borrar_recientes() {
    cambiar_recientes(Vec::clear);
    olvidar_listas();
}

#[cfg(test)]
mod pruebas {
    use super::Config;

    #[test]
    fn recientes_en_el_ini() {
        let mut texto = "noche=0\r\nreciente=A:\\x=1.md\r\nreciente=C:\\b.txt\r\n".to_string();
        for i in 0..10 {
            texto += &format!("reciente=C:\\{i}.txt\r\n");
        }
        let c = Config::leer(texto);
        assert_eq!(c.recientes.len(), super::MAX_RECIENTES, "como mucho 8");
        assert_eq!(c.recientes[0], r"A:\x=1.md", "un = en la ruta no la corta");
        let otra = Config::leer(c.texto());
        assert_eq!(otra.recientes, c.recientes, "se escriben como se leen, en orden");
    }
}
