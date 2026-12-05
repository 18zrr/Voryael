//! Intel PRO/1000 (e1000) driver: descriptor rings, EEPROM MAC and frame TX/RX.

use crate::diagnostics;
use crate::pci;

const CTRL: usize = 0x0000;
const STATUS: usize = 0x0008;
const EERD: usize = 0x0014;
const RXCTRL: usize = 0x0100;
const TXCTRL: usize = 0x0400;
const RDBAL: usize = 0x2800;
const RDBAH: usize = 0x2804;
const RDLEN: usize = 0x2808;
const RDH: usize = 0x2810;
const RDT: usize = 0x2818;
const TDBAL: usize = 0x3800;
const TDBAH: usize = 0x3804;
const TDLEN: usize = 0x3808;
const TDH: usize = 0x3810;
const TDT: usize = 0x3818;

const RX_COUNT: usize = 32;
const TX_COUNT: usize = 8;
const FRAME_SIZE: usize = 2048;

#[repr(C, align(16))]
#[derive(Clone, Copy)]
struct RxDescriptor {
    address: u64,
    length: u16,
    checksum: u16,
    status: u8,
    errors: u8,
}

#[repr(C, align(16))]
#[derive(Clone, Copy)]
struct TxDescriptor {
    address: u64,
    length: u16,
    cso: u8,
    command: u8,
    status: u8,
    css: u8,
}

#[repr(C, align(128))]
struct RxRing([RxDescriptor; RX_COUNT]);
#[repr(C, align(128))]
struct TxRing([TxDescriptor; TX_COUNT]);
#[repr(C, align(2048))]
struct RxBuffers([[u8; FRAME_SIZE]; RX_COUNT]);
#[repr(C, align(2048))]
struct TxBuffers([[u8; FRAME_SIZE]; TX_COUNT]);

static mut RX_RING: RxRing = RxRing(
    [RxDescriptor { address: 0, length: 0, checksum: 0, status: 0, errors: 0 }; RX_COUNT]);
static mut TX_RING: TxRing = TxRing(
    [TxDescriptor { address: 0, length: 0, cso: 0, command: 0, status: 0, css: 0 }; TX_COUNT]);
static mut RX_DATA: RxBuffers = RxBuffers([[0; FRAME_SIZE]; RX_COUNT]);
static mut TX_DATA: TxBuffers = TxBuffers([[0; FRAME_SIZE]; TX_COUNT]);

struct Controller {
    mmio: usize,
    #[allow(dead_code)]
    mac: [u8; 6],
}

impl Controller {
    unsafe fn read(&self, offset: usize) -> u32 {
        core::ptr::read_volatile((self.mmio + offset) as *const u32)
    }

    unsafe fn write(&self, offset: usize, value: u32) {
        core::ptr::write_volatile((self.mmio + offset) as *mut u32, value);
    }

    unsafe fn eeprom_read(&self, address: u8) -> u16 {
        self.write(EERD, ((address as u32) << 8) | 1);
        for _ in 0..100_000 {
            if self.read(EERD) & (1 << 4) != 0 {
                break;
            }
            core::hint::spin_loop();
        }
        (self.read(EERD) >> 16) as u16
    }

    fn physical(address: usize) -> u64 {
        crate::limine::physical(address)
    }

