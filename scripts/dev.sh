#!/usr/bin/env bash
# Run every cargo step inside a hardened, digest-pinned container (never on the host).
#   scripts/dev.sh fetch   resolve + download dependencies (network on)
#   scripts/dev.sh test    run tests offline
#   scripts/dev.sh build   release build offline, binary lands in target/release/
#   scripts/dev.sh audit   no-network sanity: cargo tree duplicates
set -euo pipefail
cd "$(dirname "$0")/.."
IMAGE="rust@sha256:e7e97f5b70b6b2ddad4aa07a235d2cf56863618ea254483aebf9e93fbac6f3bc" # rust:1-slim-bookworm
mkdir -p .cargo-home target
run() { # $1 = network mode, rest = cargo args
  local net="$1"; shift
  docker run --rm --user "$(id -u):$(id -g)" \
    --cap-drop ALL --security-opt no-new-privileges \
    --read-only --tmpfs /tmp \
    --network "$net" \
    -e CARGO_HOME=/work/.cargo-home -e CARGO_TARGET_DIR=/work/target -e HOME=/tmp \
    -v "$PWD":/work -w /work "$IMAGE" cargo "$@"
}
case "${1:-}" in
  fetch)  run bridge fetch ;;
  lock)   run bridge generate-lockfile ;;
  test)   run none test --locked --offline -- "${@:2}" ;;
  build)  run none build --release --locked --offline ;;
  clippy) run none clippy --locked --offline --all-targets ;;
  *) echo "usage: $0 {lock|fetch|test|build|clippy}" >&2; exit 2 ;;
esac
