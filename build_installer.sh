#!/bin/bash
# Build the offline disk payload entirely in private regular files.
set -euo pipefail
cd "$(dirname "$0")"
base=$(python3 tools/release_metadata.py iso)
output=${base%.iso}-installer.iso
mkdir -p target
stage=$(mktemp -d "$PWD/target/install-iso.XXXXXXXX")
trap 'rm -rf -- "$stage"' EXIT
limine=${LIMINE_DIR:-$(limine --print-datadir)}
doc=${LIMINE_DOC_DIR:-$limine/../doc/limine}
python3 tools/test_stylo_port.py --iso-browser "$@"
browser=$(python3 tools/test_stylo_port.py --bundle-path)
make -C kernel image-limine "BUILD_DIR=$stage/objects" "LIMINE_IMAGE=$stage/system.bin" \
    'CARGO_BUILD_FLAGS=--locked --features installed-system'

# Leave the system and profile slots blank. Setup formats them with fresh
# ext4 UUIDs and journals only after the user confirms the target disk.
truncate -s 192M "$stage/disk.img"
sfdisk --no-reread --wipe never --wipe-partitions never "$stage/disk.img" <<'GPT'
label: gpt
first-lba: 34

start=34,size=2014,type=21686148-6449-6E6F-744E-656564454649
start=2048,size=2048,type=linux
start=4096,size=32768,type=linux
start=36864,size=32768,type=linux
start=69632,size=288768,type=uefi
start=358400,size=32768,type=linux
GPT
truncate -s $((288768*512)) "$stage/esp"
mkfs.fat -F32 "$stage/esp"
cat >"$stage/installed.conf" <<'MENU'
timeout: 2
/Voryael
    protocol: limine
    kaslr: yes
    randomise_hhdm_base: yes
    kernel_path: boot():/system.bin
    cmdline: installed browser-app zenapp-document ax211-fw disk=ata
    module_path: boot():/browser.elf
    module_path: boot():/home.html
    module_path: boot():/ax211.ucode
    module_path: boot():/ax211.pnvm
    resolution: 1024x768x32
/Voryael (safe graphics)
    protocol: limine
    kaslr: yes
    randomise_hhdm_base: yes
    kernel_path: boot():/system.bin
    cmdline: installed safe browser-app zenapp-document ax211-fw disk=ata
    module_path: boot():/browser.elf
    module_path: boot():/home.html
    module_path: boot():/ax211.ucode
    module_path: boot():/ax211.pnvm
    resolution: 800x600x32
MENU
mmd -i "$stage/esp" ::EFI ::EFI/BOOT
mcopy -i "$stage/esp" "$limine/BOOTX64.EFI" ::EFI/BOOT/
mcopy -i "$stage/esp" "$limine/limine-bios.sys" "$stage/system.bin" "$browser/browser.elf" "$browser/notices.zip" ::
mcopy -i "$stage/esp" "$doc/COPYING" ::limcopy.txt
mcopy -i "$stage/esp" "$doc/3RDPARTY.md" ::limthird.txt
python3 tools/account_notices.py "$stage/accounts.zip"
mcopy -i "$stage/esp" "$stage/accounts.zip" ::
mcopy -i "$stage/esp" boot/firmware/iwlwifi-so-a0-gf-a0-89.ucode ::ax211.ucode
mcopy -i "$stage/esp" boot/firmware/iwlwifi-so-a0-gf-a0.pnvm ::ax211.pnvm
mcopy -i "$stage/esp" boot/firmware/LICENCE.iwlwifi_firmware ::iwl-license.txt
mcopy -i "$stage/esp" LICENSES/anyOS-MIT.txt ::anyos-mit.txt
mcopy -i "$stage/esp" LICENSES/Noctalia-MIT.txt ::noctalia.txt
mcopy -i "$stage/esp" LICENSES/wallpapers.txt ::
mcopy -i "$stage/esp" LICENSES/RustOS.md ::rustos.txt
mcopy -i "$stage/esp" LICENSES/GPL-3.0.txt LICENSES/RustOS-GPL-2.0.txt ::
mcopy -i "$stage/esp" LICENSES/chromium-oobe.txt installer/slint/COPYING installer/slint/assets/fonts/LICENSE.liberation ::
mcopy -i "$stage/esp" userland/browser/welcome.html ::home.html
sed -i '/cmdline: installed/s/$/                /' "$stage/installed.conf"
mcopy -i "$stage/esp" "$stage/installed.conf" ::limine.conf
fsck.fat -n "$stage/esp"
dd if="$stage/esp" of="$stage/disk.img" bs=1M seek=34 conv=notrunc status=none
limine bios-install "$stage/disk.img" 1
sfdisk --verify "$stage/disk.img"
python3 -c 'from pathlib import Path; import sys; from tools.system_update import provision_template; provision_template(Path(sys.argv[1]))' "$stage/disk.img"
export VORYAEL_INSTALL_SHA256=$(sha256sum "$stage/disk.img" | cut -d' ' -f1)
make -C kernel image-limine "BUILD_DIR=$stage/objects" "LIMINE_IMAGE=$stage/kernel.bin" \
    'CARGO_BUILD_FLAGS=--locked --features installer-media'
