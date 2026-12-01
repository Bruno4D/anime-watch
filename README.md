# aw

Sincroniza tu anime con AniList desde la terminal (y, en próximas fases, descarga de nyaa.si al servidor).

## Estructura

- `crates/aw`: interfaz de terminal (Ratatui) y órdenes de línea de comandos.
- `crates/aw-comun`: código compartido (cliente de AniList, …).
- `crates/aw-servidor`: servicio para el servidor (fase 2).

## Primeros pasos

```sh
cargo install --path crates/aw   # o: cargo run -p aw -- <orden>
aw login                         # la primera vez pide crear un cliente de API en AniList
aw                               # abre la interfaz
```

Para `aw login`, crea un cliente en <https://anilist.co/settings/developer> con
**Redirect URL** `https://anilist.co/api/v2/oauth/pin`.

## Órdenes

| Orden | Qué hace |
|---|---|
| `aw` | Interfaz completa |
| `aw login` / `aw logout` | Iniciar / cerrar sesión |
| `aw lista [-e pendiente]` | Lista por terminal (por defecto «viendo») |
| `aw progreso frieren +1` | Cambia el progreso (`+N`, `-N` o número exacto) |

## Interfaz

Barra superior con secciones: **Lista** y **Torrents** (fase 3). `Tab` o `F1`/`F2` para cambiar.

En **Lista**, las pestañas Viendo (incluye lo que estás reviendo, marcado con ↻) · Pendiente ·
En pausa · Completado · Abandonado. Color del título:

- **verde**: el siguiente episodio ya está descargado (a partir de la fase 2)
- **amarillo**: hay episodios emitidos sin ver
- **magenta**: lo estás reviendo

A la izquierda del título, un círculo indica la emisión: verde en emisión · azul finalizado ·
naranja por estrenar · rojo cancelado.
Un `*` amarillo indica un cambio aún no enviado a AniList.

`Intro` abre la **ficha** del anime: portada, sinopsis, géneros, títulos alternativos,
etiquetas, estudio, fechas y relacionados (navegables con `←/→` + `Intro`; `Esc` vuelve).
La portada se ve como imagen real en terminales con protocolo gráfico (kitty, WezTerm,
Ghostty, foot, Konsole…) y con bloques de colores en el resto (p. ej. Alacritty).

Teclas: `←/→` listas · `↑/↓` moverse · `+`/`-` episodio · `e` estado · `s` nota ·
`/` filtrar · `o` elegir orden (título, emisión, próximo episodio, actualizado, nota) · `a` abrir en AniList · `r` recargar · `?` ayuda · `q` salir

Los cambios se agrupan y se envían a AniList al cabo de ~1 s. Si no hay conexión se
reintentan, y al salir se guardan en `~/.cache/aw/pendientes.json` para enviarlos la
próxima vez.

## Archivos

- `~/.config/aw/config.toml`: configuración.
- `~/.config/aw/sesion.json`: token de AniList (permisos 600).
- `~/.cache/aw/`: caché de la lista y cambios pendientes.
