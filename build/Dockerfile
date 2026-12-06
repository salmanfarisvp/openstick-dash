# Build image for openstick-dash: native linux/arm64 on Apple Silicon, Debian 13 (same glibc as the stick).
FROM rust:1-slim-trixie
RUN apt-get update && apt-get install -y --no-install-recommends \
        libpam0g-dev pkg-config clang libclang-dev \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /src
