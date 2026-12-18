# The fake ticket printer (pos-printer-mock) and the fake card terminal
# (pos-eft-mock) of the homelab test bench, one image, two binaries.
# Build from the repository root:
#   docker build -f deploy/test-mocks/Dockerfile -t pili-test-mocks:local .
# Native build on amd64 and arm64 (the toolchain pin of rust-toolchain.toml applies).
FROM rust:1.99-bookworm AS build
WORKDIR /src
COPY . .
RUN cargo build --release --locked -p pos-printer-mock -p pos-eft-mock \
    && cp target/release/pos-printer-mock target/release/pos-eft-mock /usr/local/bin/

FROM debian:bookworm-slim
RUN useradd --system --uid 10001 --no-create-home mock
COPY --from=build /usr/local/bin/pos-printer-mock /usr/local/bin/pos-eft-mock /usr/local/bin/
USER mock
