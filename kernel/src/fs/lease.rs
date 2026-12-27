//! Publish a backend only after allocating its revocable lease.
use crate::sync::SpinLock;
use triomphe::Arc;
use voryael_storage::FsError;

pub(super) type Lease<T> = Arc<SpinLock<Option<T>>>;

/// Publication may fail while growing the registry or checking the parent.
/// Run the final sync only after all guards in `publish` have been dropped.
pub(super) fn register<T>(
    backend: T,
    publish: impl FnOnce(Lease<T>) -> Result<(), FsError>,
    finish: impl FnOnce(T) -> Result<(), FsError>,
) -> Result<(), FsError> {
    let Ok(owner) = Arc::try_new(SpinLock::new(None)) else {
        finish(backend)?;
        return Err(FsError::IoError);
    };
    *owner.lock() = Some(backend);
    if let Err(error) = publish(owner.clone()) {
        let backend = owner.lock().take().ok_or(FsError::FileNotFound)?;
        finish(backend)?;
        return Err(error);
    }
    Ok(())
}
