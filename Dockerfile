FROM rust:1.100-slim-trixie AS build
WORKDIR /app
COPY Cargo.toml Cargo.lock ./
COPY migrations ./migrations
COPY src ./src
RUN cargo build --release --locked && strip target/release/api-testing-mcp

FROM debian:trixie-slim
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates tini \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --uid 10001 --create-home app \
    && install -d -o app -g app -m 700 /data
COPY --from=build /app/target/release/api-testing-mcp /usr/local/bin/api-testing-mcp
ENV API_TESTING_MCP_DATA_DIR=/data
USER app
WORKDIR /data
VOLUME /data
LABEL org.opencontainers.image.title="api-testing-mcp" \
      org.opencontainers.image.description="MCP server that discovers, tests and analyzes backend APIs"
ENTRYPOINT ["/usr/bin/tini", "--", "api-testing-mcp"]
