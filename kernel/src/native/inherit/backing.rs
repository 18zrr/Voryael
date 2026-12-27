//! Stage shared backing before installing any user or supervisor alias.
use alloc::vec::Vec;
use triomphe::Arc;

pub(super) fn pages<T>(
    count: usize,
    mut zeroed_frame: impl FnMut() -> Option<T>,
) -> Option<Arc<Vec<T>>> {
    // Reserve all metadata first. An owner allocation failure must not
    // consume, clear and then release up to 16 MiB of physical memory.
    let mut owner = Arc::try_new(Vec::new()).ok()?;
    let frames = Arc::get_mut(&mut owner)?;
    frames.try_reserve_exact(count).ok()?;
    for _ in 0..count {
        frames.push(zeroed_frame()?);
    }
    Some(owner)
}
