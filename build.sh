#!/bin/bash
# The whole build, with Docker: ./build.sh <version> <player version> <pc|pi>, into out/.
# "pi" is for a machine with an arm64 processor, or Docker with one emulated, which is slow.
# A player archive already in out/ is used; otherwise it comes from Noctorium's own release, checked.
set -euo pipefail
cd "$(dirname "$0")"
version=$1 player=$2 hardware=${3:-pc}
arch=x64
[ "$hardware" = pc ] || arch=arm64 DOCKER_DEFAULT_PLATFORM=linux/arm64
export DOCKER_DEFAULT_PLATFORM=${DOCKER_DEFAULT_PLATFORM:-linux/amd64}
name=noctorium-tv-os-$version
archive=noctorium-cli-$player-linux-$arch.tar.gz
mkdir -p out work
if [ ! -f "out/$archive" ]; then
    from=https://github.com/Noctorium/Noctorium-Installer/releases/download/v$player
    curl -fsSL -o "out/$archive" "$from/$archive"
    curl -fsSL "$from/SHA256SUMS.txt" | grep " .\?$archive\$" | (cd out && sha256sum -c -)
fi

docker build -q -t noctorium-tv-system-test -f system/tests/Dockerfile system/tests
docker run --rm --cap-add NET_ADMIN -v "$PWD/system:/src:ro" -v "$PWD/signin:/signin:ro" -v "$PWD/work/target:/target" noctorium-tv-system-test

# What an update replaces: the services and the helper.
rm -rf work/image && mkdir -p work/image/player && cp -r image/files image/pi image/setup.sh image/Dockerfile parts work/image/
chmod 755 work/image/pi/usr/local/sbin/*
install -m755 work/target/release/noctorium-tv-system work/image/parts/bin/
chmod 755 work/image/parts/bin/*
mkdir work/image/parts/signin && cp signin/signin.js work/target/release/signin.so work/image/parts/signin/
tar -C work/image --transform "s/^parts/$name/" --owner=0 --group=0 -czf "out/$name-linux-$arch.tar.gz" parts
tar -xzf "out/$archive" -C work/image/player --strip-components=1

docker build -t noctorium-tv-os --build-arg HARDWARE="$hardware" --build-arg VERSION="$version" --build-arg PLAYER="$player" work/image
docker build -q -t noctorium-tv-os-tools -f image/Dockerfile.tools image
id=$(docker create noctorium-tv-os) && docker export "$id" -o work/os.tar && docker rm "$id" > /dev/null
docker run --rm -e NAME="$name-$hardware" -e LEVEL -v "$PWD/work:/in:ro" -v "$PWD/out:/out" -v "$PWD/image/$hardware.sh:/pack.sh:ro" noctorium-tv-os-tools bash /pack.sh
