#!/usr/bin/env bash
set -euo pipefail

# Fetch through the Releases API to avoid cached expired redirects at the public
# download URL. Tauri checks only for the existence of this cached helper.
cache_path="${XDG_CACHE_HOME:?Set XDG_CACHE_HOME to a build-local directory}/tauri"
mkdir -p "$cache_path"
download_path=$(mktemp -d "$cache_path/apprun.XXXXXX")
trap 'rm -rf -- "$download_path"' EXIT

gh release download apprun-old --repo tauri-apps/binary-releases \
  --pattern AppRun-x86_64 --dir "$download_path"
(
  cd "$download_path"
  sha256sum --check <<< 'f30140a43a0a59e46db21bdefdf749b9e9f2c6946e92afabbacf98b8ae73fb4f  AppRun-x86_64'
)
install -m 755 "$download_path/AppRun-x86_64" "$cache_path/AppRun-x86_64"
