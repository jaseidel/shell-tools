#!/usr/bin/env bash
# Play Spotify on a Sonos room (works with stereo pairs: use the pair's room name).
# Requires: pipx install soco-cli, and Spotify linked in the Sonos app.
#
# Usage:
#   sonos-spotify.sh "Living Room" <spotify-url-or-uri> [volume 0-100]
#   sonos-spotify.sh --discover
set -euo pipefail

if ! command -v sonos >/dev/null; then
  echo "soco-cli not found. Install with: pipx install soco-cli" >&2
  exit 1
fi

if [[ "${1:-}" == "--discover" ]]; then
  exec sonos-discover
fi

if [[ $# -lt 2 ]]; then
  sed -n '2,7p' "$0" | sed 's/^# \{0,1\}//' >&2
  exit 2
fi

room=$1
link=$2
volume=${3:-}

# Fail early with a helpful message if the room name doesn't resolve.
if ! sonos "$room" state >/dev/null 2>&1; then
  echo "Could not reach Sonos room '$room'. Run: $0 --discover" >&2
  exit 1
fi

[[ -n "$volume" ]] && sonos "$room" volume "$volume"

# Replace the queue with the link and start playback.
sonos "$room" clear_queue
sonos "$room" sharelink "$link"
sonos "$room" play_from_queue 1

echo "Now playing on '$room':"
sonos "$room" track
