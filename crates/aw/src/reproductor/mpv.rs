//! mpv: se lanza con la URL y se sigue la posición por su IPC (socket Unix, o tubería con
//! nombre en Windows).

use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

use anyhow::{Context, Result};
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;

use super::{FuturoReproduccion, Peticion, Posicion, Reproductor, Video};

pub struct Mpv {
    /// Ejecutable.
    pub programa: String,
    /// Argumentos extra (p. ej. `--fullscreen`).
    pub argumentos: Vec<String>,
}

impl Reproductor for Mpv {
    fn nombre(&self) -> &str {
        "mpv"
    }

    fn manda_cabeceras(&self) -> bool {
        true
    }

    fn reproducir<'a>(
        &'a self,
        peticion: Peticion,
        posicion: &'a (dyn Fn(Posicion) + Send + Sync),
    ) -> FuturoReproduccion<'a> {
        Box::pin(self.reproducir_(peticion, posicion))
    }
}

/// Dónde escucha mpv (socket o tubería) y dónde va su archivo de opciones.
fn rutas_ipc() -> (PathBuf, PathBuf) {
    let dir = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let n = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let base = format!("aw-mpv-{}-{n}", std::process::id());
    let ipc = if cfg!(windows) {
        PathBuf::from(format!(r"\\.\pipe\{base}"))
    } else {
        dir.join(format!("{base}.sock"))
    };
    (ipc, dir.join(format!("{base}.conf")))
}

#[cfg(unix)]
async fn conectar(ipc: &std::path::Path) -> std::io::Result<tokio::net::UnixStream> {
    tokio::net::UnixStream::connect(ipc).await
}

#[cfg(windows)]
async fn conectar(
    ipc: &std::path::Path,
) -> std::io::Result<tokio::net::windows::named_pipe::NamedPipeClient> {
    tokio::net::windows::named_pipe::ClientOptions::new().open(ipc)
}

