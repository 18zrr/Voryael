#!/bin/bash
# Build a BIOS-bootable Voryael disk image using Limine.
set -euo pipefail

cd "$(dirname "$0")"

LIMINE_DIR="${LIMINE_DIR:-$(limine --print-datadir)}"
LIMINE_DOC_DIR="${LIMINE_DOC_DIR:-$LIMINE_DIR/../doc/limine}"
OUTPUT="$(python3 tools/release_metadata.py bios)"
mkdir -p target
STAGE="$(mktemp -d "$PWD/target/image.XXXXXXXX")"
trap 'rm -f "$STAGE"/{disk.img,boot.img,kernel.bin,fat32.img,ntfs.img,ext4.img,limine.conf}; rmdir "$STAGE"' EXIT
IMAGE="$STAGE/disk.img"
FSIMAGE="$STAGE/boot.img"
TOTAL_SECTORS=129024   # 63 MiB

echo "Building kernel image..."
make -C kernel image-limine "LIMINE_IMAGE=$STAGE/kernel.bin" CARGO_BUILD_FLAGS=--locked

echo "Creating $IMAGE (MBR + FAT16 partition)..."
sed '/cmdline: voryael/ s/$/ persist=local/' boot/limine-native.conf > "$STAGE/limine.conf"
python3 tools/make_fat_image.py "$FSIMAGE" "$TOTAL_SECTORS" \
    "$STAGE/kernel.bin" /KERNEL.BIN \
    "$STAGE/limine.conf" /LIMINE.CONF \
    boot/wallpaper.png /wallpaper.png \
    LICENSES/wallpapers.txt /WALLPAPR.TXT \
    "$LIMINE_DOC_DIR/COPYING" /LIMCOPY.TXT \
    "$LIMINE_DOC_DIR/3RDPARTY.md" /LIMTHIRD.TXT \
    "$LIMINE_DIR/limine-bios.sys" /limine-bios.sys

# Boot partition follows the fixed-offset filesystem fixtures (below 60 MiB).
cargo run --quiet --locked -p voryael-storage --example data_image -- "$IMAGE" 128
echo '131072,129024,0x0E' | sfdisk --no-reread --force "$IMAGE" >/dev/null 2>&1
dd if="$FSIMAGE" of="$IMAGE" bs=1M seek=64 conv=notrunc status=none
rm -f "$FSIMAGE"

# Add read-only external filesystem fixtures above the ext4 profile.
python3 tools/make_fat32_image.py "$STAGE/fat32.img" >/dev/null
dd if="$STAGE/fat32.img" of="$IMAGE" bs=512 seek=40960 conv=notrunc status=none
python3 tools/make_ntfs_image.py "$STAGE/ntfs.img" >/dev/null
dd if="$STAGE/ntfs.img" of="$IMAGE" bs=512 seek=49152 conv=notrunc status=none
bash tools/make_ext4_image.sh "$STAGE/ext4.img" >/dev/null
dd if="$STAGE/ext4.img" of="$IMAGE" bs=512 seek=57344 conv=notrunc status=none

echo "Installing Limine to the image..."
"${LIMINE:-limine}" bios-install "$IMAGE" --quiet

mv "$IMAGE" "$OUTPUT"
cp "$OUTPUT" voryael.img
echo "Bootable image ready: $OUTPUT"
echo "Test with: qemu-system-x86_64 -snapshot -drive format=raw,file=$OUTPUT -display none -serial stdio"
