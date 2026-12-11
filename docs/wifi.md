# Native Wi-Fi bring-up

**The selected target is Intel AX211 `8086:51f0`, subsystem `8086:4090`.
No chipset can associate or carry wireless traffic in this build.** On the desktop,
click the network row in Control Center to open Settings → Network. Terminal
`net` shows the same PCI inventory summary and AX200 image status, plus the
AX211 runtime/PNVM intake, Ethernet MAC, link, address, gateway and lease-provided DNS. `pci` lists
individual functions. No password is requested, logged or stored.

## What can be reused from anyOS?

Source reviewed: [anyOS, revision 36f395bde2e9ad527e42374b2aa68167d49f4feb](https://github.com/brianmayclone/anyos/tree/36f395bde2e9ad527e42374b2aa68167d49f4feb).
The repository MIT notice is retained in `LICENSES/anyOS-MIT.txt` and on the
ISO. Driver source and firmware have different licenses.

| Candidate | Finding in the pinned implementation |
|---|---|
| Intel AX200, AX201, AX210, AX211, BE200, AC 8265, 9260, 9560 | `kernel/src/drivers/network/iwl_wifi.rs` contains PCI identification and CSR access. `try_load_firmware` and `transmit` return `false`; the interrupt handler acknowledges status without servicing RX. It registers a NIC even after firmware failure. Voryael reuses the family IDs, not this registration path. CNVi PCI IDs describe families rather than uniquely identifying a radio. |
| Qualcomm QCA6174, QCA9377, QCA6390, WCN6855 | `ath_wifi.rs` reads a chip ID but uses a constant MAC, does not upload firmware and cannot transmit. Voryael recognizes candidate IDs for inventory only. These generations require different transports, firmware and board data. |
| Realtek RTL8188EU (USB) | `rtl8188eu.rs` has vendor control requests, firmware-upload, bulk-transfer and frame parsing code. `probe` ignores upload failure, `set_channel` only logs and failed MAC reads return a fixed address. Voryael's UHCI HID path is not a Wi-Fi bulk endpoint driver. This chipset is not detected by the PCI probe. |

`kernel/src/net/wifi.rs` and `crypto/wpa2.rs` include management-frame
construction, EAPOL parsing and key derivation. They do not form a verified
supplicant: `handle_eapol` accepts message 3 without verifying its MIC or
enforcing replay protection, and transitions to Connected without installing
pairwise and group traffic keys. No WPA3-SAE path was identified. These
routines are not used to authorize traffic in Voryael.

## First target and firmware

AX200 (`8086:2723`) was the initial discrete PCIe inventory target before
the actual adapter was identified. Boot reads configuration space,
including nonzero functions and secondary buses on segment zero. It reports
the subsystem ID and AX200 memory BAR without enabling bus mastering.

`boot/firmware/iwlwifi-cc-a0-77.ucode` is the unmodified binary from
`linux-firmware-intel` package `20261124-1`,
`intel/iwlwifi/iwlwifi-cc-a0-77.ucode`, SHA-256
`19db22bb74427b2be3490ea3dcd19f1a4f1821233c9bfdec822be5a10cf8d335`.
The distribution's WHENCE lists it under `LICENCE.iwlwifi_firmware`.
Its notice is bundled beside the source image and as `IWL-LICENSE.TXT` on
the Live ISO. No Linux driver or Linux runtime is included.

The host AX211 reports runtime `89.a67023b2.0 so-a0-gf-a0-89` through its
host driver's inventory. The guest now has the corresponding unmodified
Intel SO/GF API 89 runtime and platform NVM file from the same package and
under the same binary redistribution terms. On an exact PCI/subsystem match,
the guest maps BAR0 through `pci::device::Function` and reads CSR_HW_REV. It
does not start radio DMA. Normal installer, installed disk and graphical Live
menus carry `ax211-fw`. The two modules follow the disk payload, Browser/home,
or Browser/home/AX200 respectively. The kernel checks the runtime and PNVM
TLV envelopes; it does not claim that a SKU matched or that the MCU is alive.

The pinned anyOS tree also has `iwlwifi-ty-a0-gf-a0-77.ucode`,
`iwlwifi-so-a0-gf-a0-77.ucode` and `iwlwifi-9260-th-b0-jf-b0-46.ucode`.
Its loader does not select or upload them. Do not select one solely from a
marketing name: CNVi platform, RF and hardware revisions matter. Qualcomm's
driver needs matching ath10k/ath11k firmware and device-specific board data;
the anyOS RTL driver looks for `/System/Drivers/wifi/rtl8188eu.bin`. There
is no verified separate-install path for those adapters in Voryael yet.

Graphical Limine entries append the firmware after the Browser and home page
modules, with `ax200-fw` identifying that layout. The kernel bounds the TLV
walk, checks lengths, alignment, API version and runtime-section presence.
“API 77 image present” means **read from boot media**, not transferred to the
NIC. Text recovery and disk-image boots do not request the module.

## Verification and next hardware gate

`python3 tools/test_wifi_discovery.py voryael-v0.6.0-eclipse-x86_64-live.iso` uses the packaged kernel,
firmware and bootloader for three QEMU boots. It checks missing firmware, a
truncated record, the packaged image digest, PCI discovery behind a bridge at
function 1, and reaching the terminal without a recognized radio. It needs
QEMU, Pillow and pycdlib. It does not simulate an access point.

The live stack in `kernel/src/net.rs` uses smoltcp on the e1000 device;
`drivers/network`'s example devices are not hardware inputs. Browser uses
process-owned guest sockets. Its TLS and the native application ABI do not
need to implement 802.11 authentication.

`pci::device` now provides uncached BARs, MSI/MSI-X routing and individual
4 KiB DMA pages for native drivers. AX211 Gen3 boot needs more: contiguous
image-loader/section allocations, context and scratch structures, command
and receive rings, ownership through stop/reset, and interrupt-driven ALIVE.
Raw 802.11 frames cannot be fed directly to smoltcp's Ethernet interface.

The next hardware gate is a dedicated AX211 and AP, or an AX211 assigned to
the guest via VFIO. Validate BAR and CSR identity, DMA addressing, interrupt
routing, firmware transfer and firmware ALIVE, then NVM/radio configuration,
scan, association and both data directions. Only expose connect controls
after a protected link can install keys and enforce replay checks. Exercise
wrong passwords, hidden SSIDs, roaming/link loss, DHCP renewal, DNS, HTTP
and HTTPS on that radio with Ethernet detached. Ethernet and QEMU PCI test
devices cannot establish any of these RF results.

### Bluetooth and authentication

On the desktop, Settings → Devices and `ble` show USB HCI status. On a
single responsive Bluetooth 5+ controller, `ble scan` and the scan button
request a five-second **passive** 1M PHY scan. The result is a count of
well-formed extended advertising reports, not a list of unique devices.
No names, addresses, keys or advertising payloads are saved. There is no
ACL transport, Intel cold firmware loader, pairing, trusted device list,
classic HID or audio profile. This path has protocol tests but no physical
controller result. Installer `W` inspects local wireless inventory offline;
`N` requests **wired** DHCP. Neither starts a wireless connection.

`drivers/network/src/wpa2.rs` is a separately tested initial WPA2-PSK /
CCMP-128 four-way exchange. It requires fresh entropy from its caller, checks
the peer and ANonce, validates the M3 MIC, strictly increasing replay counter,
wrapped key data and exact negotiated RSNE before yielding keys and M4.
There is no kernel radio caller or key installation yet. SAE, PMF, rekey,
data replay counters, reconnect and hidden-network connection are pending.
See the [stage ledger](overhaul-progress.md#stage-wireless-and-bluetooth)
for pins, test results and outstanding hardware gates.
