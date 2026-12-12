# Build environment for Parrot on Linux: the same Ubuntu release as CI, with
# the Tauri system libraries, Rust and Bun. The source isn't copied in: the
# repository is mounted at /work when the container runs (see dev.sh).
FROM ubuntu:24.04

ARG DEBIAN_FRONTEND=noninteractive
RUN apt-get update && apt-get install -y --no-install-recommends \
      build-essential ca-certificates curl file git pkg-config unzip xdg-utils \
      libasound2-dev libssl-dev libgtk-3-dev libwebkit2gtk-4.1-dev \
      libayatana-appindicator3-dev librsvg2-dev \
      libgtk-layer-shell0 libgtk-layer-shell-dev patchelf \
      espeak-ng libespeak-ng1 \
    && rm -rf /var/lib/apt/lists/*

# Run as the host user's uid/gid, so files written to the mounted repository
# belong to them.
ARG UID=1000
ARG GID=1000
# Reuses the group if the image already has the GID (20 on macOS hosts is
# "dialout" here), and allows a UID that is already taken.
RUN userdel -r ubuntu 2>/dev/null || true \
    && (getent group "$GID" >/dev/null || groupadd -g "$GID" dev) \
    && useradd -m -o -u "$UID" -g "$GID" -s /bin/bash dev
USER dev
ENV PATH=/home/dev/.cargo/bin:/home/dev/.bun/bin:$PATH

# The versions the repository pins (rust-toolchain.toml, package.json).
ARG RUST_TOOLCHAIN
ARG BUN_VERSION
RUN curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs \
      | sh -s -- -y --profile minimal --default-toolchain "$RUST_TOOLCHAIN" \
          --component clippy --component rustfmt \
    && curl -fsSL https://bun.sh/install | bash -s "bun-v$BUN_VERSION" \
    && mkdir -p /home/dev/.cargo/registry /home/dev/.cargo/git

WORKDIR /work
