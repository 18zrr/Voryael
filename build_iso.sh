#!/bin/bash
# Build a BIOS-bootable Zenith OS ISO using Limine (no xorriso required).
set -euo pipefail

cd "$(dirname "$0")"

LIMINE_DIR="${LIMINE_DIR:-$(limine --print-datadir)}"
OUTPUT="$(python3 tools/release_metadata.py iso)"

echo "Building Browser for Zenith..."
python3 tools/test_stylo_port.py --iso-browser "$@"
BROWSER_DIR="$(python3 tools/test_stylo_port.py --bundle-path)"
STAGE="$(mktemp -d "$BROWSER_DIR/iso.XXXXXXXX")"
trap 'rm -f "$STAGE/limine.conf" "$STAGE/$OUTPUT"; rmdir "$STAGE"' EXIT
# The disk-image builders share the base menu. Only the graphical entries
# on media containing the native program should advertise its modules.
awk '/^[[:space:]]*cmdline:/ && $0 !~ /[[:space:]]text([[:space:]]|$)/ {
        print $0 " browser-app zenapp-document"
        print "    module_path: boot():/browser.elf"
        print "    module_path: boot():/home.html"
        next
    } { print }' boot/limine-native.conf > "$STAGE/limine.conf"

echo "Building kernel image..."
make -C kernel image-limine "CARGO_BUILD_FLAGS=--locked --features native-run"

echo "Building $OUTPUT..."
python3 tools/make_iso.py "$STAGE/$OUTPUT" \
    "limine.conf=$STAGE/limine.conf" \
    "kernel.bin=kernel/kernel-limine.bin" \
    "browser.elf=$BROWSER_DIR/browser.elf" \
    "notices.zip=$BROWSER_DIR/notices.zip" \
    "home.html=userland/browser/welcome.html" \
    "wallpaper.png=boot/wallpaper.png" \
    "limine-bios.sys=$LIMINE_DIR/limine-bios.sys" \
    "limine-bios-cd.bin=$LIMINE_DIR/limine-bios-cd.bin"

mv "$STAGE/$OUTPUT" "$OUTPUT"
echo "Bootable ISO ready: $OUTPUT"
cp "$OUTPUT" zenith.iso # Compatibility path used by launchers and existing commands.
ISO_ARCHIVE_DIR="${ZENITH_ISO_ARCHIVE_DIR:-/mnt/data/ZenithOS/All-iso}"
mkdir -p "$ISO_ARCHIVE_DIR"
if [[ "$(realpath "$ISO_ARCHIVE_DIR")" != "$(pwd -P)" ]]; then
    cp "$OUTPUT" "$ISO_ARCHIVE_DIR/$OUTPUT"
    cp "$OUTPUT" "$ISO_ARCHIVE_DIR/zenith.iso"
fi
echo "ISO copies available in: $ISO_ARCHIVE_DIR"
echo "Test with: qemu-system-x86_64 -m 1024 -cpu max -nic user,model=e1000 -cdrom $OUTPUT -boot d"
