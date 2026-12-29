//! Lo común a todas las peticiones por red, y sus errores en pocas palabras: los de reqwest llevan la
//! dirección entera y todos los errores de dentro, en inglés; no caben en la interfaz ni ayudan a
//! quien la usa.

use std::borrow::Cow;
use std::error::Error;
use std::io::ErrorKind;
use std::net::ToSocketAddrs;

use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use tokio::sync::oneshot;

/// Un cliente HTTP sin nada puesto, salvo cómo busca las direcciones.
pub fn cliente() -> reqwest::ClientBuilder {
    reqwest::Client::builder().dns_resolver(Dns)
}

/// Pregunta las direcciones al sistema, como reqwest, pero en un hilo suelto. La consulta no se
/// puede cortar y, en los hilos de tokio, aw tendría que esperarla para terminar: con un DNS que no
/// contesta, varios segundos después de haber salido.
struct Dns;

impl Resolve for Dns {
    fn resolve(&self, nombre: Name) -> Resolving {
        Box::pin(async move {
            let (tx, rx) = oneshot::channel();
            std::thread::Builder::new().spawn(move || {
                let _ = tx.send((nombre.as_str(), 0).to_socket_addrs());
            })?;
            Ok(Box::new(rx.await??) as Addrs)
        })
    }
}

/// «AniList no responde: conexión rechazada».
pub fn no_responde(quien: &str, e: &reqwest::Error) -> String {
    t!(
        "%{quien} no responde: %{causa}",
        quien = quien,
        causa = causa(e)
    )
    .into()
}

/// Por qué ha fallado una petición.
fn causa(e: &reqwest::Error) -> Cow<'static, str> {
    if e.is_timeout() {
        return t!("tarda demasiado");
    }
    if let Some(codigo) = e.status() {
        return t!("error %{codigo}", codigo = codigo.as_u16());
    }
    let mut origen = e.source();
    while let Some(o) = origen {
        let texto = o.to_string();
        if texto.contains("dns error") {
            return t!("no se encuentra su dirección");
        }
        if texto.contains("certificate") {
            return t!("su certificado no vale");
        }
        match o.downcast_ref::<std::io::Error>().map(|e| e.kind()) {
            Some(ErrorKind::ConnectionRefused) => return t!("conexión rechazada"),
            Some(ErrorKind::NetworkUnreachable | ErrorKind::HostUnreachable) => {
                return t!("no hay red");
            }
            Some(ErrorKind::TimedOut) => return t!("tarda demasiado"),
            _ => {}
        }
        origen = o.source();
    }
    if e.is_connect() {
        t!("no se puede conectar")
    } else if e.is_decode() {
        t!("no se entiende lo que contesta")
    } else {
        t!("se ha cortado la conexión")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[tokio::test]
    async fn en_pocas_palabras() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let pedir = async |url: &str| {
            let http = cliente()
                .timeout(Duration::from_millis(300))
                .build()
                .unwrap();
            let r = async { http.get(url).send().await?.json::<u32>().await }.await;
            no_responde("Algo", &r.unwrap_err())
        };
        assert_eq!(
            pedir("http://127.0.0.1:9/x").await,
            "Algo no responde: conexión rechazada"
        );
        assert_eq!(
            pedir("http://no-existe.invalid/x").await,
            "Algo no responde: no se encuentra su dirección"
        );
        let escucha = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/", escucha.local_addr().unwrap());
        tokio::spawn(async move {
            // El primero se queda esperando, al segundo se le cuelga y al tercero se le contesta otra cosa.
            let (_callado, _) = escucha.accept().await.unwrap();
            drop(escucha.accept().await.unwrap());
            let (mut c, _) = escucha.accept().await.unwrap();
            let _ = c.read(&mut [0; 1024]).await.unwrap();
            let html = b"HTTP/1.1 200 OK\r\ncontent-length: 6\r\n\r\n<html>";
            c.write_all(html).await.unwrap();
            std::future::pending::<()>().await;
        });
        assert_eq!(pedir(&url).await, "Algo no responde: tarda demasiado");
        assert_eq!(
            pedir(&url).await,
            "Algo no responde: se ha cortado la conexión"
        );
        assert_eq!(
            pedir(&url).await,
            "Algo no responde: no se entiende lo que contesta"
        );
    }
}
