#!/bin/sh
set -eu
cd "$(dirname "$0")"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}"
target=$(rustc -vV | awk '/^host: / {print $2}')
case "$target" in *-linux-gnu*|*-linux-musl*) ;; *) echo 'Requires Linux GNU or musl' >&2;exit 1;;esac
rustc --print cfg | grep -qx 'target_pointer_width="64"'
rustc --print cfg | grep -qx 'target_endian="little"'
export CARGO_ENCODED_RUSTFLAGS="$(printf '%s\037%s\037%s' '-Ctarget-feature=+crt-static' "--remap-path-prefix=$HOME=/build" "--remap-path-prefix=$PWD=/src")"
command -v readelf >/dev/null
cargo build --workspace --target "$target" --locked --release --offline -j "${JOBS:-3}"
for name in axel-linux axel-ui; do
    binary="$CARGO_TARGET_DIR/$target/release/$name"
    if readelf -l "$binary" | grep -q INTERP; then echo "Static runtime required: $name" >&2;exit 1;fi
    tmp=$(mktemp "./$name.XXXXXXXX")
    install -m 700 "$binary" "$tmp"
    mv -f "$tmp" "./$name"
done
