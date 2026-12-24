#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"

name="${CAST_NAME:-JetKVM-Spike}"
id=6a65746b766d4d696e69000000000001
run="session-$(date +%Y%m%d-%H%M%S)"
log="out/$run.log"

[ "$(uname -s)" = Darwin ] || { echo "run this on the Mac" >&2; exit 1; }
docker info >/dev/null 2>&1 || { echo "start Docker Desktop first" >&2; exit 1; }
if lsof -nP -iTCP:8009 -sTCP:LISTEN >/dev/null 2>&1; then
    echo "TCP port 8009 is already in use on this Mac" >&2
    exit 1
fi

mkdir -p out
docker build -t cast-capture .

# Docker Desktop does not pass multicast to containers, so macOS advertises.
# Android finds receivers by the app-ID subtypes.
dns-sd -R "$name" \
    _googlecast._tcp,_CC1AD845,_0F5096E8,_85CDB22F,_674A0243,_8E6C866D,_96084372,_BFD92C23 \
    local 8009 "id=$id" md=castaway "fn=$name" ca=5 ve=05 st=0 nf=1 rs= >/dev/null &
mdns=$!
trap 'kill "$mdns" 2>/dev/null || true' EXIT

echo "Receiver \"$name\" is up. Cast from the phone; press Ctrl-C to stop. Full log: $log"
docker run --rm --init \
    -e CAST_NAME="$name" -e CAST_ID="$id" -e CAST_RUN="$run" \
    -p 8009:8009 -p 41000-41031:41000-41031/udp \
    -v "$PWD/out:/out" cast-capture 2>&1 |
    tee "$log" |
    grep --line-buffered -E 'CAPTURE|mirroring OFFER|sender (dis)?connected|listener ready| WARN | ERROR |[Ee]rror'
