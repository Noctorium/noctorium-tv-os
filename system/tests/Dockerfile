# Builds the service, and the sign-in browser's add-on, and runs the tests on Debian 13, with Debian's own Rust.
# From the `system` folder:
#   docker build -t noctorium-tv-system-test -f tests/Dockerfile tests
#   docker run --rm --cap-add NET_ADMIN -v "${PWD}:/src:ro" -v "${PWD}/../signin:/signin:ro" -v C:\nrt\tv-system:/target noctorium-tv-system-test
FROM debian:trixie
RUN apt-get update && apt-get install -y --no-install-recommends \
    cargo ca-certificates curl fdisk util-linux dosfstools e2fsprogs squashfs-tools tar tzdata nftables pkg-config libwpewebkit-2.0-dev \
 && rm -rf /var/lib/apt/lists/* && useradd -m noctorium
ENV CARGO_TARGET_DIR=/target CARGO_HOME=/target/cargo
WORKDIR /src
CMD ["sh", "-c", "cargo build --release --locked && gcc -shared -fPIC -O2 -Wall -Werror -o /target/release/signin.so /signin/signin.c $(pkg-config --cflags --libs wpe-web-process-extension-2.0) && cargo test --locked"]