    /// Reset the controller and program both descriptor rings.
    #[allow(static_mut_refs)]
    unsafe fn setup(&self) {
        // Software reset (CTRL.RST) then wait for self-clear.
        self.write(CTRL, self.read(CTRL) | (1 << 26));
        for _ in 0..100_000 {
            if self.read(CTRL) & (1 << 26) == 0 {
                break;
            }
            core::hint::spin_loop();
        }

        // Receive ring.
        for index in 0..RX_COUNT {
            let descriptor = core::ptr::addr_of_mut!(RX_RING.0[index]);
            let data = core::ptr::addr_of_mut!(RX_DATA.0[index]);
            (*descriptor).address = Self::physical(data as usize);
            (*descriptor).length = FRAME_SIZE as u16;
            (*descriptor).status = 0;
        }
        let rx_phys = Self::physical(RX_RING.0.as_ptr() as usize);
        self.write(RDBAL, rx_phys as u32);
        self.write(RDBAH, (rx_phys >> 32) as u32);
        self.write(RDLEN, (RX_COUNT * 16) as u32);
        self.write(RDH, 0);
        self.write(RDT, (RX_COUNT - 1) as u32);
        self.write(CTRL, self.read(CTRL) | (1 << 6)); // Set link up
        self.write(0x5400, u32::from_le_bytes(self.mac[..4].try_into().unwrap()));
        self.write(0x5404, (1 << 31) | u16::from_le_bytes([self.mac[4], self.mac[5]]) as u32);
        self.write(RXCTRL, (1 << 1) | (1 << 15) | (1 << 26)); // EN, broadcast, strip CRC

        // Transmit ring.
        for index in 0..TX_COUNT {
            let descriptor = core::ptr::addr_of_mut!(TX_RING.0[index]);
            (*descriptor).status = 0;
            (*descriptor).command = 0;
        }
        let tx_phys = Self::physical(TX_RING.0.as_ptr() as usize);
        self.write(TDBAL, tx_phys as u32);
        self.write(TDBAH, (tx_phys >> 32) as u32);
        self.write(TDLEN, (TX_COUNT * 16) as u32);
        self.write(TDH, 0);
        self.write(TDT, 0);
        self.write(0x410, 10 | (8 << 10) | (6 << 20)); // TIPG
        self.write(TXCTRL, (1 << 1) | (1 << 3) | (15 << 4) | (64 << 12));
    }

    /// Transmit one Ethernet frame. Returns the ring index used.
    unsafe fn transmit(&self, frame: &[u8], mac: [u8; 6]) -> usize {
        let descriptor_index = (self.read(TDT) as usize) % TX_COUNT;

        // Build a minimal Ethernet header if the caller did not provide one.
        let mut frame_buffer = [0u8; FRAME_SIZE];
        if frame.len() >= 14 {
            frame_buffer[..frame.len()].copy_from_slice(frame);
        } else {
            let payload = frame;
            frame_buffer[0..6].copy_from_slice(&[0xFF; 6]);
            frame_buffer[6..12].copy_from_slice(&mac);
            frame_buffer[12..14].copy_from_slice(&[0x08, 0x06]);
            frame_buffer[14..14 + payload.len()].copy_from_slice(payload);
        }

        let length = if frame.len() >= 14 { frame.len() } else { frame.len() + 14 };
        let data_ptr = TX_DATA.0[descriptor_index].as_mut_ptr();
        core::ptr::copy_nonoverlapping(frame_buffer.as_ptr(), data_ptr, length);

        let descriptor = core::ptr::addr_of_mut!(TX_RING.0[descriptor_index]);
        (*descriptor).address = Self::physical(TX_DATA.0[descriptor_index].as_ptr() as usize);
        (*descriptor).length = length as u16;
        (*descriptor).cso = 0;
        (*descriptor).css = 0;
        (*descriptor).command = (1 << 0) | (1 << 3); // EOP | report status
        (*descriptor).status = 0;

        core::sync::atomic::fence(core::sync::atomic::Ordering::SeqCst);
        self.write(TDT, ((descriptor_index + 1) % TX_COUNT) as u32);
        descriptor_index
    }

