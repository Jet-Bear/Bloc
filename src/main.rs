#![windows_subsystem = "windows"]

mod barras;
mod buscar;
mod com;
mod config;
mod copia;
mod dialogo;
mod editor;
mod eleccion;
mod fichero;
mod fuentes;
mod guardia;
mod historial;
mod html;
mod idiomas;
mod imagen;
mod imprimir;
mod indice;
mod informe;
mod instalar;
mod md;
mod menu;
mod nota;
mod opciones;
mod previa;
mod re;
mod tabla;
mod tema;
mod textos;
mod ventana;
mod vista;
mod w;

fn main() {
    std::panic::set_hook(Box::new(|i| w::apuntar(&i.to_string())));
    // N8: solo vale para esta ventana. Leído y quitado antes de que haya más hilos: ni la guardia ni las ventanas que se
    // abran desde aquí se creen reabiertas.
    let reabierta = std::env::var_os("BLOC_REABIERTA").is_some();
    unsafe { std::env::remove_var("BLOC_REABIERTA") };
    let mut args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    if args.first().is_some_and(|a| a == "/fuentes") {
        std::process::exit(fuentes::sacar(args.into_iter().nth(1)));
    }
    // «Editar con Bloc» del menú corto: el paquete de Bloc lo abre así, y COM puede añadirle -Embedding.
    if args.iter().any(|a| a == "-Menu") {
        return menu::servir();
    }
    match args.first().and_then(|a| a.to_str()) {
        // La vista previa del Explorador: COM lo abre así, y no es para enseñar ninguna ventana propia.
        Some("-Embedding") => return previa::servir(),
        // V0 (1.5): una copia de prueba registrada con estos datos delante de -Embedding (pruebas\sonda_vista.py).
        Some("/sonda-vista") => return previa::sondar(&args[1..]),
        // V0 (1.5): la guardia que guarda lo editado en la vista previa, y cada una de sus sesiones (guardia.rs).
        Some("/guardia") => return guardia::guardia(),
        Some("/guardia-sesion") => return guardia::sesion(args.get(1), args.get(2)),
        Some("/desinstalar") => return instalar::desinstalar(args.get(1).is_some_and(|a| a == "/silencioso")),
        // winget (M9): instalar o poner al día sin ventanas ni preguntas.
        Some("/silencioso") => std::process::exit(instalar::silencioso()),
        // Como administrador, con el aviso de Windows: para el «Editar con Bloc» del menú corto.
        Some("/certificado") => std::process::exit(instalar::fiar_certificado(true)),
        Some("/sin-certificado") => std::process::exit(instalar::fiar_certificado(false)),
        Some("/lista") => return instalar::lista_de_tareas(),
        // Windows lo vuelve a abrir así tras reiniciar por una actualización: solo si hay una nota que abrir, y si no la
        // abre ya el inicio con Windows.
        Some("/reinicio") if !nota::libre() || instalar::inicio_con_windows() => return,
        Some("/reinicio") => args.clear(),
        _ => {}
    }
    // Las pruebas ponen BLOC_SIN_INSTALAR para probar el .exe recién compilado sin instalarlo.
    if std::env::var_os("BLOC_SIN_INSTALAR").is_none() && instalar::instalar(&args) {
        return;
    }
    let instalado = args.first().is_some_and(|a| a == "/instalado");
    if instalado {
        args.remove(0);
    }
    // N3: el atajo de la nota rápida (/nota) y «Nueva nota con Bloc» en el fondo de una carpeta (/nota-en <carpeta>).
    let nota = match args.first().and_then(|a| a.to_str()) {
        Some("/nota") => Some(None),
        Some("/nota-en") => Some(args.get(1).map(std::path::PathBuf::from)),
        _ => None,
    };
    let archivo = if nota.is_some() { None } else { args.into_iter().next() };
    std::process::exit(ventana::ejecutar(archivo, instalado, nota, reabierta));
}
