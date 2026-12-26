# Builds the service and runs its tests on Debian 13, with Debian's own Rust.
# From the `system` folder:
#   docker build -t noctorium-tv-system-test -f tests/Dockerfile tests
#   docker run --rm -v "${PWD}:/src:ro" -v C:\nrt\tv-system:/target noctorium-tv-system-test
FROM debian:trixie
RUN apt-get update && apt-get install -y --no-install-recommends \
    cargo ca-certificates curl fdisk util-linux dosfstools e2fsprogs squashfs-tools tar tzdata \
 && rm -rf /var/lib/apt/lists/* && useradd -m noctorium
ENV CARGO_TARGET_DIR=/target CARGO_HOME=/target/cargo
WORKDIR /src
CMD ["sh", "-c", "cargo build --release --locked && cargo test --locked"]
