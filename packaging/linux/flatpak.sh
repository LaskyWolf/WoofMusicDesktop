#!/usr/bin/env bash
# Builds WoofMusic-x86_64.flatpak from com.laskywolf.woofmusic.yml. Needs
# flatpak and flatpak-builder. The first run downloads the GNOME SDK and the
# Rust extension from Flathub.
#
# Install the result with: flatpak install --user WoofMusic-x86_64.flatpak
# Flatpak then fetches the GNOME runtime from Flathub if it is missing.
set -euo pipefail
cd "$(dirname "$0")/../.."
flathub=https://dl.flathub.org/repo/flathub.flatpakrepo

flatpak remote-add --user --if-not-exists flathub "$flathub"
flatpak-builder --user --install-deps-from=flathub --force-clean \
    --disable-rofiles-fuse \
    --state-dir=target/flatpak-state --repo=target/flatpak-repo \
    target/flatpak-build packaging/linux/com.laskywolf.woofmusic.yml
flatpak build-bundle --runtime-repo="$flathub" \
    target/flatpak-repo WoofMusic-x86_64.flatpak com.laskywolf.woofmusic
