//! A hidden top-level window receives WTS and power broadcasts on the worker thread.
use crate::{
    monitor::Notice,
    session::{Failure, LockError, Session},
};
use std::{
    cell::RefCell,
    ptr::{null, null_mut},
    sync::Arc,
};
use windows_sys::Win32::{
    Foundation::{ERROR_ACCESS_DENIED, GetLastError, HINSTANCE, HWND, LPARAM, LRESULT, WPARAM},
    System::{LibraryLoader::GetModuleHandleW, RemoteDesktop::*, Shutdown::LockWorkStation},
    UI::WindowsAndMessaging::*,
};

thread_local! {
    static NOTICES: RefCell<Vec<Notice>> = const { RefCell::new(Vec::new()) };
}

unsafe extern "system" fn messages(hwnd: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let notice = match message {
        WM_WTSSESSION_CHANGE => match w as u32 {
            WTS_SESSION_LOCK => Some(Notice::Locked),
            WTS_SESSION_UNLOCK => Some(Notice::Unlocked),
            _ => Some(Notice::Failed(Failure::Session)),
        },
        WM_POWERBROADCAST
            if matches!(
                w as u32,
                PBT_APMSUSPEND | PBT_APMRESUMEAUTOMATIC | PBT_APMRESUMESUSPEND
            ) =>
        {
            Some(Notice::Failed(Failure::Session))
        }
        WM_ENDSESSION if w != 0 => Some(Notice::Failed(Failure::Session)),
        _ => None,
    };
    if let Some(notice) = notice {
        NOTICES.with(|events| events.borrow_mut().push(notice));
    }
    // SAFETY: the message arguments are passed through unmodified.
    unsafe { DefWindowProcW(hwnd, message, w, l) }
}

pub(super) struct Notifications {
    hwnd: HWND,
    instance: HINSTANCE,
    class: Vec<u16>,
}

impl Notifications {
    pub fn register() -> Result<Self, Failure> {
        let class: Vec<_> = format!("Perto-{:?}\0", std::thread::current().id())
            .encode_utf16()
            .collect();
        // SAFETY: a private class on this thread, a nul-terminated name owned through
        // UnregisterClassW, no user-data pointer, and a correctly typed callback.
        unsafe {
            let instance = GetModuleHandleW(null());
            let descriptor = WNDCLASSW {
                lpfnWndProc: Some(messages),
                hInstance: instance,
                lpszClassName: class.as_ptr(),
                ..Default::default()
            };
            if instance.is_null() || RegisterClassW(&descriptor) == 0 {
                return Err(Failure::Session);
            }
            let hwnd = CreateWindowExW(
                0,
                class.as_ptr(),
                class.as_ptr(),
                0,
                0,
                0,
                0,
                0,
                null_mut(),
                null_mut(),
                instance,
                null(),
            );
            if hwnd.is_null() {
                UnregisterClassW(class.as_ptr(), instance);
                return Err(Failure::Session);
            }
            let sink = Self {
                hwnd,
                instance,
                class,
            };
            if WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION) == 0 || !interactive()
            {
                return Err(Failure::Session);
            }
            Ok(sink)
        }
    }

    pub fn drain(&self) -> Vec<Notice> {
        let mut msg = MSG::default();
        // SAFETY: pump only this thread's hidden window, into a valid MSG buffer.
        unsafe {
            while PeekMessageW(&mut msg, self.hwnd, 0, 0, PM_REMOVE) != 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        NOTICES.with(|events| events.take())
    }
}

impl Drop for Notifications {
    fn drop(&mut self) {
        // SAFETY: these handles and the window class were created on this same worker.
        unsafe {
            WTSUnRegisterSessionNotification(self.hwnd);
            DestroyWindow(self.hwnd);
            UnregisterClassW(self.class.as_ptr(), self.instance);
        }
    }
}

/// Reject disconnected, remote, locked and unknown sessions. SessionFlags uses the
/// documented Windows 10+ values. No underlying credential type is inferred.
fn interactive() -> bool {
    let mut raw = null_mut();
    let mut size = 0;
    // SAFETY: WTS owns the returned bytes until WTSFreeMemory. Read the level-one
    // union only after checking the length and discriminant. Do not retain any strings.
    unsafe {
        if WTSQuerySessionInformationW(
            WTS_CURRENT_SERVER_HANDLE,
            WTS_CURRENT_SESSION,
            WTSSessionInfoEx,
            &mut raw,
            &mut size,
        ) == 0
            || raw.is_null()
        {
            return false;
        }
        let valid = if size as usize >= size_of::<WTSINFOEXW>() {
            let info = raw.cast::<WTSINFOEXW>().read_unaligned();
            info.Level == 1 && {
                let session = info.Data.WTSInfoExLevel1;
                session.SessionId == WTSGetActiveConsoleSessionId()
                    && session.SessionState == WTSActive
                    && session.SessionFlags == WTS_SESSIONSTATE_UNLOCK as i32
            }
        } else {
            false
        };
        WTSFreeMemory(raw.cast());
        valid
    }
}

pub(super) struct Workstation(
    pub(super) Arc<crate::worker::QueueState>,
    pub(super) Notifications,
);

impl Session for Workstation {
    fn notices(&mut self, _: bool) -> Vec<Notice> {
        self.1.drain()
    }

    fn request_lock(&mut self) -> Result<(), LockError> {
        if !interactive() {
            return Err(LockError::Denied);
        }
        if !self.0.current() {
            return Err(LockError::Cancelled);
        }
        // SAFETY: the only call site is the opted-in worker for the local interactive
        // session. A nonzero return is deliberately not considered lock confirmation.
        unsafe {
            if LockWorkStation() != 0 {
                Ok(())
            } else if GetLastError() == ERROR_ACCESS_DENIED {
                Err(LockError::Denied)
            } else {
                Err(LockError::Failed)
            }
        }
    }
}
