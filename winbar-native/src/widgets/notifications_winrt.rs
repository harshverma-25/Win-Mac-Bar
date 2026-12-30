//! Native Windows `UserNotificationListener` wrapper (MTA-safe, bounded timeouts).
//! Mirrors active Windows toast notifications into `NotificationItem`s without blocking the UI.

use std::time::Duration;

use windows::UI::Notifications::Management::{
    UserNotificationListener, UserNotificationListenerAccessStatus,
};
use windows::UI::Notifications::{KnownNotificationBindings, NotificationKinds};

use crate::await_winrt_op;
use crate::widgets::notifications::{NotifAccessState, NotificationItem};

const NOTIF_TIMEOUT: Duration = Duration::from_secs(3);
/// Generous timeout for the interactive first-time Windows notification permission dialog.
const PROMPT_TIMEOUT: Duration = Duration::from_secs(60);
const WINDOWS_TO_UNIX_EPOCH_TICKS: i64 = 116_444_736_000_000_000;

fn winrt_dt_to_unix_sec(universal_ticks: i64) -> u64 {
    if universal_ticks <= WINDOWS_TO_UNIX_EPOCH_TICKS {
        0
    } else {
        ((universal_ticks - WINDOWS_TO_UNIX_EPOCH_TICKS) / 10_000_000) as u64
    }
}

/// Acquires `UserNotificationListener::Current()` and checks/requests toast access.
pub fn request_listener() -> (NotifAccessState, Option<UserNotificationListener>) {
    let listener = match UserNotificationListener::Current() {
        Ok(l) => l,
        Err(err) => {
            tracing::warn!(error = %err, "UserNotificationListener::Current() unavailable");
            return (NotifAccessState::Unavailable, None);
        }
    };
    let status = listener.GetAccessStatus().ok();
    if status == Some(UserNotificationListenerAccessStatus::Allowed) {
        return (NotifAccessState::Allowed, Some(listener));
    }
    if status == Some(UserNotificationListenerAccessStatus::Denied) {
        tracing::info!("Windows notification listener access is Denied");
        return (NotifAccessState::Denied, None);
    }
    let op = match listener.RequestAccessAsync() {
        Ok(o) => o,
        Err(err) => {
            tracing::warn!(error = %err, "RequestAccessAsync() failed (may require sparse MSIX identity)");
            return (NotifAccessState::Unavailable, None);
        }
    };
    match await_winrt_op!(op, PROMPT_TIMEOUT) {
        Ok(UserNotificationListenerAccessStatus::Allowed) => {
            tracing::info!("Windows notification listener access granted");
            (NotifAccessState::Allowed, Some(listener))
        }
        Ok(UserNotificationListenerAccessStatus::Denied) => {
            tracing::info!("Windows notification listener access denied by user");
            (NotifAccessState::Denied, None)
        }
        Ok(other) => {
            tracing::warn!(status = ?other, "Unexpected notification listener access status");
            (NotifAccessState::Unavailable, None)
        }
        Err(err) => {
            tracing::warn!(error = ?err, "Notification permission prompt timed out or failed");
            (NotifAccessState::Unavailable, None)
        }
    }
}

