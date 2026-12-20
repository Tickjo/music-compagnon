# Bot Discord global de Music Compagnon. Construire depuis la RACINE du dépôt :
#   docker build -f bot/Dockerfile -t mc-bot .
FROM rust:1-slim AS build
RUN apt-get update && apt-get install -y --no-install-recommends build-essential cmake pkg-config perl && rm -rf /var/lib/apt/lists/*
WORKDIR /src
COPY . .
RUN cargo build --release -p mc-bot --features discord --locked

FROM debian:stable-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates && rm -rf /var/lib/apt/lists/* \
 && useradd --system --no-create-home --shell /usr/sbin/nologin bot
COPY --from=build /src/target/release/mc-bot /usr/local/bin/mc-bot
USER bot
# Le jeton du bot (DISCORD_BOT_TOKEN) est fourni par l'hébergeur comme SECRET : il n'est jamais dans l'image ni dans le dépôt.
# TLS (wss://) est assuré par l'hébergeur ou un reverse proxy devant ce conteneur.
ENV PORT=8788 BOT_TRUST_PROXY=1
EXPOSE 8788
HEALTHCHECK --interval=30s --timeout=3s CMD ["/bin/sh", "-c", "exec 3<>/dev/tcp/127.0.0.1/${PORT} && printf 'GET /health HTTP/1.1\\r\\nHost: x\\r\\n\\r\\n' >&3 && head -c 12 <&3 | grep -q '200'"]
CMD ["mc-bot"]
