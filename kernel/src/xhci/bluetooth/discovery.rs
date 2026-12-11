//! Bluetooth Core Vol 4 Part E. Pure command/event state; time is in PIT ticks.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Version,
    Idle,
    EventMask,
    LeMask,
    Parameters,
    Enable,
    Scanning,
    Done,
    Failed,
}

pub(crate) struct Discovery {
    phase: Phase,
    outstanding: bool,
    deadline: u64,
    pub(super) reports: u32,
}

impl Discovery {
    pub fn new() -> Self {
        Self {
            phase: Phase::Version,
            outstanding: false,
            deadline: 0,
            reports: 0,
        }
    }

    fn command(&self) -> Option<(u16, &'static [u8])> {
        Some(match self.phase {
            Phase::Version => (0x1001, &[]),
            // Command Complete/Status and LE Meta events; no ACL connections.
            Phase::EventMask => (0x0c01, &[0, 0x60, 0, 0, 0, 0, 0, 0x20]),
            // LE Extended Advertising Report and LE Scan Timeout.
            Phase::LeMask => (0x2001, &[0, 0x10, 1, 0, 0, 0, 0, 0]),
            // Passive 1M PHY, 10 ms window every 40 ms, all advertisers.
            Phase::Parameters => (0x2041, &[0, 0, 1, 0, 64, 0, 16, 0]),
            // Duplicate filtering, 5 s duration, no periodic restart.
            Phase::Enable => (0x2042, &[1, 1, 0xf4, 1, 0, 0]),
            _ => return None,
        })
    }

    pub fn next_command(&mut self, now: u64) -> Option<(u16, &'static [u8])> {
        if self.outstanding || self.phase == Phase::Scanning {
            if now >= self.deadline {
                self.fail();
            }
            return None;
        }
        let cmd = self.command()?;
        self.outstanding = true;
        self.deadline = now + 200;
        Some(cmd)
    }

    pub fn fail(&mut self) {
        self.phase = Phase::Failed;
        self.outstanding = false;
    }

    pub fn can_scan(&self) -> bool {
        matches!(self.phase, Phase::Idle | Phase::Done)
    }

    pub fn request(&mut self) -> Result<(), &'static str> {
        if !self.can_scan() {
            return Err(self.status());
        }
        self.reports = 0;
        self.phase = Phase::EventMask;
        Ok(())
    }

    pub fn status(&self) -> &'static str {
        match self.phase {
            Phase::Version => "Awaiting HCI version",
            Phase::Idle => "HCI ready; no pairing",
            Phase::EventMask | Phase::LeMask | Phase::Parameters | Phase::Enable => {
                "Starting passive scan"
            }
            Phase::Scanning => "Passive scan (5 s)",
            Phase::Done => "Passive scan ended",
            Phase::Failed => "HCI unavailable",
        }
    }

    pub fn event(&mut self, p: &[u8], now: u64) {
        if p.len() < 2 || usize::from(p[1]) + 2 != p.len() {
            return;
        }
        if self.phase == Phase::Scanning && p[0] == 0x3e {
            match p.get(2) {
                Some(0x11) if p.len() == 3 => self.phase = Phase::Done,
                Some(0x0d) if p.len() >= 4 => {
                    if let Some(n) = advertising_count(&p[3..]) {
                        self.reports = self.reports.saturating_add(n.into());
                    }
                }
                _ => {}
            }
            return;
        }
        let Some((opcode, _)) = self.command() else {
            return;
        };
        if !self.outstanding
            || p[0] != 0x0e
            || p.len() < 6
            || u16::from_le_bytes([p[3], p[4]]) != opcode
        {
            return;
        }
        self.outstanding = false;
        if p[5] != 0 || p[2] == 0 {
            self.fail();
            return;
        }
        self.phase = match self.phase {
            // Extended scan was introduced in Bluetooth 5.0 (version 9).
            Phase::Version if p.len() == 14 && p[6] >= 9 => Phase::Idle,
            Phase::EventMask if p.len() == 6 => Phase::LeMask,
            Phase::LeMask if p.len() == 6 => Phase::Parameters,
            Phase::Parameters if p.len() == 6 => Phase::Enable,
            Phase::Enable if p.len() == 6 => {
                self.deadline = now + 700;
                Phase::Scanning
            }
            _ => Phase::Failed,
        };
    }
}

fn advertising_count(data: &[u8]) -> Option<u8> {
    let (&count, mut reports) = data.split_first()?;
    for _ in 0..count {
        let len = usize::from(*reports.get(23)?);
        reports = reports.get(24 + len..)?;
    }
    reports.is_empty().then_some(count)
}
