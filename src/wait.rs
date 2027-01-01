use std::time::{Duration, Instant};
use windows::core::{Interface, Result, RuntimeType};
use windows::Win32::Foundation::E_ABORT;
use windows_future::{AsyncStatus, IAsyncInfo, IAsyncOperation};

/// Wait for a WinRT operation on a background thread; past the time limit, cancel it.
pub fn wait<T: RuntimeType + 'static>(op: IAsyncOperation<T>, limit: Duration) -> Result<T> {
    settle(&op, limit)?;
    op.GetResults()
}

/// The same for operations of any other kind; the caller takes the result.
pub fn settle(op: &impl Interface, limit: Duration) -> Result<()> {
    let info: IAsyncInfo = op.cast()?;
    let start = Instant::now();
    while info.Status()? == AsyncStatus::Started {
        if start.elapsed() > limit {
            let _ = info.Cancel();
            return Err(E_ABORT.into());
        }
        std::thread::sleep(Duration::from_millis(4));
    }
    Ok(())
}
