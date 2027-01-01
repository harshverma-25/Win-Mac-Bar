//! Bounded, cancellable native music child-process support on Windows.

use std::io::{self, Read};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::process::{Child, Command};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};

use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
    SetInformationJobObject, TerminateJobObject,
};
use windows::Win32::System::Pipes::PeekNamedPipe;
use windows::core::PCWSTR;

pub type MusicChildJob = Arc<OwnedHandle>;
static JOBS: Mutex<Vec<Weak<OwnedHandle>>> = Mutex::new(Vec::new());
static SHUTTING_DOWN: AtomicBool = AtomicBool::new(false);

pub fn shutting_down() -> bool {
    SHUTTING_DOWN.load(Ordering::Acquire)
}

pub fn spawn(command: &mut Command) -> io::Result<(Child, MusicChildJob)> {
    if shutting_down() {
        return Err(io::ErrorKind::Interrupted.into());
    }
    let handle = unsafe { CreateJobObjectW(None, PCWSTR::null()) }.map_err(io::Error::other)?;
    let job = Arc::new(unsafe { OwnedHandle::from_raw_handle(handle.0) });
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    unsafe {
        SetInformationJobObject(
            handle,
            JobObjectExtendedLimitInformation,
            (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
            size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        )
    }
    .map_err(io::Error::other)?;
    let mut child = command.spawn()?;
    if let Err(error) = unsafe { AssignProcessToJobObject(handle, HANDLE(child.as_raw_handle())) }
        && !matches!(child.try_wait(), Ok(Some(_)))
    {
        let _ = child.kill();
        return Err(io::Error::other(error));
    }
    let mut jobs = JOBS.lock().unwrap_or_else(|error| error.into_inner());
    if shutting_down() {
        let _ = unsafe { TerminateJobObject(handle, 1) };
        let _ = child.kill();
        return Err(io::ErrorKind::Interrupted.into());
    }
    jobs.retain(|job| job.strong_count() != 0);
    jobs.push(Arc::downgrade(&job));
    Ok((child, job))
}

pub fn shutdown() {
    SHUTTING_DOWN.store(true, Ordering::Release);
    let mut jobs = JOBS.lock().unwrap_or_else(|error| error.into_inner());
    for job in jobs.drain(..).filter_map(|job| job.upgrade()) {
        let _ = unsafe { TerminateJobObject(HANDLE(job.as_raw_handle()), 1) };
    }
}

/// Drain only bytes already buffered by Windows. A descendant holding an inherited
/// write handle therefore cannot make the caller wait for EOF.
pub fn read_available<T: AsRawHandle + Read>(
    pipe: &mut T,
    output: &mut Vec<u8>,
    cap: usize,
) -> bool {
    let mut buffer = [0; 8192];
    let mut read_any = false;
    for _ in 0..32 {
        let mut ready = 0;
        if unsafe {
            PeekNamedPipe(
                HANDLE(pipe.as_raw_handle()),
                None,
                0,
                None,
                Some(&mut ready),
                None,
            )
        }
        .is_err()
            || ready == 0
        {
            break;
        }
        let count = (ready as usize).min(buffer.len());
        match pipe.read(&mut buffer[..count]) {
            Ok(read) if read > 0 => {
                output.extend_from_slice(&buffer[..read.min(cap.saturating_sub(output.len()))]);
                read_any = true;
            }
            _ => break,
        }
    }
    read_any
}
