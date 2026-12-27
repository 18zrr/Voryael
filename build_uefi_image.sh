#!/bin/bash
# Build a UEFI-bootable Voryael disk image with Limine.
set -euo pipefail

cd "$(dirname "$0")"

LIMINE_DIR="${LIMINE_DIR:-$(limine --print-datadir)}"
LIMINE_DOC_DIR="${LIMINE_DOC_DIR:-$LIMINE_DIR/../doc/limine}"
OUTPUT="$(python3 tools/release_metadata.py uefi)"
mkdir -p target
STAGE="$(mktemp -d "$PWD/target/image.XXXXXXXX")"
trap 'rm -f "$STAGE"/{disk.img,boot.img,kernel.bin,fat32.img,ntfs.img,ext4.img,limine.conf}; rmdir "$STAGE"' EXIT
IMAGE="$STAGE/disk.img"
FSIMAGE="$STAGE/boot.img"
TOTAL_SECTORS=129024   # 63 MiB

echo "Building kernel image..."
make -C kernel image-limine "LIMINE_IMAGE=$STAGE/kernel.bin" CARGO_BUILD_FLAGS=--locked

echo "Creating $IMAGE (EFI System Partition)..."
sed '/cmdline: voryael/ s/$/ persist=local/' boot/limine-native.conf > "$STAGE/limine.conf"
python3 tools/make_fat_image.py "$FSIMAGE" "$TOTAL_SECTORS" \
    "$STAGE/kernel.bin" /kernel.bin \
    "$STAGE/limine.conf" /limine.conf \
    boot/wallpaper.png /wallpaper.png \
    LICENSES/wallpapers.txt /WALLPAPR.TXT \
    "$LIMINE_DOC_DIR/COPYING" /LIMCOPY.TXT \
    "$LIMINE_DOC_DIR/3RDPARTY.md" /LIMTHIRD.TXT \
    "$LIMINE_DIR/BOOTX64.EFI" /EFI/BOOT/BOOTX64.EFI

cargo run --quiet --locked -p voryael-storage --example data_image -- "$IMAGE" 128
# Keep the FAT boot partition beyond all fixed-offset filesystem fixtures.
echo '131072,129024,0xEF' | sfdisk --no-reread --force "$IMAGE" >/dev/null 2>&1
dd if="$FSIMAGE" of="$IMAGE" bs=1M seek=64 conv=notrunc status=none
rm -f "$FSIMAGE"

python3 tools/make_fat32_image.py "$STAGE/fat32.img" >/dev/null
dd if="$STAGE/fat32.img" of="$IMAGE" bs=512 seek=40960 conv=notrunc status=none
python3 tools/make_ntfs_image.py "$STAGE/ntfs.img" >/dev/null
dd if="$STAGE/ntfs.img" of="$IMAGE" bs=512 seek=49152 conv=notrunc status=none
bash tools/make_ext4_image.sh "$STAGE/ext4.img" >/dev/null
dd if="$STAGE/ext4.img" of="$IMAGE" bs=512 seek=57344 conv=notrunc status=none

mv "$IMAGE" "$OUTPUT"
cp "$OUTPUT" voryael-uefi.img
echo "Bootable UEFI image ready: $OUTPUT"
echo "Test with OVMF:"
echo "  cp /usr/share/edk2/x64/OVMF_VARS.4m.fd /tmp/voryael-vars.fd"
echo "  qemu-system-x86_64 \\"
echo "    -drive if=pflash,format=raw,readonly=on,file=/usr/share/edk2/x64/OVMF_CODE.4m.fd \\"
echo "    -drive if=pflash,format=raw,file=/tmp/voryael-vars.fd \\"
echo "    -snapshot -drive format=raw,file=$OUTPUT -display none -serial stdio"
