# Build context = repository root:   docker build -f server/Dockerfile .
FROM rust:1.89-slim-bookworm AS build
WORKDIR /app
# 1) compile dependencies first so rebuilds after a code change are fast
COPY server/Cargo.toml server/Cargo.lock ./
RUN mkdir src && echo "fn main() {}" > src/main.rs && cargo build --release && rm -rf src target/release/deps/blockland_server*
# 2) the real code
COPY server/src ./src
COPY server/data ./data
RUN cargo build --release

FROM debian:bookworm-slim
RUN useradd -m -u 10001 game
COPY --from=build /app/target/release/blockland-server /usr/local/bin/blockland-server
# the website is served by the same process (one free Render service = game server + site)
COPY web /app/web
ENV WEB_DIR=/app/web PORT=10000
USER game
EXPOSE 10000
CMD ["blockland-server"]
