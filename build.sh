#!/bin/sh
# Build openstick-dash for the stick (linux/arm64, Debian 13).
#
#   ./build.sh            frontend + release binary  -> target/aarch64/openstick-dash
#   ./build.sh backend    binary only (reuses the last frontend build)
#   ./build.sh deploy [user@host]   build, then install on the stick (deploy/install.sh)
#   ./build.sh package    build, then make the release tarball in dist/
#
# Needs Docker (the binary is built natively in an arm64 Debian 13 container) and Node.
set -eu
cd "$(dirname "$0")"
WHAT=${1:-all}
HOST=${2:-user@192.168.68.62}

if [ "$WHAT" = all ] || [ "$WHAT" = deploy ] || [ "$WHAT" = package ]; then
    echo "== frontend"
    (cd web && { [ -d node_modules ] || npm install --no-audit --no-fund; } && npm run build)
fi

echo "== backend (docker, linux/arm64)"
docker image inspect openstick-dash-build >/dev/null 2>&1 ||
    docker build --platform linux/arm64 -t openstick-dash-build build/
docker run --rm --platform linux/arm64 \
    -v "$PWD":/src \
    -v openstick-dash-cargo:/usr/local/cargo/registry \
    -v openstick-dash-target:/src/target-docker \
    -e CARGO_TARGET_DIR=/src/target-docker \
    openstick-dash-build \
    sh -c 'cargo build --release && mkdir -p target/aarch64 && cp target-docker/release/openstick-dash target/aarch64/'
ls -l target/aarch64/openstick-dash

if [ "$WHAT" = deploy ]; then
    echo "== deploy to $HOST"
    sh deploy/install.sh "$HOST"
fi

if [ "$WHAT" = package ]; then
    VER=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
    NAME=openstick-dash-$VER-arm64
    rm -rf "dist/$NAME" && mkdir -p "dist/$NAME"
    cp target/aarch64/openstick-dash deploy/install-local.sh deploy/openstick-dash.service \
        deploy/openstick-dash-storage.service deploy/openstick-dash.default deploy/openstick-dash.pam \
        deploy/50-openstick-dash.rules deploy/90-openstick-dash-storage.rules "dist/$NAME/"
    COPYFILE_DISABLE=1 tar --no-mac-metadata --no-xattrs -C dist -czf "dist/$NAME.tar.gz" "$NAME"
    (cd dist && shasum -a 256 "$NAME.tar.gz" > "$NAME.tar.gz.sha256")
    ls -l "dist/$NAME.tar.gz"
fi
