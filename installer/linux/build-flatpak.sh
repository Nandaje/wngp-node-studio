#!/usr/bin/env bash
set -euo pipefail

cd "$(git rev-parse --show-toplevel)"
source_commit="${1:-HEAD}"
app_id=io.github.Nandaje.WngpNodeStudio
stage="$(mktemp -d)"
trap 'rm -rf -- "$stage"' EXIT
mkdir -p "$stage/source" release
git archive "$source_commit" | tar -x -C "$stage/source"
version="$(sed -n 's/^version = "\(.*\)"/\1/p' "$stage/source/Cargo.toml" | head -n 1)"
out="$PWD/release/WNGP-Node-Studio-$version-linux-$(flatpak --default-arch).flatpak"

flatpak remote-add --if-not-exists --user flathub https://flathub.org/repo/flathub.flatpakrepo
flatpak-builder --user --install-deps-from=flathub --state-dir="$stage/state" \
    --repo="$stage/repo" "$stage/build" "$stage/source/installer/linux/$app_id.yml"
flatpak build-bundle "$stage/repo" "$out" "$app_id" stable
printf '%s\n' "$out"
