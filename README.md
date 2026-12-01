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

## Teclas de la interfaz

`←/→` listas · `↑/↓` moverse · `+`/`-` episodio · `e` estado · `s` nota · `/` filtrar ·
`o` orden · `a` abrir en AniList · `r` recargar · `?` ayuda · `q` salir

Los cambios se agrupan y se envían a AniList al cabo de ~1 s. Si no hay conexión se
reintentan, y al salir se guardan en `~/.cache/aw/pendientes.json` para enviarlos la
próxima vez.

## Archivos

- `~/.config/aw/config.toml`: configuración.
- `~/.config/aw/sesion.json`: token de AniList (permisos 600).
- `~/.cache/aw/`: caché de la lista y cambios pendientes.
