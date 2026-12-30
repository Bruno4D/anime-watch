# aw

Sincroniza tu anime con AniList, reproduce los episodios de tu servidor en mpv (o VLC u otro)
marcándolos como vistos y descarga de nekoBT y nyaa.si (también automáticamente, solo con los
subtítulos que elijas: castellano, español, inglés…).
Se usa desde la terminal o desde el navegador.

## Instalar

Descarga el binario de tu sistema de la [última versión](https://github.com/Bruno4D/anime-watch/releases/latest)
(`aw-linux-x86_64`, `aw-linux-arm64`, `aw-windows-x86_64.exe` o `aw-macos-arm64`), o
compílalo con Rust:

```sh
cargo install --git https://github.com/Bruno4D/anime-watch aw
```

Para ver los episodios necesitas además un reproductor: [mpv](https://mpv.io) es el
recomendado, pero también vale VLC u otro (ver [Otros reproductores](#otros-reproductores)).

## Empezar

Elige tu caso:

- **En la terminal, con todo en este PC.** Ejecuta `aw`: la primera vez te guía para iniciar
  sesión en AniList y elegir dónde está tu anime. Luego, `aw` abre la interfaz.
- **En la terminal, con la biblioteca en un servidor** (ver [Servidor](#servidor)). Ejecuta
  `aw vincular` y escribe la dirección del servidor y un código de vinculación. El primer
  equipo usa en su lugar el token de `/etc/aw-servidor/config.toml`; los siguientes, un código
  de `aw dispositivos codigo` o de la pestaña Dispositivos de la web.
- **En Windows, sin terminal.** Abre `aw.exe` con doble clic y escribe la dirección del
  servidor y un código. Desde entonces, el doble clic abre [la web](#la-web): ahí ves tu lista
  y, con ▶, el episodio se abre en tu reproductor.

Para abrir la web desde cualquier equipo ya conectado: `aw web` (entra sola, sin código).

**Si algo no va**, ejecuta `aw diagnostico`: comprueba la sesión de AniList, el servidor (y si es de
antes que tu aw), el reproductor y los enlaces de la web, y dice cómo arreglar lo que falle. Cada paso
se puede repetir por separado con `aw login`, `aw configurar` y `aw vincular`.

aw trae su propio cliente de API de AniList. Si prefieres usar uno tuyo, créalo en
<https://anilist.co/settings/developer> con **Redirect URL** `https://anilist.co/api/v2/oauth/pin`
y pon su ID en la configuración:

```toml
[anilist]
client_id = "12345"
```

## Linux, macOS y Windows

`aw` funciona en los tres. Además necesitas `mpv` para reproducir y, en el modo local,
qBittorrent y `ffprobe` (viene con ffmpeg):

| Sistema | Instalar lo necesario |
|---|---|
| Arch / CachyOS | `sudo pacman -S mpv ffmpeg qbittorrent` |
| macOS | `brew install mpv ffmpeg` y `brew install --cask qbittorrent` |
| Windows | [Scoop](https://scoop.sh): `scoop bucket add extras` y `scoop install mpv ffmpeg`; qBittorrent, con su instalador oficial |

Las rutas de este README son las de Linux. En los otros sistemas:

| | Linux | macOS | Windows |
|---|---|---|---|
| Configuración y sesión | `~/.config/aw/` | `~/Library/Application Support/aw/` | `%APPDATA%\aw\config\` |
| Datos del modo local | `~/.local/share/aw/` | `~/Library/Application Support/aw/` | `%APPDATA%\aw\data\` |
| Configuración de qBittorrent | `~/.config/qBittorrent/qBittorrent.conf` | `~/Library/Preferences/qBittorrent/qBittorrent.ini` | `%APPDATA%\qBittorrent\qBittorrent.ini` |
| Servidor local en segundo plano | servicio de systemd | agente de launchd | `aw servidor` a mano |

El servidor aparte (`aw servidor --config …` como servicio) sigue siendo solo para Linux.

### Otros reproductores

mpv es el que mejor va, pero puedes usar otro con `programa` en `[reproductor]` (o en
Opciones, F6):

```toml
[reproductor]
programa = "vlc"   # o 'C:\Program Files\VideoLAN\VLC\vlc.exe', "celluloid", "mpc-hc64"…
```

| | Sigue por dónde vas y marca lo visto | Cómo recibe el vídeo |
|---|---|---|
| mpv (y mpv.net) | sí | con el token en una cabecera |
| VLC | sí, por su interfaz HTTP (solo en 127.0.0.1 y con una contraseña nueva cada vez) | enlace firmado |
| Cualquier otro | no: márcalo con `+` al terminar | enlace firmado |

Los que no son mpv no pueden mandar el token, así que aw le pide al servidor un **enlace
firmado**: vale solo para ese archivo, caduca a las 12 horas, deja de valer si quitas el
dispositivo que lo pidió y no lleva el token. El tipo se deduce del nombre del ejecutable; si
usas un script o un nombre raro, indícalo con `tipo = "mpv"`, `"vlc"` u `"otro"`. Hace falta
que el servidor también esté actualizado.

## Dos modos: servidor aparte o todo en tu PC

- **Con servidor** (`[servidor]` en la config): la biblioteca, qBittorrent y `aw servidor` están
  en otra máquina; `aw` se conecta por la red (ver [Servidor](#servidor)).
- **Local** (`[local]`): no hace falta ninguna otra máquina. `aw` arranca el mismo servidor
  dentro de sí mismo, escuchando solo en `127.0.0.1` (puerto libre y token nuevo en cada
  arranque), y todo funciona igual. Necesitas qBittorrent en tu PC (y `ffprobe` para comprobar
  los subtítulos).

  aw habla con qBittorrent por su interfaz web. Si no está activada, `aw configurar` se ofrece a
  activarla: escribe en la configuración de qBittorrent (`~/.config/qBittorrent/qBittorrent.conf`
  en Linux, o la de Flatpak; ver la tabla de arriba para macOS y Windows) que escuche solo en
  `127.0.0.1:8080` (o el siguiente puerto libre) sin pedir contraseña desde este PC, guarda antes
  una copia con `.antes-de-aw` al final del nombre y abre qBittorrent. Si ya la tenías activada,
  respeta su dirección y su puerto y solo quita la contraseña para este PC. Ten en cuenta que, así,
  cualquier programa de tu usuario puede manejar qBittorrent.

  qBittorrent no abre su interfaz web sin tener una contraseña puesta, aunque desde este PC no se
  pida: si no la tienes, aw pone una al azar. Para entrar desde otro equipo, escribe la tuya en las
  opciones de qBittorrent (Interfaz web).

  **Sin interfaz web** (si dices que no): al descargar, aw le pasa el torrent a qBittorrent
  (`qbittorrent --save-path=… --category=anime`, abriéndolo si está cerrado) y ya está. Como no
  puede ver los torrents, no hay descargas automáticas, lista de descargas ni organizar, y un
  episodio a medio bajar aparece como disponible. En la config queda `interfaz_web = false`
  en `[local.qbittorrent]`; vuelve a ejecutar `aw configurar` para activarla.

`aw configurar` elige el modo, comprueba la conexión con el servidor o con qBittorrent y lo
escribe en la configuración sin tocar el resto. Puedes volver a ejecutarlo cuando quieras.

**Servidor local en segundo plano.** Sin más, el servidor local funciona mientras `aw` está
abierto. Para que vigile la carpeta y haga las descargas automáticas también con `aw` cerrado,
`aw configurar` puede instalar el servicio de usuario de systemd `aw-local.service` (en macOS, el
agente de launchd `~/Library/LaunchAgents/aw.servidor.plist`), que ejecuta `aw servidor` (el
servidor sin interfaz) al iniciar sesión. En Windows no hay servicio: deja `aw servidor` abierto
en otra terminal. Con él en marcha, `aw` se conecta a
ese servidor en vez de arrancar otro; nunca hay dos a la vez sobre la misma biblioteca (si abres
`aw` antes, `aw servidor` espera a que lo cierres y entonces toma el relevo). Para que funcione
aunque no hayas iniciado sesión: `loginctl enable-linger`.

```sh
systemctl --user status aw-local      # ¿está en marcha?
journalctl --user -u aw-local -f      # qué va haciendo
# macOS: launchctl list aw.servidor  ·  tail -f ~/Library/Application\ Support/aw/servidor.log
```

A mano, la configuración es esta:

```toml
# ~/.config/aw/config.toml (en lugar de [servidor])
[local]
biblioteca = "~/Anime"
# bd = "~/.local/share/aw/biblioteca.db"   # por defecto

[local.qbittorrent]
# url = "http://127.0.0.1:8080"
# usuario = "admin"
# "contraseña" = "…"   # con comillas (por la «ñ»)
# carpeta = "~/Descargas/anime"   # por defecto, la biblioteca
```

El registro del servidor local va a `~/.local/share/aw/servidor.log` (o al journal, con el
servicio). Al pasar de 5 MB se empieza otro y el anterior queda en `servidor.log.1`. `[servidor]` y
`[local]` no pueden estar a la vez.

## Servidor

`aw servidor` vigila la carpeta de anime (inotify), identifica cada serie buscándola en AniList
(solo acepta coincidencias exactas; lo dudoso queda «sin identificar» para que lo vincules tú)
y sirve los vídeos por HTTP con token para que tu reproductor los abra, también desde fuera de
casa.

### Con Docker (NAS o cualquier sistema)

`despliegue/docker/` tiene un `compose.yaml` con aw-servidor y qBittorrent, y una
configuración de ejemplo; los pasos están en su [LEEME](despliegue/docker/LEEME.md).

### Instalación en Ubuntu

En este PC hace falta [`cargo-zigbuild`](https://github.com/rust-cross/cargo-zigbuild)
(usa `zig` para compilar contra la glibc de Ubuntu 22.04+):

```sh
cargo install cargo-zigbuild
despliegue/instalar.sh tu-usuario@ip-del-servidor
```

La primera vez crea `/etc/aw-servidor/config.toml` con un token nuevo y lo muestra. Revisa la
ruta de `biblioteca` y activa el servicio:

```sh
sudo nano /etc/aw-servidor/config.toml
sudo systemctl enable --now aw-servidor
journalctl -u aw-servidor -f            # ver qué va identificando
```

Las siguientes veces, el mismo script actualiza el binario y reinicia el servicio. Si actualizas
aw en tu PC y el servidor se queda atrás, lo dicen `aw diagnostico` y Opciones (F6). En el
servidor se instala el mismo `aw` que en tu PC (`/usr/local/bin/aw`); el servicio sigue
llamándose `aw-servidor`.
El servicio está aislado: solo puede escribir en su base de datos y en la carpeta de la
`biblioteca`, que el script lee de `config.toml`. **Si cambias la ruta de `biblioteca`, vuelve a
ejecutar el script** para que el servicio pueda borrar y organizar en la carpeta nueva.
`aw servidor -c /etc/aw-servidor/config.toml escanear` muestra cómo ha identificado cada archivo.

### Configuración del cliente

En `~/.config/aw/config.toml` de tu PC:

```toml
[servidor]
url = "http://IP-DEL-SERVIDOR:8081"
token = "el token de /etc/aw-servidor/config.toml"

[reproductor]
# programa = "mpv"          # o "vlc", u otro (ver «Otros reproductores»)
# argumentos = ["--fullscreen"]   # aw ya pasa --hwdec=auto-safe; "--hwdec=no" lo quita
# umbral_visto = 0.85        # a partir del 85 % el episodio cuenta como visto
```

### Tu sesión de AniList en el servidor

Para que lo que veas desde la web o desde otros equipos se anote en AniList, el servidor
necesita tu sesión. `aw login` y `aw configurar` se ofrecen a dársela. El servidor guarda cada
episodio visto antes de contestar y lo anota en cuanto AniList responde: si no hay conexión o
AniList pide esperar, lo reintenta sin perderlo. Usa las mismas reglas que el TUI (sube el
progreso si iba por debajo, pasa a Completado en el último episodio, etc.). La base de datos del
servidor queda con permisos 600, porque guarda ese token.

### Dispositivos

Cada equipo o navegador conectado al servidor puede tener su propio token, que se quita sin
tocar los demás. Para conectar uno nuevo:

1. En un equipo ya conectado: `aw dispositivos codigo`. Da un código como `K7QP-3MXD`, que
   vale 10 minutos y una sola vez.
2. En el nuevo: `aw vincular` (o `aw configurar`), la URL del servidor y ese código, en lugar
   del token. En Windows basta con abrir `aw.exe` con doble clic la primera vez.

`aw dispositivos` los lista y `aw dispositivos quitar <número>` revoca uno al momento. El
servidor solo guarda la huella (SHA-256) de cada token, y diez códigos erróneos seguidos anulan
los que haya activos. El token de `/etc/aw-servidor/config.toml` sigue valiendo para todo: es el
maestro y no se puede revocar salvo cambiándolo ahí.

### La web

El servidor sirve una página en su propia dirección (p. ej. `http://10.8.0.1:8081/`), pensada
para los equipos donde no usas la terminal. Tiene tres pestañas:

- **Viendo**: lo que ves en AniList, con el progreso (− / +), la nota y ▶ para abrir el
  siguiente episodio en tu reproductor si ya está descargado. Al terminar uno sin nota con `+`, la fila
  te la pide (o «Sin nota»).
- **Dispositivos**: lista, revoca y crea códigos de vinculación.
- **AniList**: da tu sesión al servidor o se la quita.

`aw web` la abre ya dentro. Si no, para entrar se usa un código de vinculación, igual que con un
equipo nuevo. El navegador queda
como un dispositivo más, con su token en una cookie `HttpOnly` y `SameSite=Strict` (la página no
la puede leer). Lo que cambia algo solo se acepta si viene de la propia página. «Salir» lo
revoca. La página, el JS y el CSS van dentro del binario, sin nada de fuera, y con una
Content-Security-Policy estricta. Va por HTTP, así que úsala solo en tu red o por WireGuard,
como el resto del servidor.

Para que ▶ abra mpv, ese equipo necesita aw con los enlaces registrados (ver abajo). En Windows
basta con descargar `aw.exe`, abrirlo una vez con doble clic y escribir un código.

### Enlaces `aw://`

`aw enlaces` (también lo ofrecen `aw vincular` y `aw configurar`) hace que los enlaces
`aw://ver/<anime>/<episodio>` se abran con este aw: reproduce el episodio en tu reproductor desde tu
servidor, sigue por donde ibas y, al pasar del umbral, lo anota como visto (con la sesión del
servidor si la tiene, y si no con la de este equipo). Así la web puede abrir el reproductor en el equipo
desde el que la usas. Se registra solo para tu usuario: en Linux con un `.desktop` y
`mimeapps.list`, y en Windows en `HKEY_CURRENT_USER`. `aw enlaces quitar` lo deshace. En macOS
aún no funciona.

El enlace solo lleva dos números. Cualquier otra cosa (URLs, opciones para mpv, texto de más)
se rechaza, y el servidor y el token salen siempre de tu configuración, nunca del enlace: una
web ajena, como mucho, te podría abrir un episodio de tu propio servidor.

## Órdenes

| Orden | Qué hace |
|---|---|
| `aw` | Interfaz completa |
| `aw login` / `aw logout` | Iniciar / cerrar sesión |
| `aw configurar` | Elegir dónde está tu anime (servidor aparte, este PC o ninguno) |
| `aw servidor` | Modo local: el servidor sin interfaz (lo usa `aw-local.service`) |
| `aw servidor -c <config>` | Servidor aparte (lo usa `aw-servidor.service` en el servidor) |
| `aw servidor token` | Genera un token para la configuración del servidor |
| `aw web` | Abre la web del servidor en el navegador, ya dentro |
| `aw diagnostico` | Comprueba que todo está listo y dice cómo arreglar lo que falle |
| `aw vincular` | Conecta este equipo con el servidor con un código de vinculación |
| `aw enlaces [quitar]` | Abre con este aw los enlaces `aw://` de la web (ver [Enlaces](#enlaces-aw)) |
| `aw abrir aw://ver/<anime>/<ep>` | Reproduce un episodio desde un enlace (lo usa el navegador) |
| `aw dispositivos [codigo \| quitar <n>]` | Dispositivos vinculados al servidor (ver [Dispositivos](#dispositivos)) |
| `aw lista [-e pendiente]` | Lista por terminal (por defecto «viendo»; vale abreviar: `-e pend`) |
| `aw progreso frieren [+1]` | Cambia el progreso (`+N`, `-N` o número exacto); sin número, dice por cuál vas |

En `aw progreso` vale parte del título o el id de AniList. Si coinciden varios, se entiende el que
estás viendo o el que se llama justo así; si sigue sin estar claro, los enseña y no cambia nada.

## Interfaz

Arriba, las secciones: **Lista**, **Biblioteca**, **Torrents**, **Buscar**, **Calendario** y
**Opciones** (`Tab` o `F1`-`F6`), y el estado de la conexión con el servidor. Abajo, las teclas más
usadas de lo que tienes delante; `?` las enseña todas.

### Lo que es igual en todas

**Moverse**: `↑/↓` o `j/k`, `AvPág`/`RePág`, `Inicio/Fin` o `g/G`; `←/→` o los números cambian de
pestaña. `Intro` abre lo elegido.

**Buscar**: `/` escribe en la línea de encima de la tabla, donde se ve siempre lo que hay buscado.

- Sale lo último que buscaste, seleccionado: escribir empieza otra búsqueda y `←/→` corrige la que
  hay.
- Mientras escribes, `↑/↓` (o `Ctrl+K`/`Ctrl+J`) mueven la tabla. `Intro` acepta y `Esc` lo deja
  todo como estaba.
- En la Lista, la Biblioteca y el Calendario se busca en todos los títulos del anime, con las
  palabras en cualquier orden y sin que importen mayúsculas, tildes ni signos: «rezero» encuentra
  «Re:ZERO», y «frieren s2», «Sousou no Frieren 2nd Season». Sale lo de todas las pestañas; al
  quitar la búsqueda vuelves a la de antes.
- Buscar le pregunta a AniList en cuanto paras de escribir, y Torrents, a nekoBT y nyaa al pulsar
  `Intro` (solo encuentran palabras enteras).

**`Esc`** quita lo que haya puesto, de una cosa en una: la búsqueda, los filtros, lo marcado… Nunca
sale de aw; para eso, `q`.

**Ordenar y filtrar**: `o` elige el orden. En la Lista y en Buscar, `f` abre los filtros (temporada,
año, formato, emisión, país, fuente, episodios, nota mínima, géneros y etiquetas) y `t` deja solo lo
de esta temporada. En Torrents, `f` abre los de nekoBT. En el panel, `Intro` cambia el elegido, `x`
lo quita, `X` los quita todos y `Esc` aplica y cierra.

- El año, los episodios y la nota **se escriben en su fila**, sin abrir nada: `2019`, `2015-2020`,
  `2020+` (desde 2020) o `-1999` (hasta 1999). Al lado se ve lo que se entiende; `Intro` o `↑/↓` lo
  aceptan y `Esc` deja el que había.
- Los demás se eligen en un menú, con las flechas o con su número. Si tiene más de nueve opciones,
  se busca escribiendo, y sale primero lo que más se parece.
- Los géneros y etiquetas se piden (✓) o se excluyen (✗), y se cumplen **todos** a la vez. Al marcar
  uno con `Intro`, lo escrito queda seleccionado: para buscar otro no hay que borrarlo. Al abrir el
  menú, los elegidos salen delante. Las etiquetas están en inglés, como en AniList.

**Un anime**: estas teclas hacen lo mismo en la Lista, la Biblioteca, Buscar, el Calendario y la
ficha.

| Tecla | Qué hace |
|---|---|
| `i` | Abre la ficha (también `Intro`, salvo en la Biblioteca) |
| `+` / `-` | Episodio siguiente / anterior |
| `e` | Cambia el estado, o lo añade a tu lista |
| `s` | Le pone nota, de 0 a 10 (vacío o 0, sin nota) |
| `p` | Reproduce el siguiente episodio (en la Biblioteca y el Calendario, el de la fila) |
| `v` | Gestiona los episodios descargados |
| `b` | Busca torrents del siguiente episodio (en el Calendario, el de la fila) |
| `x` / `X` | Borra del servidor los episodios vistos / el anime entero |
| `a` | Lo abre en AniList |

`r` recarga sin perder la fila elegida. `u` deshace el último cambio de episodio, estado o nota de
esta sesión, también lo marcado como visto por el reproductor; varias veces, los anteriores (hasta
20). Deshacer «añadir a tu lista» lo quita de tu lista en AniList.

Lo que no se puede deshacer (borrar u organizar archivos) pide confirmación: `s` (o `y`) sigue
adelante y cualquier otra tecla lo cancela.

Las teclas se cambian en [Opciones](#opciones), salvo `Esc`, `Ctrl+C` y los números.

### Lista

Pestañas Viendo (incluye lo que estás reviendo, marcado con ↻) · Pendiente · En pausa ·
Completado · Abandonado · Todos (con el estado de cada uno al lado). Color del título:

- **verde**: el siguiente episodio ya está en el servidor. La columna «Servidor» muestra qué
  episodios hay (p. ej. `6-8,10,12`).
- **amarillo**: hay episodios emitidos sin ver. La columna «Emitido · próximo» dice por cuál va lo
  que está en emisión y cuándo sale el siguiente.
- **magenta**: lo estás reviendo.

El círculo de la izquierda indica la emisión: verde en emisión · azul finalizado · naranja sin
estrenar · rojo cancelado. Un `*` amarillo, un cambio aún no enviado a AniList.

`p` reproduce el siguiente episodio. Al pasar el 85 % se marca como visto en AniList, con los
cambios de estado automáticos (Pendiente → Viendo, último episodio → Completado; empezar de nuevo
algo completado → Reviendo). Si cierras el reproductor a mitad de episodio, la próxima vez sigue por
donde ibas (unos segundos antes).

Detrás de ese episodio van en la lista de reproducción los siguientes que tengas en el servidor,
hasta el primero que falte (como mucho 24 en total): se ven seguidos y cada uno se marca como visto al
pasar su 85 %. Lo mismo al reproducir cualquier episodio sin ver desde otra sección; uno ya visto
se abre solo. Con reproductores que no dicen por dónde van (ni mpv ni VLC) se abre solo uno.

Si el servidor se reinicia a mitad de un episodio, mpv lo espera hasta un minuto y sigue por el mismo
punto.

Si sales con un episodio abierto, aw espera a que cierres el reproductor para apuntar hasta dónde lo
has visto; `s` sale ya, sin apuntarlo.

`v` abre **gestionar episodios**: los episodios de ese anime que hay en el servidor (vistos, sin
ver y a medias). `Intro` ve el seleccionado (ver uno antiguo no baja tu progreso); `espacio` marca
y `*` marca todos; `d` borra los marcados (o el seleccionado) y `x` los ya vistos, siempre con
confirmación.

La **ficha** enseña la portada, sinopsis, géneros, títulos alternativos, etiquetas, estudio, fechas,
episodios en el servidor y relacionados (navegables con `←/→` + `Intro`; `Esc` vuelve). La portada
se ve como imagen real en terminales con protocolo gráfico (kitty, WezTerm, Ghostty, foot,
Konsole…) y con bloques de colores en el resto.

La Lista se puede ordenar por título, emisión, próximo episodio, actualizado, nota o descargados
(primero los que tienen el siguiente episodio en el servidor).

Al terminar un anime que aún no tiene nota (con mpv, con `+` o pasándolo a Completado), se abre
una ventana para ponérsela; `Esc` o `Intro` sin escribir nada la cierran sin nota. Se desactiva
en Opciones → «Pedir nota al terminar un anime» (`nota_al_terminar = false` en `[interfaz]`).

Los cambios se agrupan y se envían a AniList al cabo de ~1 s. Si no responde, se ve la lista de la
última vez y se vuelve a intentar solo, cada vez con más calma; abajo a la derecha dice qué pasa y
cuántos cambios quedan sin guardar. Los que falten al salir, aunque sea cerrando la ventana, se
guardan en `~/.cache/aw/pendientes.json` y se envían la próxima vez.

La lista se vuelve a leer sola cada 10 minutos, y al volver a aw después de un rato, por si ha cambiado
en otro sitio: la web de aw, otro equipo o la página de AniList.

### Biblioteca

Los archivos del servidor, en dos pestañas: **Sin identificar** (si queda alguno, es la que se ve al
entrar) y **Todos**. Se busca también por la ruta y por el título detectado, y se ordenan por nombre
o por fecha. `p` reproduce el archivo elegido, aunque aún no se sepa de qué anime es. `Intro` abre el
diálogo para vincularlo:

1. Escribe para buscar: salen primero los anime de tu lista (★) y luego los de AniList.
   La última opción, «Ignorar», sirve para openings, extras, etc. A la derecha hay una vista
   previa del anime seleccionado (portada, títulos, temporada, estudio, sinopsis).
   `Ctrl+A` lo abre en AniList y `Ctrl+P` abre el archivo en el reproductor para ver qué es
   (sin marcar nada como visto).
2. Elige a qué se aplica: **todos los archivos con ese título** (también los episodios que se
   descarguen después), **toda la carpeta** con sus subcarpetas (si está en alguna, no suelto en la
   biblioteca) o **solo ese archivo**. Se ve a cuántos afecta, y los que ya estén vinculados a otro
   anime no se tocan. Si la serie sigue numerando desde la temporada anterior (p. ej. `S2 - 25`),
   escribe el episodio real (1): el desfase se aplica a los que van detrás, y los de antes se quedan
   como estaban.

Eso último casi nunca hace falta: con lo que dice AniList de cuántos episodios tiene cada temporada,
`Serie - 25` pasa solo a ser el 1 de la segunda, y en la carpeta de un lote con varias temporadas cada
episodio se asigna a la suya. Los episodios que el anime no tiene salen en amarillo: el archivo será
de otro.

Openings, endings y especiales (`S00E02`, `Serie - 12.5`) salen como «extra»: no son episodios de la
serie, así que verlos no cambia tu progreso. Un especial que tenga su propia entrada en AniList se
puede vincular a ella con `Intro`. Las películas, y lo que tenga un solo episodio, cuentan como el 1
aunque el nombre no lleve número.

**Borrar episodios del servidor**: `espacio` marca archivos, `*` marca todos los que se ven
(combínalo con `/`), y `d` o `Supr` borra los marcados (o el elegido, si no hay ninguno). Desde
cualquier sección, `x` borra los episodios ya vistos de un anime y `X` el **anime entero**, con los
extras ignorados de sus carpetas si no hay nada de otro, para que las carpetas desaparezcan. Siempre
pide confirmación (con cuántos archivos y GB) y borra también los subtítulos externos y las carpetas
que queden vacías, y quita de qBittorrent los torrents que se queden sin vídeos. El usuario del servicio necesita permiso de escritura en esas carpetas.

**Organizar en carpetas** (`O`): deja una carpeta por anime (`<título>/`, con el mismo nombre
que usan las descargas, o dentro de `[qbittorrent] carpeta` si la tienes). Primero enseña qué
movería y a dónde, y no toca nada hasta que confirmas con `s`. Cada archivo sigue identificado
igual (anime, episodio, desfase, paso a la secuela, ignorado) y se mueve con sus subtítulos
externos; las carpetas que quedan vacías se borran. No se mueve lo que no está identificado, lo
que aún se descarga ni lo que chocaría con un archivo del mismo nombre. Los extras ignorados se
van con su anime si su carpeta no tiene nada de otro. Los torrents ya terminados de esos
archivos se quitan de la lista de qBittorrent (sin borrar nada), porque si no se quedarían como
«archivos no encontrados»; si qBittorrent no contesta, no se mueve nada. El usuario del servicio necesita permiso de escritura en la biblioteca.

### Torrents

Búsqueda en nekoBT y nyaa.si, y descarga con el qBittorrent del servidor. La columna **Web** dice
de cuál sale cada torrent. Sin clave de nekoBT se busca solo en nyaa (ver [nekoBT](#nekobt)).

- Desde cualquier otra sección o la **ficha**, `b` busca el anime elegido (por su título en romaji)
  y resalta el **siguiente episodio** que te toca (el 1 si no está en tu lista).
- Al abrir la sección se ve **lo último publicado** (también buscando con el texto vacío).
- Los torrents de los anime que **estás viendo** llevan `★` (verde si es un episodio que aún no
  has visto) y salen **siempre primero**; después los de tus **grupos preferidos**, en su orden y
  con el grupo resaltado. Dentro de cada bloque, el orden elegido con `o`.
- Un `✓` delante del título: ya está en qBittorrent o tienes ese episodio en el servidor.
- Al buscar un anime salen también los torrents de sus otras temporadas. El que se llama como otro
  de tu lista se guarda en ese, no en el que buscabas; y si dice una temporada que no cuadra, se
  avisa antes de bajarlo.
- `P` abre tus **grupos preferidos**: `a` añade (propone el grupo del torrent seleccionado),
  `d` quita, `Mayús+↑/↓` cambia el orden y `Esc` guarda en `[descargas]` de la config, sin
  tocar el resto del archivo.
- `f` abre los **filtros de nekoBT**: idioma del audio, de los subtítulos oficiales y de los de
  fansub, tipo de vídeo (Blu-ray, WEB-DL…), códec, nivel de los subtítulos, temporadas enteras,
  subtítulos incrustados, traducción automática o propia y torrents reemplazados por otro. nyaa no
  los tiene: con alguno puesto se busca solo en nekoBT. Duran hasta que cierras `aw`.
- La primera fila de ese panel, «Buscar en», deja la búsqueda **solo en nekoBT** aunque no haya
  filtros. Se recuerda y también está en Opciones (F6). Las descargas automáticas miran siempre en
  las dos, sin filtros.
- `/` empieza una búsqueda nueva, sin anime asociado, y `e` corrige la que hay sin perderlo.
- La columna **Subs** indica si hay subtítulos en español:
  - `✔ CAST` castellano **confirmado** leyendo la página del torrent (p. ej. Erai-raws lista
    «Spanish (CR_Spanish)» y «Spanish (CR_Spanish(Latin_America))»), `CAST?` solo por el título;
  - `MULTI?` probable (multi-sub sin confirmar), `?` no se sabe, `LAT` solo latino, `✗` sin español.
  Si en Opciones (F6) exiges **inglés**, la columna lo dice de los subtítulos en inglés: `✔ ENG`
  confirmado, `ENG?` por el título o la categoría de nyaa, `✗` sin inglés. «Subtítulos
  exigidos» puede ser castellano (lo de siempre), cualquier español, inglés o ninguno.
  Los 8 primeros resultados y el que selecciones se comprueban solos, y al pulsar `Intro` se
  comprueba antes de confirmar. El resultado solo cambia la etiqueta: los torrents no se mueven
  de sitio mientras se comprueban.
- `c` vuelve a leer la página y, si no confirma castellano, mira la **cabecera del vídeo** (ver
  más abajo); puede tardar unos minutos.
- `o` elige el orden: **fecha** (lo más nuevo primero, por defecto), **recomendado** (el episodio
  buscado, después castellano, después tus grupos y resolución preferidos de `[descargas]` en la
  config y por último semillas), **semillas** o **tamaño** (más pequeño primero).
- `Intro` descarga: se guarda en `biblioteca/<título del anime>` y esa carpeta queda vinculada al
  anime, así que los episodios se reconocen al llegar. Abajo se ven las descargas en curso; al
  acabar una, su episodio aparece en la Lista en unos segundos, estés en la sección que estés.
  Lo que qBittorrent aún está descargando no cuenta como disponible (no hace falta `.!qB`).
- `i` abre la **ficha del anime** del torrent seleccionado (portada, sinopsis, títulos,
  relacionados…), igual que en la Lista: si está en tu lista la reconoce por el título y, si no,
  lo busca en AniList. `Esc` vuelve a los resultados; desde la ficha funcionan `b`, `p`, `+/-`, etc.
- `a` abre la página del torrent en su web.

```toml
# ~/.config/aw/config.toml
[descargas]
grupos_preferidos = ["Erai-raws"]
resolucion = "1080p"
# solo_nekobt = true        # Torrents busca solo en nekoBT (también se cambia con `f`)
```

El servidor necesita acceso a la web de qBittorrent: ver `[qbittorrent]` en
`despliegue/config.ejemplo.toml`.

### nekoBT

[nekoBT](https://nekobt.to) tiene menos torrents que nyaa, pero cada uno dice sus idiomas de
subtítulos (con el español de España aparte del latinoamericano) y de qué anime de AniList es.
Por eso, si hay clave, es la **fuente principal** y nyaa la completa:

- Se busca en las dos a la vez, salvo que se elija solo nekoBT o se ponga alguno de sus filtros
  (`f` en Torrents). Un torrent que está en las dos sale una vez, con los datos de nekoBT si
  confirman castellano; si no, con los de nyaa, para poder leer su página.
- Desde la Lista o la ficha (`b`), en nekoBT se busca **por el anime** y no por el texto: salen
  también los que llevan el título en inglés. Si cambias la búsqueda, se busca lo que escribas.
- Las descargas automáticas usan el torrent de nekoBT si confirma los subtítulos, sin tener que
  leer páginas ni la cabecera del vídeo; si no, siguen con nyaa en la misma revisión.
- Los idiomas los pone quien sube el torrent y a veces faltan: que nekoBT no liste castellano en
  un «MultiSub» no se da por bueno. Tras descargar se comprueba igual con `ffprobe`.
- Si nekoBT falla, pide esperar o rechaza la clave, se sigue solo con nyaa. `aw diagnostico` dice
  cómo va.

Sus normas exigen una clave para usarlo desde un programa. Con tu cuenta, en los
[ajustes](https://nekobt.to/users/@me/edit), «API Keys» → *Generate*, y en la configuración del
servidor (en el PC, `[local.nekobt]`):

```toml
[nekobt]
clave = "…"
```

La clave da acceso a tu cuenta: trátala como una contraseña. Solo se envía a nekobt.to, y los
`.torrent` que se bajan son los públicos, sin nada tuyo dentro.

### Protección contra torrents maliciosos

El servidor baja el `.torrent` y lo revisa **antes** de dárselo a qBittorrent, tanto si descargas a
mano como en las descargas automáticas y al comprobar la cabecera:

- **Se rechaza entero** si lleva un programa, script, instalador o acceso directo (`.exe`, `.scr`,
  `.lnk`, `.bat`, `.sh`… también `Episodio.mkv.exe`), un nombre con caracteres invisibles que lo
  disfrazan, una ruta que se sale de su carpeta (`../`), un enlace simbólico, ningún vídeo, solo
  vídeos demasiado pequeños (menos de 5 MiB) o si no cabe en el disco.
- De los demás **solo se descargan** los vídeos (`mkv`, `mp4`, `avi`, `webm`, `m4v`, `mov`) desde
  ese tamaño y los subtítulos y pistas sueltas; imágenes, textos, fuentes o comprimidos no se bajan.
  Los discos (`BDMV`, `ISO`) se rechazan: no llevan vídeos que aw reconozca.
- Solo se admiten torrents de nyaa.si y nekobt.to; los enlaces magnet no, porque no se sabe qué llevan hasta
  que empiezan a bajar.
- En las descargas automáticas, si un torrent se rechaza se prueba con el siguiente del episodio;
  si no queda ninguno, el panel dice por qué.
- Un archivo que se llama como un vídeo pero por dentro es un programa, un comprimido o una lista
  de reproducción **no entra en la biblioteca** (se avisa en el registro; no se borra).

Sin la interfaz web de qBittorrent no se puede elegir qué archivos bajar: textos, imágenes y
fuentes se bajan con el vídeo, y con cualquier otra cosa el torrent se rechaza.

Esto no es un antivirus: un vídeo manipulado para atacar al reproductor pasaría. Ten mpv/VLC y
ffmpeg al día. Se ajusta en la configuración del servidor (en el PC, `[local.seguridad]`):

```toml
[seguridad]
minimo_video_mb = 5       # 0 = sin mínimo
solo_confiables = false   # true: automáticas solo de usuarios «trusted» de nyaa (nekoBT no lo dice)
```

### Comprobación de subtítulos antes de descargar (cabecera del vídeo)

Hay grupos que no dicen en la página de nyaa qué subtítulos llevan. Para salir de dudas, el
servidor añade el torrent a qBittorrent **en pausa**, en la categoría `aw-comprobar` y en la
carpeta oculta `.aw-comprobar/` (el escáner no entra), deja solo el primer `.mkv`, lo baja en
orden y, en cuanto tiene el principio (normalmente 1 MiB; hasta 64 MiB si el archivo lleva
fuentes delante), lee sus pistas con `ffprobe`. Después **quita el torrent y lo bajado**. Los
`.ass`/`.srt` sueltos del torrent junto al vídeo también cuentan.

- Lo usan las descargas automáticas cuando la página no confirma castellano (hasta 2 torrents
  por anime en cada revisión) y `c` en Torrents.
- El resultado se guarda por infohash; si no se pudo (p. ej. sin semillas: se rinde a los
  4 minutos), se reintenta pasadas 6 horas o con `c`.
- Una comprobación cada vez. El torrent de prueba no sale en la lista de descargas.
- Necesita la interfaz web de qBittorrent y ffmpeg en el servidor.

### Comprobación de subtítulos tras descargar

Cuando llega un episodio, el servidor lee sus pistas de subtítulos reales con `ffprobe` (y los
`.ass`/`.srt` sueltos con el mismo nombre). En la Biblioteca, la columna **Subs** muestra el
resultado con las mismas etiquetas que en Torrents y el detalle lista las pistas; si un episodio
recién descargado llega sin castellano (o solo con latino), `aw` avisa. Una pista «Spanish»
genérica junto a una «Spanish (Latin America)» cuenta como castellano, que es lo que usan
Crunchyroll y Erai-raws.

Necesita ffmpeg en el servidor: `sudo apt install ffmpeg` (sin él, todo lo demás funciona y la
Biblioteca lo indica).

### Descargas automáticas

Para no tener que buscar cada episodio nuevo: busca el anime desde la Lista (`b`), elige un
torrent del grupo que quieras (mejor uno con `✔ CAST`) y pulsa `s`. Desde entonces el servidor
busca cada 15 minutos (en nekoBT y nyaa) y descarga cada episodio nuevo de **ese grupo, esa resolución y esa temporada**, pero
**solo si se confirman subtítulos en castellano** en nekoBT o en la página del torrent o, si no
dicen nada, en la cabecera del vídeo (ver arriba); si sale sin castellano (o solo latino), no lo
descarga y lo indica. Funciona aunque tu PC esté apagado.

- Empieza en el episodio del torrent elegido (el del 01 baja la serie entera; un lote, desde el
  siguiente a su último episodio), aunque ya lo hayas visto. Lo que ya está en el servidor o en qBittorrent no
  se repite, y un episodio descargado automáticamente no se vuelve a descargar aunque lo borres.
- Abajo, en Torrents, el panel «Descargas automáticas» muestra lo que se sigue, lo bajado y qué
  pasó en la última revisión. En la Lista y en la ficha aparece «descarga automática: grupo».
- `s` otra vez sobre el mismo anime: `Intro` cambia de grupo/resolución, `d` la quita.
- `S` abre la ventana para gestionarlas todas: `p` pausa o reanuda, `e` cambia desde qué episodio
  se baja, `b` busca sus torrents (para cambiar de grupo con `s`), `Intro` abre la ficha, `r` las
  revisa ya sin esperar a los 15 minutos y `d` dos veces la quita.
- **Se quitan solas** cuando la serie ha acabado en AniList y están bajados todos los episodios
  (los que bajó el servidor cuentan aunque ya los hayas borrado), o cuando la pasas a Completado o
  Abandonado (esto necesita que el servidor tenga tu sesión de AniList). Si ya la tenías
  completada al activarla, eso no la quita. Se avisa, y en `S` se ven las del último mes. No se
  borra ningún archivo.
- Como máximo 6 episodios por anime en cada revisión.

### Buscar

Explora AniList. Al entrar se ve lo que está en tendencia; `/` busca por nombre mientras escribes,
y al llegar al final de la tabla se cargan más resultados. Los filtros son los mismos que en la
Lista, más uno para ocultar lo que ya tienes en ella; el orden puede ser relevancia, tendencia,
popularidad, nota media o más recientes. `e` añade el anime a tu lista (o cambia su estado).

### Calendario

Lo que se emite cada semana (de lunes a domingo) de lo que estás viendo y de lo pendiente que
esté en emisión, por día y con tu hora local: «hoy · miércoles 3 · 17:30 · Frieren · 8».
En **verde** lo que ya está en el servidor, en **amarillo** lo emitido sin descargar y en gris
lo que ya has visto. `←/→` cambian de semana y `t` (o `Esc`) vuelve a la actual.

### Opciones

Lo que se suele cambiar de `config.toml`: idioma y títulos, con qué se abre aw, cuándo cuenta un
episodio como visto, reproductor, subtítulos exigidos, resolución y grupos preferidos… `←/→` cambian
el valor, que se aplica y se guarda al momento, `d` vuelve al de fábrica y debajo se explica cada
una. En «Teclas», `Intro` añade una tecla a la acción elegida, `x` quita las que tiene y `d` vuelve a
las de fábrica.

### Al escribir

En cualquier campo, `←/→` mueven el cursor (`Ctrl+←/→` por palabras), `Inicio`/`Fin` van a los
extremos, `Ctrl+W` borra la palabra anterior y `Ctrl+U`, todo lo de delante. Si el campo ya tenía algo,
sale seleccionado: escribir lo sustituye.

## Acceso desde fuera de casa (WireGuard)

Con WireGuard, el PC (o el portátil) se conecta a la red de casa como si estuviera en ella, y
`aw` sigue usando el mismo servidor. Así no hay que abrir el puerto 8081 a Internet: solo el de
WireGuard (UDP), y sin la clave privada nadie puede ni ver que hay un servidor.

**1. En el servidor** (Ubuntu):

```sh
sudo apt install wireguard
wg genkey | sudo tee /etc/wireguard/servidor.key | wg pubkey | sudo tee /etc/wireguard/servidor.pub
sudo chmod 600 /etc/wireguard/servidor.key
```

`/etc/wireguard/wg0.conf` (pon la clave privada del servidor y la **pública** del PC, del paso 2):

```ini
[Interface]
Address = 10.8.0.1/24
ListenPort = 51820
PrivateKey = <contenido de /etc/wireguard/servidor.key>

[Peer]
# PC
PublicKey = <clave pública del PC>
AllowedIPs = 10.8.0.2/32
```

```sh
sudo chmod 600 /etc/wireguard/wg0.conf
sudo systemctl enable --now wg-quick@wg0
sudo ufw allow 51820/udp     # solo si usas ufw
```

**2. En el PC** (CachyOS: `sudo pacman -S wireguard-tools`):

```sh
wg genkey | tee pc.key | wg pubkey > pc.pub
```

`/etc/wireguard/casa.conf`:

```ini
[Interface]
Address = 10.8.0.2/24
PrivateKey = <contenido de pc.key>

[Peer]
PublicKey = <contenido de servidor.pub>
Endpoint = <tu IP pública o dominio>:51820
AllowedIPs = 10.8.0.0/24          # solo el tráfico hacia el servidor va por el túnel
PersistentKeepalive = 25
```

**3. En el router**: redirige el puerto **UDP 51820** a la IP del servidor en tu red (p. ej. `192.168.1.10`). Si tu IP pública cambia,
usa un DNS dinámico (DuckDNS, el del propio router…) en `Endpoint`.

**4. Conectarse**: `sudo wg-quick up casa` (y `down` para desconectar). Comprueba con
`ping 10.8.0.1`. En `~/.config/aw/config.toml` usa `url = "http://10.8.0.1:8081"`; funciona
también dentro de casa con el túnel activo, así que no hace falta cambiarla. El servidor ya escucha
en todas las interfaces (`escuchar = "0.0.0.0:8081"`).

Para el móvil, la app oficial de WireGuard puede leer la configuración de un QR
(`qrencode -t ansiutf8 < movil.conf`), con otra IP (`10.8.0.3`) y otro `[Peer]` en el servidor.

## Archivos

- `~/.config/aw/config.toml`: configuración (permisos 600: contiene el token del servidor).
- `~/.config/aw/sesion.json`: token de AniList (permisos 600).
- `~/.cache/aw/`: caché de la lista, portadas y cambios pendientes.
- Servidor: `/etc/aw-servidor/config.toml` y `/var/lib/aw-servidor/aw.db`.
- Modo local: `~/.local/share/aw/biblioteca.db` y `~/.local/share/aw/servidor.log` (el anterior, en
  `servidor.log.1`).

## Desarrollo

- `crates/aw`: el programa, un solo binario: interfaz de terminal (Ratatui), órdenes de línea de
  comandos y el servidor (`aw servidor`).
- `crates/aw-servidor`: el servidor como biblioteca: biblioteca de vídeos, emparejamiento con
  AniList y streaming. `aw` lo lleva dentro, tanto en el modo local como en el servidor aparte.
- `crates/aw-comun`: código compartido (cliente de AniList, análisis de nombres, tipos de la API).
- `despliegue/`: unidad de systemd, configuración de ejemplo y script de instalación.

`cargo test --workspace` y `cargo clippy --workspace --all-targets` deben quedar limpios (lo
comprueba la CI en Linux, macOS y Windows). Para publicar binarios, sube una etiqueta:
`git tag v0.2.0 && git push origin v0.2.0`.