impl Mpv {
    async fn reproducir_(
        &self,
        peticion: Peticion,
        posicion: &(dyn Fn(Posicion) + Send + Sync),
    ) -> Result<()> {
        let (socket, ruta_opciones) = rutas_ipc();
        // El token va en un archivo de opciones privado y no en la línea de órdenes, que
        // cualquier usuario del equipo puede ver con `ps`.
        let opciones = ArchivoOpciones::crear(&ruta_opciones, &peticion.token)?;
        let mut orden = Command::new(&self.programa);
        // Sin ventana de consola negra al lado del vídeo (p. ej. al abrir desde el navegador).
        #[cfg(windows)]
        orden.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
        let mut hijo = orden
            .arg(format!("--input-ipc-server={}", socket.display()))
            .arg(format!("--include={}", opciones.0.display()))
            // mpv decodifica por software si no se le dice otra cosa; por hardware gasta mucha menos
            // CPU y batería. auto-safe usa el hardware solo donde va bien.
            // Solo si el mpv.conf del usuario no elige ya (lo de la línea de órdenes manda), y antes
            // de `argumentos` para que se pueda cambiar desde [reproductor].
            .args((!hwdec_en_mpv_conf()).then_some("--hwdec=auto-safe"))
            // Abrir el siguiente antes de que acabe este: algunos archivos llevan más de 100 MiB
            // de fuentes, que mpv lee enteras antes de empezar.
            .arg("--prefetch-playlist=yes")
            .args(&self.argumentos)
            .args(lista(&peticion.videos))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .with_context(|| {
                t!(
                    "no se pudo ejecutar «%{programa}»; ¿está instalado?",
                    programa = self.programa
                )
                .to_string()
            })?;

        // Esperar a que mpv cree el socket (la primera vez que se abre puede tardar).
        let mut conexion = None;
        for _ in 0..200 {
            if let Ok(c) = conectar(&socket).await {
                conexion = Some(c);
                break;
            }
            if let Ok(Some(estado)) = hijo.try_wait() {
                let motivo = self.fallo(estado.code());
                anyhow::bail!(motivo.unwrap_or_else(|| {
                    t!("se cerró al arrancar (%{estado})", estado = estado).into()
                }));
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        let Some(conexion) = conexion else {
            let _ = hijo.wait().await;
            anyhow::bail!(
                "{}",
                t!("no dijo por dónde ibas: marca el episodio con + si lo terminaste")
            );
        };

        // Con el socket abierto, mpv ya ha leído sus opciones: el archivo sobra.
        drop(opciones);
        let (lectura, mut escritura) = tokio::io::split(conexion);
        // Si no se puede es que mpv ya se está cerrando: por qué, lo dice al salir.
        let _ = escritura
            .write_all(
                b"{\"command\":[\"observe_property\",1,\"playlist-pos\"]}\n\
                  {\"command\":[\"observe_property\",2,\"percent-pos\"]}\n\
                  {\"command\":[\"observe_property\",3,\"time-pos\"]}\n",
            )
            .await;

        let (mut video, mut pct, mut seg) = (None, None, None);
        let mut lineas = BufReader::new(lectura).lines();
        while let Ok(Some(linea)) = lineas.next_line().await {
            match propiedad(&linea) {
                // Lo que se sabía era del vídeo anterior.
                Some(("playlist-pos", v)) => {
                    // -1: ninguno.
                    video = v.filter(|&v| v >= 0.0).map(|v| v as usize);
                    (pct, seg) = (None, None);
                }
                Some(("percent-pos", v)) => pct = v,
                Some(("time-pos", v)) => seg = v,
                _ => continue,
            }
            if let (Some(video), Some(porcentaje), Some(segundos)) = (video, pct, seg) {
                posicion(Posicion {
                    video,
                    porcentaje,
                    segundos,
                });
            }
        }
        let estado = hijo.wait().await;
        if cfg!(unix) {
            let _ = std::fs::remove_file(&socket);
        }
        match estado.ok().and_then(|e| self.fallo(e.code())) {
            Some(motivo) => anyhow::bail!(motivo),
            None => Ok(()),
        }
    }

    /// Qué ha ido mal, según el código con el que sale mpv (0 si lo cierra quien lo ve).
    fn fallo(&self, codigo: Option<i32>) -> Option<String> {
        let motivo = match codigo? {
            1 if !self.argumentos.is_empty() => t!(
                "no ha podido arrancar: mira que las opciones de `argumentos` ([reproductor]) estén bien"
            ),
            2 => t!("no ha podido abrir el vídeo"),
            3 => t!("no ha podido abrir alguno de los vídeos"),
            _ => return None,
        };
        Some(motivo.into())
    }
}

/// Los vídeos para la línea de órdenes, cada uno con su título y su comienzo: lo que va entre
/// `--{` y `--}` solo vale para los de dentro.
fn lista(videos: &[Video]) -> Vec<String> {
    let mut a = Vec::new();
    for v in videos {
        a.push("--{".into());
        a.push(format!("--force-media-title={}", v.titulo));
        a.extend(v.inicio.map(|s| format!("--start={s:.1}")));
        a.push(v.url.clone());
        a.push("--}".into());
    }
    a
}

/// ¿Elige el `mpv.conf` del usuario cómo decodificar (`hwdec=…`)?
fn hwdec_en_mpv_conf() -> bool {
    let dir = if cfg!(windows) {
        std::env::var_os("APPDATA").map(|d| PathBuf::from(d).join("mpv"))
    } else {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
            .map(|d| d.join("mpv"))
    };
    dir.and_then(|d| std::fs::read_to_string(d.join("mpv.conf")).ok())
        .is_some_and(|t| elige_hwdec(&t))
}

/// ¿Hay una opción `hwdec` en este mpv.conf (fuera de los perfiles)?
fn elige_hwdec(conf: &str) -> bool {
    conf.lines()
        .map(str::trim)
        .take_while(|l| !l.starts_with('['))
        .any(|l| {
            let l = l.strip_prefix("--").unwrap_or(l);
            l.strip_prefix("hwdec")
                .is_some_and(|r| r.trim_start().starts_with('='))
        })
}

/// Archivo temporal (permisos 600) con las opciones de red de mpv, entre ellas la cabecera de
/// autenticación. Se borra al soltarlo.
struct ArchivoOpciones(PathBuf);

impl ArchivoOpciones {
    fn crear(ruta: &std::path::Path, token: &str) -> Result<Self> {
        use std::io::Write;
        // Un token con comillas o saltos de línea rompería (o ampliaría) el archivo.
        if token
            .chars()
            .any(|c| c.is_control() || c == '"' || c == ',')
        {
            anyhow::bail!("el token del servidor tiene caracteres no válidos");
        }
        let mut opciones = std::fs::OpenOptions::new();
        opciones.write(true).create_new(true);
        // En Windows, la carpeta temporal ya es solo del usuario.
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut opciones, 0o600);
        let mut f = opciones
            .open(ruta)
            .with_context(|| format!("no se pudo crear {}", ruta.display()))?;
        let archivo = Self(ruta.to_path_buf());
        writeln!(f, "http-header-fields=\"Authorization: Bearer {token}\"")?;
        // Si el servidor se reinicia a mitad de un episodio, esperarlo hasta un minuto. Si no, mpv
        // lo da por terminado y pasa al siguiente, que acabaría como visto. Con curl (desde la 0.42)
        // no espera nada entre intentos; las versiones sin él se saltan esa línea.
        writeln!(f, "curl-enabled=no")?;
        writeln!(f, "stream-lavf-o-append=reconnect_delay_max=60")?;
        Ok(archivo)
    }
}

impl Drop for ArchivoOpciones {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Nombre y valor numérico (None si ahora no tiene) de un cambio de propiedad de mpv, si lo es.
fn propiedad(linea: &str) -> Option<(&'static str, Option<f64>)> {
    let v: Value = serde_json::from_str(linea).ok()?;
    if v.get("event")?.as_str()? != "property-change" {
        return None;
    }
    let nombre = match v.get("name")?.as_str()? {
        "playlist-pos" => "playlist-pos",
        "percent-pos" => "percent-pos",
        "time-pos" => "time-pos",
        _ => return None,
    };
    Some((nombre, v.get("data").and_then(Value::as_f64)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn archivo_de_opciones_privado_y_temporal() {
        let dir = std::env::temp_dir().join(format!("aw-prueba-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let ruta = dir.join("mpv.conf");
        let a = ArchivoOpciones::crear(&ruta, "abc123").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let meta = std::fs::metadata(&ruta).unwrap();
            assert_eq!(meta.permissions().mode() & 0o777, 0o600);
        }
        let texto = std::fs::read_to_string(&ruta).unwrap();
        let cabecera = "http-header-fields=\"Authorization: Bearer abc123\"";
        assert!(texto.lines().any(|l| l == cabecera), "{texto}");
        drop(a);
        assert!(!ruta.exists());
        assert!(ArchivoOpciones::crear(&ruta, "a\"\nb").is_err());
        assert!(!ruta.exists());
        std::fs::remove_dir(&dir).unwrap();
    }

    #[test]
    fn hwdec_del_mpv_conf() {
        assert!(elige_hwdec("slang=es\nhwdec=vaapi\n"));
        assert!(elige_hwdec("  hwdec = no"));
        assert!(!elige_hwdec("# hwdec=vaapi\nhwdec-codecs=all\n"));
        assert!(!elige_hwdec("slang=es\n[perfil]\nhwdec=vaapi\n"));
        assert!(!elige_hwdec(""));
    }

    #[test]
    fn lee_propiedades() {
        let l = r#"{"event":"property-change","id":1,"name":"percent-pos","data":86.5}"#;
        assert_eq!(propiedad(l), Some(("percent-pos", Some(86.5))));
        let l = r#"{"event":"property-change","id":2,"name":"time-pos","data":12.25}"#;
        assert_eq!(propiedad(l), Some(("time-pos", Some(12.25))));
        assert_eq!(
            propiedad(r#"{"event":"property-change","id":1,"name":"percent-pos"}"#),
            Some(("percent-pos", None))
        );
        assert_eq!(
            propiedad(r#"{"event":"property-change","id":3,"name":"volume","data":50}"#),
            None
        );
        assert_eq!(
            propiedad(r#"{"data":null,"error":"success","request_id":0}"#),
            None
        );
    }

    fn hay(programa: &str) -> bool {
        let version = if programa == "mpv" {
            "--version"
        } else {
            "-version"
        };
        let hay = std::process::Command::new(programa)
            .arg(version)
            .output()
            .is_ok();
        if !hay {
            eprintln!("{programa} no está instalado: prueba omitida");
        }
        hay
    }

    /// mpv sin ventana, sonido ni la configuración del usuario.
    fn mpv(otro_argumento: Option<&str>) -> Mpv {
        Mpv {
            programa: "mpv".into(),
            argumentos: ["--no-config", "--vo=null", "--ao=null"]
                .into_iter()
                .chain(otro_argumento)
                .map(String::from)
                .collect(),
        }
    }

    #[tokio::test]
    async fn dice_por_que_no_se_ha_visto() {
        if !hay("mpv") {
            return;
        }
        let error = async |mpv: Mpv| {
            let peticion = Peticion {
                token: "t".into(),
                videos: vec![Video {
                    url: "/no/existe.mkv".into(),
                    titulo: "Serie — 1".into(),
                    inicio: None,
                }],
            };
            let r = mpv.reproducir(peticion, &|p| panic!("{p:?}"));
            let r = tokio::time::timeout(Duration::from_secs(30), r).await;
            r.unwrap().unwrap_err().to_string()
        };
        assert_eq!(error(mpv(None)).await, "no ha podido abrir el vídeo");
        let mal = error(mpv(Some("--no-existe"))).await;
        assert!(mal.contains("`argumentos`"), "{mal}");
        let otro = Mpv {
            programa: "este-programa-no-existe".into(),
            argumentos: vec![],
        };
        let mal = error(otro).await;
        assert!(mal.contains("¿está instalado?"), "{mal}");
    }

    /// Un vídeo de 3 s hecho con ffmpeg.
    fn hacer_video(ruta: &std::path::Path, fuente: &str) {
        let ok = std::process::Command::new("ffmpeg")
            .args(["-loglevel", "error", "-y", "-f", "lavfi", "-i"])
            .args([fuente, "-t", "3", "-c:v", "mjpeg", "-q:v", "2"])
            .arg(ruta)
            .status()
            .unwrap()
            .success();
        assert!(ok);
    }

    /// Con mpv de verdad y dos vídeos de 3 s.
    #[tokio::test]
    async fn sigue_una_lista_con_mpv() {
        if !hay("mpv") || !hay("ffmpeg") {
            return;
        }
        let dir = std::env::temp_dir().join(format!("aw-prueba-lista-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let videos: Vec<Video> = (0..2)
            .map(|i| {
                let ruta = dir.join(format!("{i}.mkv"));
                hacer_video(&ruta, "testsrc=size=64x64:rate=10");
                Video {
                    url: ruta.to_string_lossy().into(),
                    titulo: format!("Serie, «rara» — {i}"),
                    // Solo el segundo: no debe afectar al primero.
                    inicio: (i == 1).then_some(1.0),
                }
            })
            .collect();
        let vistas = std::sync::Mutex::new(Vec::new());
        let peticion = Peticion {
            token: "t".into(),
            videos,
        };
        let anotar = |p: Posicion| vistas.lock().unwrap().push(p);
        tokio::time::timeout(
            Duration::from_secs(30),
            mpv(None).reproducir(peticion, &anotar),
        )
        .await
        .unwrap()
        .unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        let vistas = vistas.into_inner().unwrap();
        assert!(vistas.is_sorted_by_key(|p| p.video), "{vistas:?}");
        let de = |i: usize| vistas.iter().filter(move |p| p.video == i);
        assert!(de(0).next().unwrap().segundos < 0.9, "{vistas:?}");
        assert!(de(0).next_back().unwrap().porcentaje > 85.0, "{vistas:?}");
        // El segundo empieza en su segundo 1 y nunca con lo que quedaba del primero.
        let primera = de(1).next().unwrap();
        assert!((0.8..2.0).contains(&primera.segundos), "{vistas:?}");
        assert!(primera.porcentaje < 85.0, "{vistas:?}");
        assert!(de(1).next_back().unwrap().porcentaje > 85.0, "{vistas:?}");
    }

    /// Manda el vídeo poco a poco (en unos dos segundos), desde donde se pida.
    async fn servir_video(mut c: tokio::net::TcpStream, video: std::sync::Arc<Vec<u8>>) {
        use tokio::io::AsyncReadExt;
        let mut pide = [0; 4096];
        let n = c.read(&mut pide).await.unwrap_or(0);
        let pide = String::from_utf8_lossy(&pide[..n]).to_lowercase();
        let desde = pide
            .split_once("range: bytes=")
            .and_then(|(_, r)| r.split('-').next()?.parse().ok())
            .unwrap_or(0);
        let (total, resto) = (video.len(), &video[desde..]);
        let cabecera = format!(
            "HTTP/1.1 206 Partial Content\r\nAccept-Ranges: bytes\r\nContent-Length: {}\r\n\
             Content-Range: bytes {desde}-{}/{total}\r\n\r\n",
            resto.len(),
            total - 1,
        );
        let _ = c.write_all(cabecera.as_bytes()).await;
        for trozo in resto.chunks(total / 20) {
            if c.write_all(trozo).await.is_err() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }

    /// Si el servidor se reinicia a mitad de un episodio, mpv lo espera y sigue por donde iba.
    #[tokio::test]
    async fn aguanta_un_reinicio_del_servidor() {
        use tokio::net::TcpListener;
        if !hay("mpv") || !hay("ffmpeg") {
            return;
        }
        let ruta = std::env::temp_dir().join(format!("aw-prueba-corte-{}.mkv", std::process::id()));
        // Con ruido, para que no quepa entero en lo que se manda antes del corte.
        let fuente = "testsrc=size=640x360:rate=25,noise=alls=60:allf=t";
        hacer_video(&ruta, fuente);
        let video = std::sync::Arc::new(std::fs::read(&ruta).unwrap());
        std::fs::remove_file(&ruta).unwrap();

        let servidor = |escucha: TcpListener| {
            let video = video.clone();
            tokio::spawn(async move {
                // Al parar el servidor se cortan también sus conexiones.
                let mut conexiones = tokio::task::JoinSet::new();
                loop {
                    let (c, _) = escucha.accept().await.unwrap();
                    conexiones.spawn(servir_video(c, video.clone()));
                }
            })
        };
        let escucha = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let donde = escucha.local_addr().unwrap();
        let antes = servidor(escucha);
        let reinicio = async {
            tokio::time::sleep(Duration::from_millis(1200)).await;
            antes.abort();
            tokio::time::sleep(Duration::from_millis(500)).await;
            let _despues = servidor(TcpListener::bind(donde).await.unwrap());
            std::future::pending::<()>().await;
        };
        let vistas = std::sync::Mutex::new(Vec::new());
        let peticion = Peticion {
            token: "t".into(),
            videos: (1..=2)
                .map(|i| Video {
                    url: format!("http://{donde}/{i}.mkv"),
                    titulo: format!("Serie — {i}"),
                    inicio: None,
                })
                .collect(),
        };
        let anotar = |p: Posicion| vistas.lock().unwrap().push(p);
        let mpv = mpv(Some("--speed=2"));
        tokio::select! {
            r = mpv.reproducir(peticion, &anotar) => r.unwrap(),
            () = reinicio => {}
            () = tokio::time::sleep(Duration::from_secs(30)) => panic!("no termina"),
        }
        let vistas = vistas.into_inner().unwrap();
        assert!(vistas.is_sorted_by_key(|p| p.video), "{vistas:?}");
        for i in 0..2 {
            let ultima = vistas.iter().rfind(|p| p.video == i).unwrap();
            assert!(ultima.porcentaje > 85.0, "{vistas:?}");
        }
    }
}
