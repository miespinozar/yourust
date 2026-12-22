// En Windows mete el ícono de yourust en el .exe, con el número 1: es el que muestra
// el Explorador, y el que GPUI le pone a la ventana y a la barra de tareas. La bandeja
// también lo usa (ver bandeja_windows.rs). En Linux no hace nada: ahí el ícono lo
// instala el .desktop.

fn main() {
    println!("cargo:rerun-if-changed=assets/icono/yourust.ico");
    println!("cargo:rerun-if-changed=assets/icono/yourust.rc");

    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_resource::compile("assets/icono/yourust.rc", embed_resource::NONE)
            .manifest_optional()
            .unwrap();
    }
}
