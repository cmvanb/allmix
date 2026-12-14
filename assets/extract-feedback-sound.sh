#!/usr/bin/env bash
# Regenerates audio-volume-change.wav from the installed freedesktop sound theme.
set -euo pipefail

source=/usr/share/sounds/freedesktop/stereo/audio-volume-change.oga
target="$(dirname "$(realpath "$0")")/audio-volume-change.wav"

if [[ ! -f $source ]]; then
	echo "error: $source not found; install the freedesktop sound theme (sound-theme-freedesktop)" >&2
	exit 1
fi

ffmpeg -hide_banner -loglevel error -y -i "$source" -map_metadata -1 -bitexact \
	-c:a pcm_s16le -f wav "$target"
echo "wrote $target"
