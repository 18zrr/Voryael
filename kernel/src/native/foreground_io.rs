//! Foreground pipeline buffers and retryable command diagnostics.
use crate::sync::SpinLock;
use alloc::collections::VecDeque;
use triomphe::Arc;

pub(super) const CHUNK: usize = 4096;
pub(super) type Endpoint = Arc<SpinLock<Pipe>>;

#[derive(Default)]
pub(super) struct Pipe {
    pub queue: VecDeque<u8>,
    pub offset: usize,
    pub reader_closed: bool,
    pub writer_closed: bool,
}

impl Pipe {
    /// Reserve the whole queue before either stage can obtain an endpoint.
    pub(super) fn pair() -> Result<(Endpoint, Endpoint), &'static str> {
        let mut pipe = Self::default();
        pipe.queue
            .try_reserve_exact(CHUNK)
            .map_err(|_| "no pipe memory")?;
        let writer = Arc::try_new(SpinLock::new(pipe)).map_err(|_| "no pipe memory")?;
        Ok((writer.clone(), writer))
    }
}

pub(super) struct Failure {
    pub message: &'static str,
    offset: usize,
}

impl Failure {
    pub(super) fn new(message: &'static str) -> Self {
        Self { message, offset: 0 }
    }

    /// No heap allocation, even for an allocation error. Commit the cursor
    /// only after the caller validates and completes the user copy.
    pub(super) fn read(
        &mut self,
        n: usize,
        copy: impl FnOnce(&mut [u8]) -> Result<(), i64>,
    ) -> i64 {
        if self.offset > self.message.len() {
            return 0;
        }
        let tail = &self.message.as_bytes()[self.offset..];
        let count = n.min(CHUNK).min(tail.len() + 1);
        let mut buf = [0; CHUNK];
        let len = count.min(tail.len());
        buf[..len].copy_from_slice(&tail[..len]);
        if count > len {
            buf[len] = b'\n';
        }
        if let Err(e) = copy(&mut buf[..count]) {
            return e;
        }
        self.offset += count;
        count as i64
    }
}