cat >"$stage/limine.conf" <<'MENU'
timeout: 0
/Voryael Installer
    protocol: limine
    kaslr: yes
    randomise_hhdm_base: yes
    kernel_path: boot():/kernel.bin
    cmdline: installer ax211-fw
    module_path: boot():/disk.img
    module_path: boot():/ax211.ucode
    module_path: boot():/ax211.pnvm
    resolution: 1280x720x32
/Voryael Installer (safe graphics)
    protocol: limine
    kaslr: yes
    randomise_hhdm_base: yes
    kernel_path: boot():/kernel.bin
    cmdline: installer safe ax211-fw
    module_path: boot():/disk.img
    module_path: boot():/ax211.ucode
    module_path: boot():/ax211.pnvm
    resolution: 800x600x32
/Read-only diagnostics
    protocol: limine
    kaslr: yes
    randomise_hhdm_base: yes
    kernel_path: boot():/kernel.bin
    cmdline: installer diagnostics
    resolution: 800x600x32
MENU
python3 tools/installer_sources.py "$stage/installer-source.zip"
python3 tools/make_iso.py "$stage/$output" "limine.conf=$stage/limine.conf" \
    "installer-source.zip=$stage/installer-source.zip" \
    "rustos.txt=LICENSES/RustOS.md" \
    "chromium-oobe.txt=LICENSES/chromium-oobe.txt" \
    "noctalia.txt=LICENSES/Noctalia-MIT.txt" \
    "wallpapers.txt=LICENSES/wallpapers.txt" \
    "kernel.bin=$stage/kernel.bin" "disk.img=$stage/disk.img" "accounts.zip=$stage/accounts.zip" \
    "ax211.ucode=boot/firmware/iwlwifi-so-a0-gf-a0-89.ucode" "ax211.pnvm=boot/firmware/iwlwifi-so-a0-gf-a0.pnvm" \
    "iwl-license.txt=boot/firmware/LICENCE.iwlwifi_firmware" "anyos-mit.txt=LICENSES/anyOS-MIT.txt" \
    "limine-bios.sys=$limine/limine-bios.sys" "limine-bios-cd.bin=$limine/limine-bios-cd.bin" \
    "limine-uefi-cd.bin=$limine/limine-uefi-cd.bin" "limine-copying.txt=$doc/COPYING" "limine-thirdparty.txt=$doc/3RDPARTY.md"
archive=${VORYAEL_ISO_ARCHIVE_DIR:-/mnt/data/Voryael-files/All-iso}
python3 tools/archive_iso.py "$stage/$output" "$archive"
