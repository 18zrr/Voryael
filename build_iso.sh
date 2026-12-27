#!/bin/bash
# Build the Voryael Live ISO for BIOS and UEFI using Limine.
set -euo pipefail

cd "$(dirname "$0")"
if [[ ${1:-} != --live ]]; then
    exec ./build_installer.sh "$@"
fi
shift

LIMINE_DIR="${LIMINE_DIR:-$(limine --print-datadir)}"
LIMINE_DOC_DIR="${LIMINE_DOC_DIR:-$LIMINE_DIR/../doc/limine}"
OUTPUT="$(python3 tools/release_metadata.py iso)"
OUTPUT="${OUTPUT%.iso}-live.iso"

echo "Building Browser for Voryael..."
python3 tools/test_stylo_port.py --iso-browser "$@"
BROWSER_DIR="$(python3 tools/test_stylo_port.py --bundle-path)"
STAGE="$(mktemp -d "$BROWSER_DIR/iso.XXXXXXXX")"
trap 'rm -rf -- "$STAGE"' EXIT
# The disk-image builders share the base menu. Only the graphical entries
# on media containing the native program should advertise its modules.
awk '/^[[:space:]]*cmdline:/ && $0 !~ /[[:space:]]text([[:space:]]|$)/ {
        print $0 " browser-app zenapp-document ax200-fw ax211-fw"
        print "    module_path: boot():/browser.elf"
        print "    module_path: boot():/home.html"
        print "    module_path: boot():/ax200.ucode"
        print "    module_path: boot():/ax211.ucode"
        print "    module_path: boot():/ax211.pnvm"
        next
    } { print }' boot/limine-native.conf > "$STAGE/limine.conf"
cat >> "$STAGE/limine.conf" <<'MENU'

/Live with persistence (one provisioned USB disk)
    protocol: limine
    kaslr: yes
    randomise_hhdm_base: yes
    kernel_path: boot():/kernel.bin
    cmdline: voryael persist=usb browser-app zenapp-document ax200-fw ax211-fw
    module_path: boot():/browser.elf
    module_path: boot():/home.html
    module_path: boot():/ax200.ucode
    module_path: boot():/ax211.ucode
    module_path: boot():/ax211.pnvm
    resolution: 1920x1080x32
MENU

echo "Building kernel image..."
make -C kernel image-limine "BUILD_DIR=$STAGE/objects" "LIMINE_IMAGE=$STAGE/kernel.bin" \
    "CARGO_BUILD_FLAGS=--locked --features native-run"

echo "Building $OUTPUT..."
python3 tools/installer_sources.py "$STAGE/kernel-source.zip"
python3 tools/make_iso.py "$STAGE/$OUTPUT" \
    "kernel-source.zip=$STAGE/kernel-source.zip" \
    "rustos.txt=LICENSES/RustOS.md" "COPYING=LICENSES/GPL-3.0.txt" \
    "limine.conf=$STAGE/limine.conf" \
    "kernel.bin=$STAGE/kernel.bin" \
    "browser.elf=$BROWSER_DIR/browser.elf" \
    "notices.zip=$BROWSER_DIR/notices.zip" \
    "home.html=userland/browser/welcome.html" \
    "ax200.ucode=boot/firmware/iwlwifi-cc-a0-77.ucode" \
    "ax211.ucode=boot/firmware/iwlwifi-so-a0-gf-a0-89.ucode" \
    "ax211.pnvm=boot/firmware/iwlwifi-so-a0-gf-a0.pnvm" \
    "iwl-license.txt=boot/firmware/LICENCE.iwlwifi_firmware" \
    "anyos-mit.txt=LICENSES/anyOS-MIT.txt" \
    "noctalia.txt=LICENSES/Noctalia-MIT.txt" \
    "wallpapers.txt=LICENSES/wallpapers.txt" \
    "nyx-gfx.txt=LICENSES/Nyx-graphics.txt" \
    "wallpaper.png=boot/wallpaper.png" \
    "limine-bios.sys=$LIMINE_DIR/limine-bios.sys" \
    "limine-bios-cd.bin=$LIMINE_DIR/limine-bios-cd.bin" \
    "limine-uefi-cd.bin=$LIMINE_DIR/limine-uefi-cd.bin" \
    "limine-copying.txt=$LIMINE_DOC_DIR/COPYING" \
    "limine-thirdparty.txt=$LIMINE_DOC_DIR/3RDPARTY.md"

ISO_ARCHIVE_DIR="${VORYAEL_ISO_ARCHIVE_DIR:-${ZENITH_ISO_ARCHIVE_DIR:-/mnt/data/Voryael-files/All-iso}}"
python3 tools/archive_iso.py "$STAGE/$OUTPUT" "$ISO_ARCHIVE_DIR"
echo "Test with: qemu-system-x86_64 -m 1024 -cpu max -nic user,model=e1000 -cdrom $OUTPUT -boot d"