/// Polls active Windows toast notifications using an already-acquired listener.
pub fn poll_toast_notifications(
    listener: &UserNotificationListener,
) -> std::result::Result<Vec<NotificationItem>, ()> {
    let op = listener
        .GetNotificationsAsync(NotificationKinds::Toast)
        .map_err(|_| ())?;
    let list = await_winrt_op!(op, NOTIF_TIMEOUT).map_err(|_| ())?;
    let count = list.Size().map_err(|_| ())?.min(128);
    let mut out = Vec::with_capacity(count as usize);

    for i in 0..count {
        let Ok(un) = list.GetAt(i) else {
            continue;
        };
        let id = un.Id().unwrap_or(0);
        let created_epoch_sec = un
            .CreationTime()
            .map(|dt| winrt_dt_to_unix_sec(dt.UniversalTime))
            .unwrap_or(0);
        let (app_id, app_name, icon_bytes) = un
            .AppInfo()
            .map(|info| {
                let aid = info
                    .AppUserModelId()
                    .map(|s| s.to_string_lossy())
                    .unwrap_or_default();
                let (name, logo_bytes) = match info.DisplayInfo() {
                    Ok(di) => {
                        let n = di
                            .DisplayName()
                            .map(|s| s.to_string_lossy())
                            .unwrap_or_else(|_| aid.clone());
                        let logo = read_app_logo_bytes(&di);
                        (n, logo)
                    }
                    Err(_) => (aid.clone(), None),
                };
                (
                    aid,
                    if name.trim().is_empty() {
                        "App".to_owned()
                    } else {
                        name
                    },
                    logo_bytes,
                )
            })
            .unwrap_or_else(|_| (String::new(), "Windows".to_owned(), None));

        let mut title = String::new();
        let mut body_parts = Vec::new();
        if let Ok(notif) = un.Notification()
            && let Ok(visual) = notif.Visual()
            && let Ok(binding) =
                visual.GetBinding(&KnownNotificationBindings::ToastGeneric().unwrap_or_default())
            && let Ok(texts) = binding.GetTextElements()
            && let Ok(tc) = texts.Size()
        {
            for ti in 0..tc {
                if let Ok(el) = texts.GetAt(ti)
                    && let Ok(t) = el.Text()
                {
                    let s = t.to_string_lossy().trim().to_owned();
                    if s.is_empty() {
                        continue;
                    }
                    if ti == 0 && title.is_empty() {
                        title = s;
                    } else {
                        body_parts.push(s);
                    }
                }
            }
        }
        if title.is_empty() && body_parts.is_empty() {
            continue;
        }
        out.push(NotificationItem {
            id,
            app_id,
            app_name,
            title,
            body: body_parts.join(" "),
            created_epoch_sec,
            icon_bytes,
        });
    }
    Ok(out)
}

/// Reads the sending app's actual icon PNG bytes via WinRT `AppDisplayInfo::GetLogo`.
fn read_app_logo_bytes(
    di: &windows::ApplicationModel::AppDisplayInfo,
) -> Option<std::sync::Arc<[u8]>> {
    use windows::Storage::Streams::DataReader;
    const MAX_LOGO_BYTES: u32 = 256 * 1024;
    let logo_ref = di
        .GetLogo(windows::Foundation::Size {
            Width: 64.0,
            Height: 64.0,
        })
        .ok()?;
    let open_op = logo_ref.OpenReadAsync().ok()?;
    let stream = await_winrt_op!(open_op, Duration::from_millis(800)).ok()?;
    let size = stream.Size().ok()?;
    if size == 0 || size > MAX_LOGO_BYTES as u64 {
        return None;
    }
    let len = size as u32;
    let reader = DataReader::CreateDataReader(&stream).ok()?;
    let load_op = reader.LoadAsync(len).ok()?;
    let loaded = await_winrt_op!(load_op, Duration::from_millis(800)).ok()?;
    if loaded == 0 {
        return None;
    }
    let mut buf = vec![0u8; loaded as usize];
    reader.ReadBytes(&mut buf).ok()?;
    Some(std::sync::Arc::<[u8]>::from(buf))
}

/// Removes a single notification from Windows Action Center (best-effort).
pub fn remove_windows_notification(id: u32) {
    if let (NotifAccessState::Allowed, Some(listener)) = request_listener()
        && let Err(error) = listener.RemoveNotification(id)
    {
        tracing::warn!(notification_id = id, error = %error, "could not remove Windows notification");
    }
}

/// Clears all toast notifications from Windows Action Center (best-effort).
pub fn clear_windows_notifications() {
    if let (NotifAccessState::Allowed, Some(listener)) = request_listener()
        && let Err(error) = listener.ClearNotifications()
    {
        tracing::warn!(error = %error, "could not clear Windows notifications");
    }
}
