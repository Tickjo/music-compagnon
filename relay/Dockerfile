# Serveur relais « Écouter avec des amis ». Construire depuis la RACINE du dépôt :
#   docker build -f relay/Dockerfile -t mc-relay .
FROM rust:1-slim AS build
WORKDIR /src
COPY . .
RUN cargo build --release -p mc-relay --locked

FROM debian:stable-slim
RUN useradd --system --no-create-home --shell /usr/sbin/nologin relay
COPY --from=build /src/target/release/mc-relay /usr/local/bin/mc-relay
USER relay
# TLS (wss://) est assuré par l'hébergeur ou un reverse proxy devant ce conteneur : ici, WebSocket en clair derrière lui.
ENV PORT=8787 RELAY_TRUST_PROXY=1
EXPOSE 8787
HEALTHCHECK --interval=30s --timeout=3s CMD ["/bin/sh", "-c", "exec 3<>/dev/tcp/127.0.0.1/${PORT} && printf 'GET /health HTTP/1.1\\r\\nHost: x\\r\\n\\r\\n' >&3 && head -c 12 <&3 | grep -q '200'"]
CMD ["mc-relay"]
