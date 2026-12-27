#!/usr/bin/env bash
# The operator supplies either a private file or a reviewed anonymous HTTPS
# location. Never follow redirects, forward credentials, or cache a response.
set -euo pipefail
umask 077
digest=$1
destination=$2
[[ $digest =~ ^[0-9a-f]{64}$ && ! -e $destination ]] || exit 1
source_file="${OEM_REFERENCE_DIR:?}/$digest"
if [[ -f $source_file.bin ]]; then
  cp "$source_file.bin" "$destination" 2>/dev/null || exit 1
elif [[ ${3:-local} != local && -f $source_file.url ]]; then
  address=$(<"$source_file.url")
  [[ $address =~ ^https://fk-res-abroad-cdn\.home\.mi\.com/[a-zA-Z0-9._/-]+$ ]] || exit 1
  printf 'url = "%s"\n' "$address" | curl -q --config - --proto '=https' --silent --fail --output "$destination"
else
  echo "No authorized reference for $digest" >&2
  exit 1
fi
actual=$(openssl dgst -sha256 -r < "$destination")
if [[ ${actual%% *} != "$digest" ]]; then
  echo "Reference digest mismatch" >&2
  rm -f -- "$destination"
  exit 1
fi