    // RX head belongs to hardware. Software consumes the descriptor after
    // its last returned tail, copying before handing ownership back to DMA.
    unsafe fn receive(&self, out: &mut [u8]) -> Option<usize> {
        let index = (self.read(RDT) as usize + 1) % RX_COUNT;
        let p = core::ptr::addr_of_mut!(RX_RING.0[index]);
        let status = core::ptr::read_volatile(core::ptr::addr_of!((*p).status));
        if status & 1 == 0 { return None; }
        core::sync::atomic::fence(core::sync::atomic::Ordering::Acquire);
        let desc = core::ptr::read_volatile(p);
        let n = desc.length as usize;
        let valid = status & 2 != 0 && desc.errors == 0 && n <= FRAME_SIZE && n <= out.len();
        if valid { core::ptr::copy_nonoverlapping(RX_DATA.0[index].as_ptr(), out.as_mut_ptr(), n); }
        core::ptr::write_volatile(core::ptr::addr_of_mut!((*p).status), 0);
        core::sync::atomic::fence(core::sync::atomic::Ordering::Release);
        self.write(RDT, index as u32);
        valid.then_some(n)
    }
}

static mut CONTROLLER: Option<Controller> = None;

#[allow(static_mut_refs)]
pub fn receive(buf: &mut [u8]) -> Option<usize> {
    unsafe { CONTROLLER.as_ref()?.receive(buf) }
}

#[allow(static_mut_refs)]
pub fn tx_ready() -> bool {
    unsafe { CONTROLLER.as_ref().is_some_and(|c| (c.read(TDT) as usize + 1) % TX_COUNT != c.read(TDH) as usize) }
}

/// Return this controller's MAC address.
#[allow(static_mut_refs)]
pub fn mac() -> [u8; 6] {
    unsafe { CONTROLLER.as_ref().map(|controller| controller.mac).unwrap_or([0; 6]) }
}

/// Return the current link status (STATUS.LU, bit 1).
#[allow(static_mut_refs)]
pub fn link_up() -> bool {
    unsafe { CONTROLLER.as_ref().map(|controller| controller.read(STATUS) & 0x2 != 0).unwrap_or(false) }
}

/// Send a raw Ethernet frame.
#[allow(static_mut_refs)]
pub fn send_frame(frame: &[u8]) -> Result<usize, &'static str> {
    let controller = unsafe { CONTROLLER.as_ref() }.ok_or("no e1000 controller")?;
    if frame.len() > 2048 {
        return Err("frame too large");
    }
    Ok(unsafe { controller.transmit(frame, controller.mac) })
}

/// Find, initialise and test the first e1000 controller.
pub fn init() {
    for slot in 0..32u8 {
        let ids = pci::read(0, slot, 0, 0);
        if ids & 0xFFFF != 0x8086 || (ids >> 16) != 0x100E {
            continue;
        }

        let command = pci::read(0, slot, 0, 4);
        pci::write(0, slot, 0, 4, command | 0x06); // memory + bus master
        let bar0 = pci::read(0, slot, 0, 0x10) & 0xFFFF_FFF0;
        if bar0 == 0 || bar0 >= 0xFFF0_0000 {
            diagnostics::debug("[e1000] unsupported BAR0; skipping");
            return;
        }

        let mut controller = Controller {
            mmio: bar0 as usize,
            mac: [0; 6],
        };
        unsafe {
            let low = controller.eeprom_read(0);
            let mid = controller.eeprom_read(1);
            let high = controller.eeprom_read(2);
            let mut mac = [0u8; 6];
            mac[0] = low as u8;
            mac[1] = (low >> 8) as u8;
            mac[2] = mid as u8;
            mac[3] = (mid >> 8) as u8;
            mac[4] = high as u8;
            mac[5] = (high >> 8) as u8;
            let status = controller.read(STATUS);
            controller.mac = mac;
            controller.setup();

            diagnostics::puts("[e1000] mmio=");
            diagnostics::put_hex(bar0 as u64);
            diagnostics::puts(" mac=");
            for byte in mac {
                diagnostics::put_hex(byte as u64);
                diagnostics::putc(b' ');
            }
            diagnostics::puts(" link=");
            diagnostics::puts(if status & 0x2 != 0 { "up" } else { "down" });
            diagnostics::puts(" tdt=");
            diagnostics::put_hex(controller.read(TDT) as u64);
            diagnostics::puts("\n");

            CONTROLLER = Some(Controller { mmio: bar0 as usize, mac });
        }
        return;
    }

    diagnostics::debug("[e1000] no controller found");
}
