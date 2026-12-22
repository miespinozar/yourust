// La cuenta: entrar con Google (en una ventanita aparte, ver entrar.rs), revisar
// quién es, mantener viva la sesión (renovar las cookies cada tanto, ver sesion.rs) y
// salir.

use gpui::{Context, prelude::*};

use crate::entrar;
use crate::sesion::{self};
use crate::solver;

use super::{
    EstadoBiblioteca, EstadoCuenta, EstadoHistorial, Yourust, en_segundo_plano, texto_del_error,
};

impl Yourust {
    /// "Entrar con Google": abre la ventanita (en otro proceso) y espera
    pub fn entrar(&mut self, cx: &mut Context<Self>) {
        if matches!(
            self.cuenta,
            EstadoCuenta::Entrando | EstadoCuenta::Revisando
        ) {
            return;
        }
        self.cuenta = EstadoCuenta::Entrando;
        cx.notify();

        en_segundo_plano(
            cx,
            async move {
                let carpeta =
                    entrar::carpeta_perfil().ok_or_else(|| "no hay carpeta de datos".to_owned())?;
                let resultado = entrar::abrir(&carpeta);
                // La copia del navegador no se guarda: la sesión queda solo en el llavero
                entrar::olvidar(&carpeta);
                match resultado {
                    entrar::Resultado::Cookies(cookies) => sesion::iniciar(&cookies)
                        .map(|_| true)
                        .map_err(texto_del_error),
                    entrar::Resultado::Cancelado => Ok(false),
                    entrar::Resultado::Fallo(motivo) => Err(motivo),
                }
            },
            move |app, resultado, cx| {
                match resultado {
                    Ok(true) => app.revisar_cuenta(cx),
                    Ok(false) => app.cuenta = EstadoCuenta::SinSesion,
                    Err(error) => {
                        log::warn!("no se pudo entrar: {error}");
                        app.cuenta = EstadoCuenta::Error(error);
                    }
                }
                cx.notify();
            },
        )
        .detach();
    }

    /// Pregunta el nombre de la cuenta y si tiene Premium
    pub(super) fn revisar_cuenta(&mut self, cx: &mut Context<Self>) {
        let Some(actual) = sesion::actual() else {
            self.cuenta = EstadoCuenta::SinSesion;
            return;
        };
        self.cuenta = EstadoCuenta::Revisando;
        en_segundo_plano(
            cx,
            async move { sesion::cuenta(&actual).map_err(texto_del_error) },
            move |app, resultado, cx| {
                app.cuenta = match resultado {
                    Ok(cuenta) => {
                        log::info!("cuenta lista (Premium: {})", cuenta.premium);
                        // Con Premium, dejar preparado el reproductor de YouTube (unos
                        // segundos la primera vez), así la primera canción no espera
                        if cuenta.premium {
                            cx.background_spawn(async {
                                if let Err(error) = solver::reproductor() {
                                    log::warn!("no se pudo preparar el solver: {error:#}");
                                }
                            })
                            .detach();
                        }
                        // Con la cuenta lista, su biblioteca y su inicio (y los ánimos,
                        // que con la cuenta vienen pensados para ella)
                        app.pedir_biblioteca(cx);
                        app.pedir_animos_del_inicio(cx);
                        EstadoCuenta::Lista(cuenta)
                    }
                    Err(error) => {
                        log::warn!("no se pudo revisar la cuenta: {error}");
                        EstadoCuenta::Error(error)
                    }
                };
                cx.notify();
            },
        )
        .detach();
    }

    /// Cada 10 minutos le pide cookies nuevas a Google, como una pestaña de YouTube
    /// abierta (ver `sesion::mantener`). Si Google cerró la sesión, avisa que hay que
    /// entrar de nuevo.
    pub(super) fn mantener_sesion(cx: &mut Context<Self>) {
        cx.spawn(async move |vista, cx| {
            loop {
                cx.background_executor()
                    .timer(sesion::RENOVAR_CADA)
                    .await;
                let resultado = cx
                    .background_executor()
                    .spawn(async { sesion::mantener() })
                    .await;
                let seguir = vista.update(cx, |app, cx| match resultado {
                    sesion::Mantenimiento::Bien => {}
                    sesion::Mantenimiento::Fallo(error) => {
                        log::info!("no se pudieron renovar las cookies: {error}");
                    }
                    sesion::Mantenimiento::Cerrada => {
                        log::warn!("Google cerró la sesión");
                        sesion::salir();
                        app.cuenta = EstadoCuenta::SesionCerrada;
                        app.biblioteca = EstadoBiblioteca::Nada;
                        app.cerrar_playlists();
                        cx.notify();
                    }
                });
                // Si la ventana se cerró, terminar
                if seguir.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    /// Cerrar sesión: se borra del llavero
    pub fn salir(&mut self, cx: &mut Context<Self>) {
        sesion::salir();
        self.cuenta = EstadoCuenta::SinSesion;
        // Lo que suena ya no se cuenta en esa cuenta, y su historial no se muestra
        self.escucha = None;
        self.historial = EstadoHistorial::Nada;
        // La biblioteca era de esa cuenta: se vacía
        self.biblioteca = EstadoBiblioteca::Nada;
        self.cerrar_playlists();
        cx.notify();
    }
}
