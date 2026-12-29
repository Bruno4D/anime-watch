# Servidor de aw en un contenedor (NAS, servidor casero…). Ver despliegue/docker/LEEME.md.
#   docker build -t aw .

FROM rust:1-bookworm AS compilar
WORKDIR /src
COPY . .
RUN cargo build --release --locked -p aw

FROM debian:bookworm-slim
# ffprobe (de ffmpeg) para comprobar los subtítulos de lo descargado; certificados para AniList y nyaa.
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates ffmpeg \
    && rm -rf /var/lib/apt/lists/*
COPY --from=compilar /src/target/release/aw /usr/local/bin/aw
# Sin root. Con `user:` en el compose se puede cambiar al usuario dueño de la biblioteca.
RUN useradd --system --uid 1000 --user-group --home-dir /data aw \
    && mkdir -p /config /data \
    && chown aw:aw /data
USER aw
VOLUME ["/data"]
EXPOSE 8081
ENTRYPOINT ["aw"]
CMD ["servidor", "--config", "/config/config.toml"]
