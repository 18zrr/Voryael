use super::*;
use crate::{smp::idle, task::{self, TASK_NAMES}};

const SAMPLES: usize = 60;

pub(super) fn pause_button(window: &Window) -> Rect {
    Rect::new(
        window.x + window.w as i32 - 118,
        window.y + TITLEBAR_H as i32 + 224,
        88,
        28,
    )
}

pub(super) struct Monitor {
    pub(super) paused: bool,
    last_sample: Option<u64>,
    previous: Option<([u64; TASK_NAMES.len()], (u64, u64))>,
    next: u64,
    cpu: [u8; SAMPLES],
    heap: [u8; SAMPLES],
    count: usize,
    share: [u8; TASK_NAMES.len()],
    live: [bool; TASK_NAMES.len()],
    pub(super) volume_kib: Option<(usize, usize)>,
    query: [u8; 24],
    query_len: usize,
    searching: bool,
}

impl Monitor {
    pub(super) fn latest_cpu(&self) -> Option<u8> {
        (self.count > 0).then_some(self.cpu[SAMPLES - 1])
    }
    fn reset_history(&mut self) {
        self.count = 0;
        self.previous = None;
        self.last_sample = None;
        self.share.fill(0);
        self.paused = false;
    }

    pub(super) const fn new() -> Self {
        Self {
            paused: false,
            last_sample: None,
            previous: None,
            next: 0,
            cpu: [0; SAMPLES],
            heap: [0; SAMPLES],
            count: 0,
            share: [0; TASK_NAMES.len()],
            live: [false; TASK_NAMES.len()],
            volume_kib: None,
            query: [0; 24],
            query_len: 0,
            searching: false,
        }
    }

    pub(super) fn toggle_pause(&mut self) {
        self.paused = !self.paused;
        self.previous = None; // Start a fresh accounting interval when sampling resumes.
    }

    pub(super) fn update(&mut self, now: u64, visible: bool, seconds: u8) -> bool {
        if self.paused {
            return false;
        }
        if !visible {
            self.previous = None;
            self.count = 0;
            self.last_sample = None;
            return false;
        }
        if self.previous.is_some() && now < self.next {
            return false;
        }
        self.next = now + u64::from(seconds) * 100;
        let (runtime, live) = task::accounting();
        let current = idle::bsp();
        self.live = live;
        self.volume_kib = crate::fs::volume(|fs| {
            let sb = fs.space()?;
            Ok((
                sb.free_blocks * sb.block_size / 1024,
                sb.total_blocks * sb.block_size / 1024,
            ))
        })
        .ok();
        if let Some((previous, before)) = self.previous.replace((runtime, current)) {
            let elapsed: [u64; TASK_NAMES.len()] =
                core::array::from_fn(|i| runtime[i].saturating_sub(previous[i]));
            let total: u64 = elapsed.iter().sum();
            if let Some(busy) = idle::busy(before, current).filter(|_| total > 0) {
                self.last_sample = Some(now);
                self.share = elapsed.map(|v| ((u128::from(v) * 100) / u128::from(total)) as u8);
                self.cpu.rotate_left(1);
                self.heap.rotate_left(1);
                self.cpu[SAMPLES - 1] = busy;
                self.heap[SAMPLES - 1] =
                    (crate::allocator::used() * 100 / crate::allocator::committed()).min(100) as u8;
                self.count = (self.count + 1).min(SAMPLES);
            }
        }
        true
    }
}

