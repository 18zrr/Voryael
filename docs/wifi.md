# Native networking — Voryael v0.7.1 — Pulsar

**[DONE] Use VirtIO-Net, E1000 or E1000e for a QEMU VM.** A host connected
over Wi-Fi can share that uplink through NAT. The guest sees an Ethernet
controller and needs no access to the host radio.

**[PARTIAL] The native Intel station driver is experimental.** Its first
target is the Dell Precision 5570 AX211. Station protocol tests and
firmware parsing pass on the build host. No physical adapter has yet
reported ALIVE, scanned, associated or transferred traffic under Voryael.

The driver checks the PCI endpoint and DMA ownership before servicing
commands or sending packets. A transport fault invalidates simultaneous
replies. After a confirmed stop, the next scan starts the firmware again.
If stop or PCI drain cannot be confirmed, backing stays reserved and the
radio requires a restart. Automatic reconnect delays are 1, 2, 4, 8 and
16 seconds; choosing a new station resets the budget. Turn Wi-Fi off
before using `suspend`. The [host checks](overhaul-progress.md#foreground-and-wireless-allocation)
exercise packet handling, memory refusal and profile format compatibility.

## Setup and desktop

1. The installer starts Ethernet and DHCP automatically. Review the
   assigned address on **Network**. All installation files are local.
   **Continue offline** or **Disconnect and continue offline** disables
   both transports. Use `-nic none` for an installation with no NIC.
2. To try the radio, select **Wi-Fi → Scan / refresh**. Choose an entry
   or **Hidden network** and supply the exact SSID and security mode.
   Scanning and association are asynchronous. A Wi-Fi association and an
   assigned IP address are separate events.
3. Optional: while associated, choose **Options → Transfer to first user**.
   Choose and confirm a separate 12–64 character passphrase. **Remove
   transfer** cancels the selection. Check the choice at final review.
   On first boot use that passphrase to import, or Esc to skip. The
   installed system's automatic Ethernet preference is separate.
4. On the installed desktop open **Control Center** and select the
   connection status (for example **Ethernet connected**). The first
   account can change interface policy. Each account can join a network
   and explicitly **Save current**, **Use saved** or **Forget** by SSID.
   The last saved profile is tried on login. Disconnect cancels retries;
   forget removes the saved entry. See the [desktop guide](desktop_manual.md#network-and-internet)
   and [console commands](terminal_manual.md).

Profile storage is limited to eight entries in `wifi.profiles` on the
current private volume. XChaCha20-Poly1305 authenticates the file with a
fresh 24-byte nonce, a domain-specific Argon2id key and authenticated
context. The verifier on disk is not the encryption key. The optional
`VWT1` transfer has a separate salt, passphrase and context. Enrollment
clears the pending envelope before publishing the ready record, then
reseals the imported profile on the first private volume. A crash or
save error between publication and resealing can require re-entry. This
does not provide volume encryption or secure deletion of old blocks.
The profile key is dropped at lock; an active wireless session can retain
its own keys. Applications get no key, PCI, EAPOL or radio-control ABI.

## Ethernet and virtual machines

For QEMU add `-nic user,model=virtio-net-pci -rtc base=utc` to the
[installer example](../README.md#install-voryael). Use `-cpu host` with
KVM or `-cpu max` with TCG to expose RDRAND. For libvirt choose a NIC
on the NAT network and model `virtio`. A bridge must supply its own DHCP
or static settings. For host-only access, assign unique addresses on the
same LAN, e.g. `net static 0 192.168.77.2/24 0.0.0.0 0.0.0.0`. All three
main models passed guest-to-guest IPv4 and host-only IPv4 and IPv6
link-local checks across an isolated TAP bridge. A physical LAN uplink
was not used for this test.

| Model | Evidence and limits |
|---|---|
| VirtIO-Net `1af4:1000/1041` | [DONE] QEMU modern split rings, including transitional devices with modern capabilities. Legacy-only PCI is unsupported. |
| E1000 `8086:100e`, E1000e `8086:10d3` | [DONE] QEMU 82540EM and 82574L. Also E1000e under TCG. Physical Ethernet [UNTESTED]. |
| E1000 `8086:100c/100f/1004` | [DONE] QEMU 82544GC and 82545EM DHCP, ping and link cycling. 82543GC [UNTESTED]. |
| VMware VMXNET3 `15ad:07b0` | [TODO] No RustOS implementation found. Its independent command and completion queues need another driver. QEMU verifies the unsupported-device diagnostic and absence of a false lease. Choose E1000e where offered. |
| VM front ends | [PARTIAL] GNOME Boxes Flatpak's bundled QEMU 7.2.0/KVM backend passed VirtIO-Net. Boxes GUI, Virt-Manager, VirtualBox and VMware [UNTESTED]. For VirtualBox try Intel PRO/1000 MT Desktop. |

`kernel/src/net.rs` probes each supported Ethernet function and can
register one wireless station. Driver storage, metadata and infrastructure
buffers are reserved before enabling DMA. `net list` shows the admitted TCP
and DNS limits and socket metadata bytes. Each interface owns a smoltcp 0.12 stack,
DHCP, IPv4 route, DNS, IPv6 link-local address and counters. Longest
directly connected prefix wins; among usable default routes the initial
priorities are VirtIO 90, E1000e 80, E1000 70 and Wi-Fi 50. Ties use NIC
order. Use `net priority ID N` to override. Link or address loss invalidates
affected TCP and DNS state. Reopen connected streams after failover.
No routed IPv6, SLAAC service or application IPv6 sockets are offered.

## Intel hardware and firmware

The [RustOS port and license ledger](../LICENSES/RustOS.md) records
revision `13da1511b819006b231795f96184be3968767b49`. The Gen3 transport,
MVM builders, firmware parsers and `wlan` station library are native Rust.
Voryael supplies its own PCI, MMIO, contiguous DMA, synchronization, time,
entropy, logging, interface management and account integration. The Linux
[v6.17 firmware interface definitions](https://github.com/torvalds/linux/tree/v6.17/drivers/net/wireless/intel/iwlwifi/fw/api)
were a layout reference. The driver has no LinuxKPI or Linux runtime.

| Family | Selection and qualification |
|---|---|
| AX211 | [PARTIAL] Preferred `8086:51f0`, subsystem `8086:4090`, revision 01 on the Dell. Selection tested with the observed MAC/RF IDs. Integrated MAC `0x37` or `0x43`, GF RF `0x10d`, SO/GF runtime and matching PNVM. Device operation [UNTESTED]. |
| AX210 | [UNTESTED] Discrete `8086:2725`, MAC `0x42`, GF RF `0x10d`, TY/GF runtime and matching PNVM. |
| AX201 | [PARTIAL] Only integrated SO `0x37` with HR `0x10a/0x10c`, SO/HR runtime, no GF PNVM or 6 GHz. Earlier Qu variants including `06f0/a0f0` are inventory only. |
| AX200, AC 8265/9260/9560 | [TODO] Separate generations and firmware interfaces. AX200 `2723` API 77 boot file inspection does not start DMA. |
| AX411 | [TODO] Concurrent dual-band GF (RF bit 28) and GF4 are rejected. Sharing a CNVi PCI ID is insufficient. |
| BE200/BE201, Ma/BZ | [TODO] Newer platforms and RF/firmware requirements, including FM radios. Inventory only; no Wi-Fi 7 or MLO path. |

The Dell's host driver reports MAC revision `0x370` and RF ID `0x2010d000`.
Passing those values to the Voryael selector chose `so-a0-gf-a0-72` and
the long-latency SoC configuration. The host itself uses API 89. Matching
these IDs does not check the SKU returned by ALIVE or load a runtime onto
the device. See `target/network/evidence/{platform13,host-radio13,host-selection13}.log`.

The three unmodified Intel API 72 runtimes and two matching PNVM images
are embedded in both kernels. [Build-time SHA-256 pins](../drivers/network/wlan/build.rs)
cover all five files and the [separate Intel license](../boot/firmware/LICENCE.iwlwifi_firmware).
The PNVM files have local `-72` suffixes to distinguish them from the
previous AX211 module. The existing **API 89 + PNVM present** message
reports boot-file intake only. Never substitute firmware by marketing name.

Activation restores D0, validates BAR, MAC/RF and a unicast address,
checks the runtime and command table, and sets up the loader, scratch
data, rings and firmware sections. SoC configuration v2 uses the PCI
platform's crystal stabilization time and LTR delay: 12,000/2,500 µs
for `51f0`, `51f1`, `54f0` and `7a70`; 500/200 µs for `7af0` and
`7f70`; 500 µs with no integrated LTR delay for discrete `2725`.
These are configured values, not measurements on the host adapter.
The BSP processes notifications and
bounded queues; MSI vector 82 signals progress when available, otherwise
the BSP polls. ALIVE v6, the matching GF SKU/PNVM, NVM v4, valid antennas,
MCC v5/v6 and a usable channel are prerequisites for registration.
Management TX for association requires a successful matching session
start notification. Firmware failure triggers DMA stop, reset and bounded
retry. Radio-off clears the requested connection and stops the device.

Scanning uses received beacons/probe responses, bounded to 128 BSSIDs
and 120 seconds. Directed SSID probes support hidden networks. The
station selects the requested security mode: open, WPA2-Personal or
WPA3-Personal with SAE. WEP, enterprise authentication and AP mode are
unsupported. The station checks peer identity, association, EAPOL,
replay and required key installation before admitting protected data.
Receive processing accounts for HT Control before locating the data
payload. For hardware-split A-MSDUs, Intel subframe indices start at
one; subsequent indices must be consecutive with the same sequence,
packet number, key and TID. A malformed software aggregate is discarded
as a unit.
PMF and rekey interoperability still need real APs. `drivers/network/src/wpa2.rs`
is the earlier standalone test implementation, separate from this path.

HT, VHT (Wi-Fi 5) and HE (Wi-Fi 6/6E) capabilities are limited by NVM,
firmware, peer and channel data. The driver requires valid active channels,
checks all 20 MHz components for wider operation and excludes DFS,
indoor-only and AFC-flagged channels. The firmware's binary zero country
code is treated as world domain `00` with its original channel flags.
6 GHz requires HE, very-low-power (VLP) client permission and a VLP AP
whose advertised primary and center channels match the received channel.
WPA3-Personal must advertise SAE hash-to-element and require protected
management frames; PSK transition mode is refused on this band. Preferred
channels and Reduced Neighbor Reports inform scanning. These checks may leave no usable 6 GHz
channels. No jurisdiction, band, width or rate is physically qualified.
Diagnostic Limine options can reduce features: `iwlwifi.width=20`,
`iwlwifi.mode=ht`, `iwlwifi.6ghz=off`, `iwlwifi.agg=off`, `iwlwifi.rxbuf=4k`.

## Troubleshooting

Open the system console with **Super+Enter** for these commands.

- **No interface:** check `pci`, `net` and `[net]` serial diagnostics. A
  VM's wireless host uplink does not expose a PCI radio. Select a supported
  NIC, enable its virtual cable and check the installed Ethernet preference.
- **Link but no lease:** check for a DHCP server. Try `net dhcp 0`, then
  `net list`. On QEMU default user NAT test `ping 10.0.2.2`. Some NAT
  networks filter external ICMP and traceroute; test DNS and HTTPS separately.
- **Browser:** `nslookup example.com`, `date`, then `https example.com`.
  Correct the UTC clock or trust configuration if validation fails. Servo
  uses guest entropy, AWS-LC and bundled WebPKI roots. [Updater](updater.md)
  independently verifies signed packages. The default ISO has no production
  repository URL or public signing root configured.
- **Radio:** compare `wifi status` and `[iwlwifi]` logs. Check hardware
  RF-kill, MAC/RF identity, ALIVE, PNVM, NVM, country, scan and session
  errors in order. `wifi off` then `wifi scan` requests a new start.
  `wifi power on` requests firmware power saving; `wifi power off` restores
  full power. ACPI shutdown/restart exist; OS sleep/resume does not.
  Do not put passwords in command strings. Redact network identifiers
  from diagnostic output before sharing it.

## Reproduction

Use the [installed fixture](filesystem-overhaul-progress.md#reproduction)
from `tools/test_installer.py` with the test account and automatic
Ethernet enabled. Use a new work directory for each run. Host tools include
QEMU/KVM, Pillow, mtools, pycdlib, e2fsprogs, OpenSSL with Argon2id and
libsodium for the independent encrypted-transfer check.

```sh
cargo test --locked -p wlan
iso=voryael-v0.7.1-pulsar-x86_64-installer.iso
out=target/network/recheck
python3 tools/test_network.py "$disk" "$out/nat"
python3 tools/test_network.py "$disk" "$out/dual" --failover
python3 tools/test_network.py "$disk" "$out/local" --isolated
python3 tools/test_network_bridge.py "$disk" "$out/bridge"
python3 tools/test_network_policy.py "$disk" "$out/policy"
python3 tools/test_browser_failover.py "$disk" "$out/browser-failover"
python3 tools/test_network.py "$disk" "$out/other" --models e1000-82544gc e1000-82545em vmxnet3
python3 tools/test_network.py "$disk" "$out/setup" --installer "$iso"
python3 tools/test_network.py "$disk" "$out/profile" --profiles "$iso"
python3 tools/test_network.py "$disk" "$out/pkg" --packages
```

The bridge check uses unprivileged user/network namespaces, TAP, `ip`
and `ping` on the test host. The policy check needs the two-account fixture
(`alice`, `blair`), KVM or `--tcg` and a working upstream DNS resolver. It checks a
header-only packet capture at the login prompt, ordinary use by the second
account, refusal of owner-only interface changes, and recovery after a DNS
timeout and link loss during resolution. It runs on a snapshot.
The installed Browser failover test uses two independent QEMU NAT
networks, a loopback HTTP server and a packet capture on each NIC.
It drops VirtIO during a request, verifies a new page over E1000e and
checks that the next page uses VirtIO after its lease returns.

Use a separate `native-run` **QA kernel** for
`--transfer --kernel "$kernel" --transfer-mib 8 --bursts 24 --require-bursts`.
The helper boots a private disk copy with `net-echo`. This flag enables
the diagnostic listeners only on non-account builds. Ordinary boots omit
the sockets and their buffers. `net list` shows the listener state when
active, byte and drop counters, and batched RX/TX queue notifications.
Each UDP echo queue holds up to 16 datagrams and 24,576 bytes. The
test checks eight-datagram bursts and a deterministic TCP byte stream.
VirtIO-Net MSI-X and E1000E MSI use vector 83 to request deferred service;
E1000 and VirtIO-Net with `vectors=0` exercise the polling fallback.
See the [QEMU transfer results](overhaul-progress.md#ethernet-transfers).

For `--external` or `--tls` pass `--kernel "$kernel" --bundle
"$(python3 tools/test_stylo_port.py --bundle-path)"`. Only the controlled
certificate fixture receives its test CA. See the [measurements and
verification record](overhaul-progress.md#stage-pulsar-native-networking).

**[BLOCKED] Physical acceptance:** `0000:00:14.3` carries the host default
route and group 12 has no available VFIO node. Use a dedicated Voryael boot
or a separately assigned adapter. Capture PCI/CSR and firmware diagnostics,
check RF-kill and local channel permissions, then compare scan results
against a known AP. Disable Ethernet. Test open, WPA2 and SAE separately,
including wrong passwords, hidden SSID, protected management frames,
group rekey, bidirectional traffic, DHCP renewal, DNS and verified HTTPS.
Cycle the AP, radio and power policy, then test installer transfer, login,
forget and logout. Repeat for each chipset and supported band.

## Historical anyOS review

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

## Historical boot modules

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

### Historical discovery verification

`python3 tools/test_wifi_discovery.py voryael-v0.6.0-eclipse-x86_64-live.iso` uses the packaged kernel,
firmware and bootloader for three QEMU boots. It checks missing firmware, a
truncated record, the packaged image digest, PCI discovery behind a bridge at
function 1, and reaching the terminal without a recognized radio. It needs
QEMU, Pillow and pycdlib. It does not simulate an access point.

### Bluetooth

On the desktop, Settings → Devices and `ble` show USB HCI status. On a
single responsive Bluetooth 5+ controller, `ble scan` and the scan button
request a five-second **passive** 1M PHY scan. The result is a count of
well-formed extended advertising reports, not a list of unique devices.
No names, addresses, keys or advertising payloads are saved. There is no
ACL transport, Intel cold firmware loader, pairing, trusted device list,
classic HID or audio profile. This path has protocol tests but no physical
controller result.
See the [stage ledger](overhaul-progress.md#stage-wireless-and-bluetooth)
for pins, test results and outstanding hardware gates.
