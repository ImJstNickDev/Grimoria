FROM node:24.20.0-bookworm-slim AS web
WORKDIR /build

COPY package.json package-lock.json ./
COPY apps/web/package.json apps/web/package.json
COPY packages/protocol/package.json packages/protocol/package.json
RUN npm ci

COPY contracts/compendium contracts/compendium
COPY apps/web apps/web
COPY packages/protocol packages/protocol
RUN npm run build --workspace @grimoria/web

FROM rust:1.98.0-bookworm AS server
WORKDIR /build

COPY Cargo.toml Cargo.lock rust-toolchain.toml ./
COPY crates crates
COPY contracts contracts

ARG VERSION=0.0.0-dev
ARG REVISION=dev
RUN GRIMORIA_VERSION="$VERSION" GRIMORIA_REVISION="$REVISION" \
    cargo build --release --locked --package grimoria-server --package grimoria-compendium --bins

FROM debian:bookworm-slim

ARG SOURCE=https://github.com/ImJstNickDev/Grimoria
ARG VERSION=0.0.0-dev
ARG REVISION=dev
LABEL org.opencontainers.image.title="Grimoria" \
      org.opencontainers.image.source="$SOURCE" \
      org.opencontainers.image.version="$VERSION" \
      org.opencontainers.image.revision="$REVISION"

RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl ffmpeg \
    && rm -rf /var/lib/apt/lists/* \
    && install -d -m 0700 -o 65532 -g 65532 /var/lib/grimoria/media

COPY --from=server /build/target/release/grimoria-server /usr/local/bin/grimoria-server
COPY --from=server /build/target/release/grimoria-compendium /usr/local/bin/grimoria-compendium
COPY --from=web /build/apps/web/dist /opt/grimoria/web

ENV GRIMORIA_BIND=0.0.0.0:8080 \
    GRIMORIA_WEB_DIR=/opt/grimoria/web \
    GRIMORIA_MEDIA_DIR=/var/lib/grimoria/media
VOLUME /var/lib/grimoria/media
EXPOSE 8080
USER 65532:65532

ENTRYPOINT ["grimoria-server"]
CMD ["serve"]