impl Wm {
    pub(super) fn draw_accounting(&self, frame: &mut [u32], window: &Window, y: i32) {
        let x = window.x + 16;
        let width = window.w.saturating_sub(32);
        let left = x + 14;
        let right = x + width as i32 - 14;
        let h = frame.len() / self.width;
        let m = &self.monitor;
        let title = if m.searching || m.query_len > 0 {
            "Find tasks:"
        } else if width < 420 {
            if self.prefs.sort_cpu {
                "Tasks   /   CPU"
            } else {
                "Tasks   /   ID"
            }
        } else {
            match (self.prefs.sort_cpu, self.prefs.sort_desc) {
                (false, false) => "ID ascending | S: column  D: direction",
                (false, true) => "ID descending | S: column  D: direction",
                (true, false) => "CPU ascending | S: column  D: direction",
                (true, true) => "CPU descending | S: column  D: direction",
            }
        };
        self.card(frame, x, y, width, 246, title);
        if m.query_len > 0 {
            draw_text(
                frame,
                self.width,
                h,
                left + 96,
                y + 12,
                right,
                core::str::from_utf8(&m.query[..m.query_len]).unwrap_or(""),
                self.colors.fg,
            );
        }
        let mut order: [usize; TASK_NAMES.len()] = core::array::from_fn(|i| i);
        if self.prefs.sort_cpu {
            order.sort_unstable_by(|&a, &b| {
                let cmp = m.share[a].cmp(&m.share[b]);
                (if self.prefs.sort_desc {
                    cmp.reverse()
                } else {
                    cmp
                })
                .then(a.cmp(&b))
            });
        } else if self.prefs.sort_desc {
            order.reverse();
        }
        let query = &m.query[..m.query_len];
        let visible = order.into_iter().filter(|&i| {
            query.is_empty()
                || TASK_NAMES[i]
                    .as_bytes()
                    .windows(query.len())
                    .any(|part| part.eq_ignore_ascii_case(query))
        });
        for (row, i) in visible.enumerate() {
            let name = TASK_NAMES[i];
            let mut value = TextBuffer::new();
            if !m.live[i] {
                value.push_str("Exited");
            } else if m.count == 0 {
                value.push_str("Sampling...");
            } else {
                value.push_dec(m.share[i] as u64);
                value.push_str("% of interval");
            }
            let mut label = TextBuffer::new();
            label.push_dec(i as u64 + 1);
            label.push_str("  ");
            label.push_str(name);
            self.monitor_row(
                frame,
                left,
                y + 40 + row as i32 * 22,
                right,
                label.as_str(),
                value.as_str(),
            );
        }
        for (row, (samples, label, color)) in [
            (&m.cpu, "CPU 0 busy", self.accent),
            (&m.heap, "Kernel heap", self.colors.good),
        ]
        .iter()
        .enumerate()
        {
            let gy = y + 112 + row as i32 * 48;
            draw_text(
                frame,
                self.width,
                h,
                left,
                gy,
                right,
                label,
                self.colors.muted,
            );
            if m.count != 0 {
                let mut value = TextBuffer::new();
                value.push_dec(samples[SAMPLES - 1] as u64);
                value.push(b'%');
                draw_text(
                    frame,
                    self.width,
                    h,
                    left,
                    gy + 19,
                    right,
                    value.as_str(),
                    self.colors.fg,
                );
            }
            let chart_x = left + 115;
            let chart_w = (right - chart_x).max(0) as usize;
            voryael_ui::chart::percentage_chart(
                frame,
                self.width,
                (chart_x, gy, chart_w, 34),
                &samples[SAMPLES - m.count..],
                SAMPLES,
                *color,
                self.colors.well,
            );
        }
        let r = pause_button(window);
        let mut stamp = TextBuffer::new();
        stamp.push_str("Last sample: ");
        if let Some(ticks) = m.last_sample {
            stamp.push_dec(ticks / 100);
            stamp.push_str(" s after boot");
        } else {
            stamp.push_str("pending");
        }
        draw_text(
            frame,
            self.width,
            h,
            left,
            r.y + 4,
            r.x - 4,
            stamp.as_str(),
            self.colors.muted,
        );
        draw_button(
            frame,
            self.width,
            h,
            &r,
            if m.paused { "Resume" } else { "Pause" },
            false,
            false,
            self.colors,
        );
        self.card(frame, x, y + 256, width, 122, "Mounted storage");
        let mut value = TextBuffer::new();
        if let Some((free, total)) = m.volume_kib {
            value.push_dec(free as u64);
            value.push_str(" / ");
            value.push_dec(total as u64);
            value.push_str(" KiB free");
        } else {
            value.push_str("Not mounted");
        }
        self.monitor_row(
            frame,
            left,
            y + 300,
            right,
            crate::fs::account_label(),
            value.as_str(),
        );
        let (read, written) = crate::block::sector_counts();
        let mut io = TextBuffer::new();
        io.push_dec(read);
        io.push_str(" / ");
        io.push_dec(written);
        self.monitor_row(
            frame,
            left,
            y + 330,
            right,
            "Sectors read / written",
            io.as_str(),
        );
        if let Some((free, total)) = m.volume_kib {
            let track = (right - left).max(0) as usize;
            rounded_rect(
                frame,
                self.width,
                h,
                left,
                y + 358,
                track,
                6,
                3,
                self.colors.well,
            );
            let used = track * total.saturating_sub(free) / total.max(1);
            rounded_rect(frame, self.width, h, left, y + 358, used, 6, 3, self.accent);
        }
    }
}

/// Handle task filtering and sorting only while the Monitor window has focus.
pub fn key(event: KeyEvent) -> bool {
    let mut wm = WM.lock();
    if !wm
        .top_visible()
        .and_then(|i| wm.windows[i])
        .is_some_and(|w| w.kind == WindowKind::Monitor)
    {
        return false;
    }
    let m = &mut wm.monitor;
    match event.key {
        Key::Char(b'f') if event.ctrl => {
            m.searching = true;
            m.query_len = 0;
        }
        Key::Escape if m.searching || m.query_len != 0 => {
            m.query_len = 0;
            m.searching = false;
        }
        Key::Enter if m.searching => m.searching = false,
        Key::Backspace if m.searching => m.query_len = m.query_len.saturating_sub(1),
        Key::Char(b @ 32..=126) if m.searching => {
            if m.query_len < m.query.len() {
                m.query[m.query_len] = b;
                m.query_len += 1;
            }
        }
        Key::Char(b' ') if !event.ctrl && !event.alt => {
            if !event.repeat {
                m.toggle_pause();
            }
        }
        Key::Char(b'r') if !event.ctrl && !event.alt => {
            if !event.repeat {
                m.reset_history();
            }
        }
        Key::Char(b's' | b'd') if !event.ctrl && !event.alt => {
            if !event.repeat {
                if event.key == Key::Char(b's') {
                    wm.prefs.sort_cpu = !wm.prefs.sort_cpu;
                    wm.prefs.sort_desc = wm.prefs.sort_cpu;
                } else {
                    wm.prefs.sort_desc = !wm.prefs.sort_desc;
                }
                wm.save_preferences();
            }
        }
        _ => return false,
    }
    invalidate();
    true
}
