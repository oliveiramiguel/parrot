#!/usr/bin/env bash
# Builds and tests Parrot inside Docker, so nothing but Docker is installed on
# the host. Build output stays in the repository (src-tauri/target,
# node_modules), as with a local build; downloaded crates are kept in a
# Docker volume.
#
#   docker/dev.sh image   build the image (once, and when pinned versions change)
#   docker/dev.sh test    Rust tests
#   docker/dev.sh check   what CI checks: format, lint, types, clippy, tests
#   docker/dev.sh deb     build the .deb into src-tauri/target/release/bundle/deb
#   docker/dev.sh shell   a shell in the container
#   docker/dev.sh clean   delete the image, the crate cache and build output
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
IMAGE=parrot-dev
# Downloaded crates, kept between runs. The image creates the folders, so
# new volumes belong to its user.
CARGO_VOLUMES=(parrot-dev-cargo-registry parrot-dev-cargo-git)

build_image() {
  local rust bun
  rust="$(sed -n 's/^channel *= *"\(.*\)"/\1/p' "$ROOT/rust-toolchain.toml")"
  bun="$(sed -n 's/.*"packageManager": *"bun@\([^"]*\)".*/\1/p' "$ROOT/package.json")"
  docker build -t "$IMAGE" \
    --build-arg UID="$(id -u)" --build-arg GID="$(id -g)" \
    --build-arg RUST_TOOLCHAIN="$rust" --build-arg BUN_VERSION="$bun" \
    "$ROOT/docker"
}

# ONNX Runtime is downloaded into target, not the container's home: builds
# remember where it was, and the home is gone when the container exits.
run() {
  if ! docker image inspect "$IMAGE" >/dev/null 2>&1; then
    build_image
  fi
  local tty=()
  if [ -t 0 ] && [ -t 1 ]; then tty=(-it); fi
  docker run --rm "${tty[@]}" \
    -v "$ROOT:/work" \
    -v "${CARGO_VOLUMES[0]}:/home/dev/.cargo/registry" \
    -v "${CARGO_VOLUMES[1]}:/home/dev/.cargo/git" \
    -e ORT_CACHE_DIR=/work/src-tauri/target/ort-cache \
    "$IMAGE" bash -c "$1"
}

# Copies the container's espeak-ng into the bundle, as CI does, and keeps it
# out of git status.
BUNDLE_ESPEAK='
  DEST=src-tauri/resources/espeak-ng
  mkdir -p "$DEST"
  cp "$(command -v espeak-ng)" "$DEST/espeak-ng"
  for lib in libespeak-ng.so.1 libpcaudio.so.0; do
    path="$(ldconfig -p | grep "$lib" | head -1 | awk "{print \$NF}")"
    if [ -n "$path" ]; then cp "$path" "$DEST/"; fi
  done
  patchelf --set-rpath "\$ORIGIN" "$DEST/espeak-ng"
  grep -qx "/src-tauri/resources/espeak-ng/" .git/info/exclude 2>/dev/null \
    || echo "/src-tauri/resources/espeak-ng/" >> .git/info/exclude
'

case "${1:-}" in
  image) build_image ;;
  test) run "cd src-tauri && cargo test --locked" ;;
  check)
    run "bun install --frozen-lockfile \
      && bun run lint && bun run typecheck && bunx prettier --check . \
      && cd src-tauri && cargo fmt -- --check \
      && cargo clippy --all-targets --locked -- -D warnings \
      && cargo test --locked"
    ;;
  deb)
    run "$BUNDLE_ESPEAK
      bun install --frozen-lockfile \
      && bun run tauri build --bundles deb \
        -c '{\"bundle\":{\"createUpdaterArtifacts\":false}}' -- --locked"
    ls "$ROOT"/src-tauri/target/release/bundle/deb/*.deb
    ;;
  shell) run "bash" ;;
  clean)
    docker image rm -f "$IMAGE" || true
    docker volume rm -f "${CARGO_VOLUMES[@]}" || true
    rm -rf "$ROOT/src-tauri/target" "$ROOT/node_modules" "$ROOT/src-tauri/resources/espeak-ng"
    ;;
  *) sed -n '2,14p' "$0"; exit 1 ;;
esac
