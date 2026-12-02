#!/usr/bin/env bash
# Usage: debs-from-cache.sh CACHE_DIR ARCHIVES_DIR PACKAGE...
# Run after `apt-get update`. Asks apt which .deb files PACKAGE... need, with each file's hash from the signed
# package index, and copies a file from CACHE_DIR into apt's ARCHIVES_DIR only when its hash matches.
# (apt itself trusts a file already in its archives when only the size matches.) Anything else is downloaded.
set -euo pipefail
cache=$1 archives=$2
shift 2
mkdir -p "$archives/partial"
uris=$("${APT_GET:-apt-get}" install --print-uris -qq --no-install-recommends -o Dir::Cache::Archives="$archives" "$@")
needed=0 used=0
while read -r _uri name _size hash; do
  [[ -n ${name:-} ]] || continue
  needed=$((needed + 1))
  case ${hash%%:*} in
    SHA256) sum=sha256sum ;;
    SHA512) sum=sha512sum ;;
    *) continue ;; # no strong hash: let apt download it
  esac
  file=$cache/$name
  if [[ $name != */* && -f $file && ! -L $file ]] && [[ $($sum "$file" | cut -d' ' -f1) == "${hash#*:}" ]]; then
    cp "$file" "$archives/$name"
    used=$((used + 1))
  fi
done <<< "$uris"
echo "$needed .deb files needed, $used taken from the cache after a hash check"
