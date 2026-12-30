# aw-servidor con Docker

Para tener el servidor en un NAS o en cualquier máquina con Docker, junto a qBittorrent.

1. Copia esta carpeta donde quieras tenerla y haz tu configuración a partir del ejemplo:
   `cp config.ejemplo.toml config.toml` (ni `config.toml` ni las carpetas de datos se suben a
   git ni entran en la imagen). En `compose.yaml`, cambia las dos `/ruta/a/tu/anime` por la
   carpeta de tu anime. Pon en `user:`, `PUID` y `PGID` el usuario dueño de esa carpeta
   (`id -u`, `id -g`). Si la copias fuera del repositorio, cambia `build: ../..` por la ruta al
   repositorio. Crea la carpeta de datos antes de arrancar (`mkdir datos`), para que sea de tu
   usuario y no de root.
2. Genera el token y ponlo en `config.toml`:

   ```sh
   docker compose build
   docker compose run --rm aw servidor token
   ```

3. Arranca qBittorrent y entra en su web (`http://IP:8080`). La imagen de linuxserver escribe
   una contraseña temporal en `docker compose logs qbittorrent`; cámbiala en Herramientas →
   Opciones → WebUI y ponla en `config.toml` (`usuario` y `"contraseña"`).
4. `docker compose up -d`. Los registros, con `docker compose logs -f aw`.
5. En tu PC: `aw vincular` y la URL `http://IP:8081`; o `aw configurar`. La web está en la
   misma URL.

Para actualizar: `git pull`, `docker compose build` y `docker compose up -d`. La base de datos
queda en `./datos`.

Notas:

- La biblioteca debe estar en la **misma ruta** (`/anime`) en los dos contenedores: aw le dice
  a qBittorrent dónde guardar cada serie y reconoce lo que aún está bajando por su ruta.
- No abras el puerto 8081 en el router; para entrar desde fuera, usa una VPN (WireGuard,
  Tailscale…). El servidor va por HTTP sin cifrar.
- Si tu qBittorrent ya existe fuera de Docker, quita su servicio del compose y pon su URL en
  `config.toml` (con `network_mode: host` en `aw` si está en la misma máquina, y la carpeta
  de descargas montada en la ruta que usa ese qBittorrent).
