//! Per-function Voryael PRO/1000 rings with RustOS 8254x/82574L initialization.
//! SPDX-License-Identifier: GPL-2.0-or-later
use crate::{
    net::NetDevice,
    pci::{
        device::{wait, Bar, Function, Result},
        dma::DmaBuffer,
    },
};
use core::sync::atomic::{fence, Ordering};

const CTRL: usize = 0;
const STATUS: usize = 8;
const EERD: usize = 0x14;
const RCTL: usize = 0x100;
const TCTL: usize = 0x400;
const RDT: usize = 0x2818;
const TDT: usize = 0x3818;
const MTA: usize = 0x5200;
const N: usize = 128;
const BUF: usize = 2048;

struct Ring {
    descriptors: DmaBuffer,
    packets: DmaBuffer,
    next: usize,
}
impl Ring {
    fn new(dev: Function) -> Result<Self> {
        let descriptors = DmaBuffer::for_device(dev, N * 16).ok_or("no descriptor memory")?;
        let packets = DmaBuffer::for_device(dev, N * BUF).ok_or("no packet memory")?;
        for i in 0..N {
            descriptors.write(i * 16, packets.phys() + (i * BUF) as u64);
        }
        Ok(Self {
            descriptors,
            packets,
            next: 0,
        })
    }
    fn configure(&self, bar: Bar, base: usize, tail: usize, express: bool) {
        bar.put64(base, self.descriptors.phys());
        bar.put(base + 8, (N * 16) as u32);
        bar.put(base + 16, 0);
        bar.put(base + 24, tail as u32);
        if express {
            bar.put(base + 40, bar.get(base + 40) | (3 << 24));
        }
    }
}

pub(crate) struct Controller {
    func: Function,
    bar: Bar,
    mac: [u8; 6],
    express: bool,
    rx: Ring,
    tx: Ring,
    clean: usize,
}

impl Controller {
    pub(crate) fn probe(func: Function, express: bool) -> Result<Self> {
        func.power_up()?;
        let bar = func.ethernet_bar()?;
        if !bar.contains(0, 0x5408) {
            return Err("short e1000 BAR");
        }
        func.enable();
        bar.put(0xd8, u32::MAX);
        bar.put(RCTL, 0);
        bar.put(TCTL, 1 << 3);
        bar.put(CTRL, bar.get(CTRL) | (1 << 26));
        wait(10, || bar.get(CTRL) & (1 << 26) == 0)?;
        bar.put(0xd8, u32::MAX);
        let _ = bar.get(0xc0);
        if express {
            bar.put(0x18, bar.get(0x18) | (1 << 28));
        }
        let low = bar.get(0x5400);
        let high = bar.get(0x5404);
        let mut mac = [0; 6];
        if high & (1 << 31) != 0 {
            mac[..4].copy_from_slice(&low.to_le_bytes());
            mac[4..].copy_from_slice(&high.to_le_bytes()[..2]);
        }
        if !crate::net::valid_mac(mac) {
            let (shift, done) = if express { (2, 2) } else { (8, 16) };
            for i in 0..3 {
                bar.put(EERD, 1 | ((i as u32) << shift));
                wait(3, || bar.get(EERD) & done != 0)?;
                mac[i * 2..i * 2 + 2].copy_from_slice(&bar.get(EERD).to_le_bytes()[2..]);
            }
        }
        if !crate::net::valid_mac(mac) {
            return Err("invalid NVM address");
        }
        bar.put(0x5400, u32::from_le_bytes(mac[..4].try_into().unwrap()));
        bar.put(
            0x5404,
            (1 << 31) | u16::from_le_bytes([mac[4], mac[5]]) as u32,
        );
        // RCTL.MO=0 hashes bits 47:36. Accept IPv6 all-nodes (33:33:00:00:00:01)
        // and the EUI-64 link-local address's solicited-node group
        // (33:33:ff:xx:xx:xx) without enabling multicast promiscuity.
        let mut multicast = [0u32; 128];
        for suffix in [[0, 1], [mac[4], mac[5]]] {
            let hash = usize::from(u16::from_le_bytes(suffix) >> 4);
            multicast[hash / 32] |= 1 << (hash % 32);
        }
        for (i, bits) in multicast.into_iter().enumerate() {
            bar.put(MTA + i * 4, bits);
        }
        bar.put(CTRL, (bar.get(CTRL) | 0x60) & !0x88);
        let rx = Ring::new(func)?;
        let tx = Ring::new(func)?;
        rx.configure(bar, 0x2800, N - 1, express);
        tx.configure(bar, 0x3800, 0, express);
        bar.put(0x410, 10 | (8 << 10) | (6 << 20));
        bar.put(TCTL, (1 << 1) | (1 << 3) | (15 << 4) | (63 << 12));
        bar.put(RCTL, (1 << 1) | (1 << 15) | (1 << 26));
        Ok(Self {
            func,
            bar,
            mac,
            express,
            rx,
            tx,
            clean: 0,
        })
    }
}

impl NetDevice for Controller {
    fn driver(&self) -> &'static str {
        if self.express {
            "e1000e"
        } else {
            "e1000"
        }
    }
    fn mac(&self) -> [u8; 6] {
        self.mac
    }
    fn link_up(&self) -> bool {
        self.bar.get(STATUS) & 2 != 0
    }
    fn tx_ready(&mut self) -> bool {
        while self.clean != self.tx.next
            && self.tx.descriptors.read::<u8>(16 * self.clean + 12) & 1 != 0
        {
            fence(Ordering::Acquire);
            self.clean = (self.clean + 1) % N;
        }
        (self.tx.next + 1) % N != self.clean
    }
    fn transmit(&mut self, frame: &[u8]) -> bool {
        if !(14..=1514).contains(&frame.len()) || !self.tx_ready() {
            return false;
        }
        let i = self.tx.next;
        self.tx.packets.store(i * BUF, frame);
        // EOP, insert FCS, report status. Hardware returns ownership via DD.
        self.tx
            .descriptors
            .write::<u64>(i * 16 + 8, frame.len() as u64 | (0x0b << 24));
        fence(Ordering::Release);
        self.tx.next = (i + 1) % N;
        self.bar.put(TDT, self.tx.next as u32);
        true
    }
    fn receive(&mut self, out: &mut [u8]) -> Option<usize> {
        let i = self.rx.next;
        let d = i * 16;
        let status = self.rx.descriptors.read::<u8>(d + 12);
        if status & 1 == 0 {
            return None;
        }
        fence(Ordering::Acquire);
        let n = self.rx.descriptors.read::<u16>(d + 8) as usize;
        let valid = status & 2 != 0
            && self.rx.descriptors.read::<u8>(d + 13) == 0
            && (14..=out.len().min(BUF)).contains(&n);
        if valid {
            self.rx.packets.load(i * BUF, &mut out[..n])
        }
        self.rx.descriptors.write::<u64>(d + 8, 0);
        fence(Ordering::Release);
        self.rx.next = (i + 1) % N;
        self.bar.put(RDT, i as u32);
        valid.then_some(n)
    }
    fn shutdown(&mut self) {
        self.bar.put(RCTL, 0);
        self.bar.put(TCTL, 0);
        self.func.stop_dma();
    }
}
