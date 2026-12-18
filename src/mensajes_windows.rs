// Lo mínimo de Win32 que necesitan la bandeja y el cuadrito de "ahora suena" en
// Windows: cada uno corre en su propio hilo, y un hilo con ventanas tiene que ir
// atendiendo sus mensajes (si no, Windows lo da por colgado y el ícono no responde).

use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DispatchMessageW, MSG, MsgWaitForMultipleObjects, PM_REMOVE, PeekMessageW,
    QS_ALLINPUT, TranslateMessage, WM_QUIT,
};

/// Atiende los mensajes que hay en la cola del hilo, sin esperar.
/// `false` si llegó la orden de terminar.
pub fn atender() -> bool {
    let mut mensaje = MSG::default();
    // SAFETY: `mensaje` es un MSG válido y vive mientras se usa
    while unsafe { PeekMessageW(&mut mensaje, null_mut(), 0, 0, PM_REMOVE) } != 0 {
        if mensaje.message == WM_QUIT {
            return false;
        }
        unsafe {
            TranslateMessage(&mensaje);
            DispatchMessageW(&mensaje);
        }
    }
    true
}

/// Duerme hasta que llegue un mensaje o pasen `milisegundos`
pub fn esperar(milisegundos: u32) {
    // SAFETY: sin handles que esperar (0 y puntero nulo), solo mensajes
    unsafe { MsgWaitForMultipleObjects(0, null(), 0, milisegundos, QS_ALLINPUT) };
}

/// Una ventana que nunca se muestra. Sirve para lo que Windows pide "por ventana",
/// aunque la de la app se cierre al esconderse en la bandeja. Hay que crearla en el
/// hilo que va a atender sus mensajes.
pub fn ventana_escondida() -> Option<HWND> {
    // "STATIC" es una clase que ya viene en Windows: así no hay que registrar una
    let clase = texto_ancho("STATIC");
    let titulo = texto_ancho("yourust");
    // SAFETY: los textos terminan en cero y viven durante la llamada; sin estilo
    // WS_VISIBLE la ventana nunca aparece
    let ventana = unsafe {
        CreateWindowExW(
            0,
            clase.as_ptr(),
            titulo.as_ptr(),
            0,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        )
    };
    (!ventana.is_null()).then_some(ventana)
}

/// Un texto como lo quiere Windows: UTF-16 y terminado en cero
fn texto_ancho(texto: &str) -> Vec<u16> {
    texto
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect()
}
