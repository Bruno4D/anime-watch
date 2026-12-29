#!/usr/bin/env bash
# Compila aw para Ubuntu (glibc 2.35+) y lo instala en el servidor por SSH como servicio
# (`aw servidor --config /etc/aw-servidor/config.toml`).
#
#   despliegue/instalar.sh [usuario@]servidor [usuario-del-servicio]
#
# Requisitos en este PC: zig y cargo-zigbuild (`cargo install cargo-zigbuild`).
# En el servidor: sudo. La primera vez crea /etc/aw-servidor/config.toml con un token nuevo
# y lo muestra; las siguientes solo actualiza el binario y reinicia el servicio.
set -euo pipefail

destino="${1:?uso: $0 [usuario@]servidor [usuario-del-servicio]}"
# Por defecto, el usuario con el que se conecta ssh (el de «usuario@» o el de ~/.ssh/config).
usuario_servicio="${2:-$(ssh -G "$destino" | sed -n 's/^user //p')}"
raiz="$(cd "$(dirname "$0")/.." && pwd)"
objetivo="x86_64-unknown-linux-gnu.2.35"

echo "==> Compilando aw para Ubuntu ($objetivo)…"
(cd "$raiz" && cargo zigbuild --release -p aw --target "$objetivo")
binario="$raiz/target/x86_64-unknown-linux-gnu/release/aw"

# Una sola conexión SSH compartida por todos los pasos: la contraseña de SSH (si no usas
# claves) se pide una vez en lugar de una por comando.
control="$(mktemp -d)"
ssh_opts=(-o ControlMaster=auto -o "ControlPath=$control/%C" -o ControlPersist=120)
cerrar_conexion() {
    ssh "${ssh_opts[@]}" -O exit "$destino" 2>/dev/null || true
    rm -rf "$control"
}
trap cerrar_conexion EXIT

echo "==> Conectando con $destino…"
tmp="$(ssh "${ssh_opts[@]}" "$destino" mktemp -d)"

echo "==> Copiando al servidor…"
scp -q "${ssh_opts[@]}" "$binario" "$raiz/despliegue/aw-servidor.service" "$raiz/despliegue/config.ejemplo.toml" "$destino:$tmp/"

echo "==> Instalando (pedirá la contraseña de sudo)…"
ssh -t "${ssh_opts[@]}" "$destino" "
set -e
cd '$tmp'
nueva=0
sudo install -m 755 aw /usr/local/bin/aw
# El binario aparte de antes: ahora es «aw servidor».
sudo rm -f /usr/local/bin/aw-servidor
sed 's/@USUARIO@/$usuario_servicio/' aw-servidor.service | sudo tee /etc/systemd/system/aw-servidor.service >/dev/null
if [ ! -f /etc/aw-servidor/config.toml ]; then
    nueva=1
    sudo install -d -m 755 /etc/aw-servidor
    token=\$(/usr/local/bin/aw servidor token)
    sed \"s/CAMBIAME/\$token/\" config.ejemplo.toml | sudo tee /etc/aw-servidor/config.toml >/dev/null
    sudo chown root:$usuario_servicio /etc/aw-servidor/config.toml
    sudo chmod 640 /etc/aw-servidor/config.toml
    echo
    echo '*** Configuración nueva en /etc/aw-servidor/config.toml'
    echo '*** Revisa la ruta de «biblioteca» y luego: sudo systemctl enable --now aw-servidor'
    echo \"*** Token para ~/.config/aw/config.toml del PC: \$token\"
fi
# El servicio solo puede escribir en la biblioteca (ProtectSystem=strict): darle permiso
# en la ruta que diga config.toml. El «-» evita que falle si la carpeta aún no existe.
biblioteca=\$(sudo sed -n 's/^[[:space:]]*biblioteca[[:space:]]*=[[:space:]]*\"\\([^\"]*\\)\".*\$/\\1/p' /etc/aw-servidor/config.toml | head -n1)
if [ -z \"\$biblioteca\" ]; then
    echo '*** No encuentro «biblioteca» en /etc/aw-servidor/config.toml' >&2
    exit 1
fi
sudo install -d -m 755 /etc/systemd/system/aw-servidor.service.d
printf '[Service]\nReadWritePaths=\"-%s\"\n' \"\$biblioteca\" | sudo tee /etc/systemd/system/aw-servidor.service.d/biblioteca.conf >/dev/null
sudo systemctl daemon-reload
if [ \"\$nueva\" = 1 ]; then
    echo '*** Si cambias la ruta de «biblioteca», vuelve a ejecutar este script.'
else
    sudo systemctl restart aw-servidor
    echo '*** aw-servidor actualizado y reiniciado'
fi
rm -rf '$tmp'
"
