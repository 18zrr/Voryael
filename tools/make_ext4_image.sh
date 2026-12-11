#!/bin/bash
# Build a small real ext4 image with one file for the kernel driver test.
set -euo pipefail

IMAGE="${1:-/tmp/voryael-ext4.img}"
SOURCE="$(mktemp)"
trap 'rm -f -- "$SOURCE"' EXIT

echo "hello from ext4" > "$SOURCE"
(set -o noclobber; : > "$IMAGE")
truncate -s 32M "$IMAGE"
mkfs.ext4 -q -F -b 1024 -O 'none,extent,filetype,sparse_super,large_file' "$IMAGE"
debugfs -w -R "write \"$SOURCE\" HELLO.TXT" "$IMAGE" >/dev/null 2>&1
echo "wrote $IMAGE"
