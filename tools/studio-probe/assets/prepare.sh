#!/usr/bin/env bash
set -euo pipefail
cd -- "$(dirname -- "$0")"
video='testsrc2=size=320x180:rate=24:duration=2'
ffmpeg -v error -y -f lavfi -i "$video" -f lavfi -i sine=frequency=300:sample_rate=48000:duration=2 -c:v libx264 -preset veryslow -pix_fmt yuv420p -profile:v baseline -c:a aac -movflags +faststart probe.mp4
ffmpeg -v error -y -f lavfi -i "$video" -f lavfi -i sine=frequency=300:sample_rate=48000:duration=2 -c:v libvpx -b:v 150k -c:a libopus probe.webm
