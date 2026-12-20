//! Coherent CMOS wall-clock snapshots. Firmware time is used as supplied;
//! there is no timezone database or network clock synchronization.
use crate::io::{inb, outb};
use core::sync::atomic::{AtomicU8, Ordering::Relaxed};
static ZONE: AtomicU8 = AtomicU8::new(12);
static REGION: AtomicU8 = AtomicU8::new(0);
static CLOCK: AtomicU8 = AtomicU8::new(0);

#[cfg(feature = "installed-system")]
pub(crate) fn configure(zone: u8, region: u8, clock: u8) {
    ZONE.store(zone.min(26), Relaxed);
    REGION.store(region, Relaxed);
    CLOCK.store(clock, Relaxed);
}
pub fn twelve_hour() -> bool {
    CLOCK.load(Relaxed) == 1
}
pub fn date(t: DateTime) -> alloc::string::String {
    match REGION.load(Relaxed) {
        1 => alloc::format!("{:02}/{:02}/{:04}", t.month, t.day, t.year),
        2 => alloc::format!("{:02}/{:02}/{:04}", t.day, t.month, t.year),
        _ => alloc::format!("{:04}-{:02}-{:02}", t.year, t.month, t.day),
    }
}
pub fn time(t: DateTime) -> alloc::string::String {
    if twelve_hour() {
        alloc::format!(
            "{:02}:{:02} {}",
            (t.hour + 11) % 12 + 1,
            t.minute,
            if t.hour < 12 { "AM" } else { "PM" }
        )
    } else {
        alloc::format!("{:02}:{:02}", t.hour, t.minute)
    }
}
pub(crate) fn month_days(year: u16, month: u8) -> u8 {
    match month {
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// Presentation only: TLS, filesystem and updater continue to use UTC.
pub fn local() -> Option<DateTime> {
    let mut t = now()?;
    let hour = i16::from(t.hour) + i16::from(ZONE.load(Relaxed)) - 12;
    t.hour = hour.rem_euclid(24) as u8;
    if hour < 0 {
        if t.day == 1 {
            if t.month == 1 {
                t.year = t.year.checked_sub(1)?;
                t.month = 12;
            } else {
                t.month -= 1;
            }
            t.day = month_days(t.year, t.month);
        } else {
            t.day -= 1;
        }
    } else if hour >= 24 {
        if t.day == month_days(t.year, t.month) {
            if t.month == 12 {
                t.year = t.year.checked_add(1)?;
                t.month = 1;
            } else {
                t.month += 1;
            }
            t.day = 1;
        } else {
            t.day += 1;
        }
    }
    Some(t)
}

fn register(index: u8) -> u8 {
    unsafe {
        outb(0x70, index | 0x80);
        let value = inb(0x71);
        outb(0x70, index); // Re-enable NMI after the access.
        value
    }
}

#[derive(Clone, Copy)]
pub struct DateTime {
    pub year: u16,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
}

fn sample() -> Option<[u8; 8]> {
    if register(0x0a) & 0x80 != 0 {
        return None;
    }
    let data = [
        register(0),
        register(2),
        register(4),
        register(7),
        register(8),
        register(9),
        register(0x32),
        register(0x0b),
    ];
    if register(0x0a) & 0x80 != 0 {
        None
    } else {
        Some(data)
    }
}

/// Return two matching snapshots or report an unavailable RTC.
pub fn now() -> Option<DateTime> {
    // The RTC update-in-progress window lasts hundreds of microseconds.
    // A fast VM can exhaust 100 reads inside the same window and spuriously
    // deny wall time to a newly launched process. Poll outside the paired
    // snapshot's interrupt guard, with a bound for missing/stuck hardware.
    for _ in 0..8192 {
        let pair = crate::interrupt::without_interrupts(|| {
            let a = sample()?;
            (sample() == Some(a)).then_some(a)
        });
        let Some(a) = pair else {
            core::hint::spin_loop();
            continue;
        };
        let decode = |v: u8| {
            if a[7] & 4 != 0 {
                v
            } else {
                (v & 15) + (v >> 4) * 10
            }
        };
        let mut hour = decode(a[2] & 0x7f);
        if a[7] & 2 == 0 {
            hour = hour % 12 + if a[2] & 0x80 != 0 { 12 } else { 0 };
        }
        // Conventional century register when present; otherwise CMOS
        // provides only two digits and this OS uses the 2000–2099 epoch.
        let century = decode(a[6]);
        let dt = DateTime {
            year: u16::from(if (19..=99).contains(&century) {
                century
            } else {
                20
            }) * 100
                + u16::from(decode(a[5])),
            month: decode(a[4]),
            day: decode(a[3]),
            hour,
            minute: decode(a[1]),
            second: decode(a[0]),
        };
        return ((1..=12).contains(&dt.month)
            && (1..=31).contains(&dt.day)
            && dt.hour < 24
            && dt.minute < 60
            && dt.second < 60)
            .then_some(dt);
    }
    None
}

/// UTC Unix time for certificate validity checks. Reject invalid calendar dates.
pub fn unix_seconds() -> Option<u64> {
    let dt = now()?;
    let year = u64::from(dt.year);
    if year < 1970 {
        return None;
    }
    let leaps = |y: u64| y / 4 - y / 100 + y / 400;
    let mut days = (year - 1970) * 365 + leaps(year - 1) - leaps(1969);
    let feb = 28 + (leaps(year) - leaps(year - 1)) as u8;
    let months = [31, feb, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    if dt.day > months[dt.month as usize - 1] {
        return None;
    }
    days += months[..dt.month as usize - 1]
        .iter()
        .map(|&n| u64::from(n))
        .sum::<u64>();
    Some(
        (days + u64::from(dt.day - 1)) * 86400
            + u64::from(dt.hour) * 3600
            + u64::from(dt.minute) * 60
            + u64::from(dt.second),
    )
}
