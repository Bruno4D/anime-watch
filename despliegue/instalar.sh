#!/usr/bin/env bash
# Compila aw-servidor para Ubuntu (glibc 2.35+) y lo instala en el servidor por SSH.
#
#   despliegue/instalar.sh usuario@servidor [usuario-del-servicio]
#
# Requisitos en este PC: zig y cargo-zigbuild (`cargo install cargo-zigbuild`).
# En el servidor: sudo. La primera vez crea /etc/aw-servidor/config.toml con un token nuevo
# y lo muestra; las siguientes solo actualiza el binario y reinicia el servicio.
set -euo pipefail

destino="${1:?uso: $0 usuario@servidor [usuario-del-servicio]}"
usuario_servicio="${2:-${destino%@*}}"
raiz="$(cd "$(dirname "$0")/.." && pwd)"
objetivo="x86_64-unknown-linux-gnu.2.35"

echo "==> Compilando aw-servidor para Ubuntu ($objetivo)…"
(cd "$raiz" && cargo zigbuild --release -p aw-servidor --target "$objetivo")
binario="$raiz/target/x86_64-unknown-linux-gnu/release/aw-servidor"

echo "==> Copiando al servidor…"
tmp="$(ssh "$destino" mktemp -d)"
scp -q "$binario" "$raiz/despliegue/aw-servidor.service" "$raiz/despliegue/config.ejemplo.toml" "$destino:$tmp/"

echo "==> Instalando (pedirá la contraseña de sudo)…"
ssh -t "$destino" "
set -e
cd '$tmp'
sudo install -m 755 aw-servidor /usr/local/bin/aw-servidor
sed 's/@USUARIO@/$usuario_servicio/' aw-servidor.service | sudo tee /etc/systemd/system/aw-servidor.service >/dev/null
if [ ! -f /etc/aw-servidor/config.toml ]; then
    sudo install -d -m 755 /etc/aw-servidor
    token=\$(/usr/local/bin/aw-servidor token)
    sed \"s/CAMBIAME/\$token/\" config.ejemplo.toml | sudo tee /etc/aw-servidor/config.toml >/dev/null
    sudo chown root:$usuario_servicio /etc/aw-servidor/config.toml
    sudo chmod 640 /etc/aw-servidor/config.toml
    echo
    echo '*** Configuración nueva en /etc/aw-servidor/config.toml'
    echo '*** Revisa la ruta de «biblioteca» y luego: sudo systemctl enable --now aw-servidor'
    echo \"*** Token para ~/.config/aw/config.toml del PC: \$token\"
else
    sudo systemctl daemon-reload
    sudo systemctl restart aw-servidor
    echo '*** aw-servidor actualizado y reiniciado'
fi
rm -rf '$tmp'
"
