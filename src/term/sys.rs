// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 MOLF1 <https://github.com/molf1/albero>

use std::io;
use std::time::Duration;

#[cfg(windows)]
mod imp {
    use std::io;

    use windows_sys::Win32::Foundation::HANDLE;
    use windows_sys::Win32::System::Console::{
        ENABLE_ECHO_INPUT, ENABLE_EXTENDED_FLAGS, ENABLE_LINE_INPUT, ENABLE_MOUSE_INPUT,
        ENABLE_PROCESSED_INPUT, ENABLE_PROCESSED_OUTPUT, ENABLE_QUICK_EDIT_MODE,
        ENABLE_VIRTUAL_TERMINAL_INPUT, ENABLE_VIRTUAL_TERMINAL_PROCESSING, GetConsoleMode,
        GetStdHandle, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, SetConsoleMode,
    };

    pub struct RawGuard {
        in_handle: HANDLE,
        out_handle: HANDLE,
        in_mode: u32,
        out_mode: u32,
    }

    impl RawGuard {
        pub fn enable() -> io::Result<Self> {
            // SAFETY: GetStdHandle/GetConsoleMode operate on standard console handles; all pointers are valid locals.
            unsafe {
                let in_handle = GetStdHandle(STD_INPUT_HANDLE);
                let out_handle = GetStdHandle(STD_OUTPUT_HANDLE);
                if in_handle.is_null() || out_handle.is_null() {
                    return Err(io::Error::new(
                        io::ErrorKind::Unsupported,
                        "no console attached",
                    ));
                }
                let mut in_mode = 0u32;
                let mut out_mode = 0u32;
                if GetConsoleMode(in_handle, &mut in_mode) == 0 {
                    return Err(io::Error::new(
                        io::ErrorKind::Unsupported,
                        "stdin is not a console",
                    ));
                }
                if GetConsoleMode(out_handle, &mut out_mode) == 0 {
                    return Err(io::Error::new(
                        io::ErrorKind::Unsupported,
                        "stdout is not a console",
                    ));
                }
                let new_in = (in_mode
                    & !(ENABLE_ECHO_INPUT
                        | ENABLE_LINE_INPUT
                        | ENABLE_PROCESSED_INPUT
                        | ENABLE_QUICK_EDIT_MODE))
                    | ENABLE_EXTENDED_FLAGS
                    | ENABLE_VIRTUAL_TERMINAL_INPUT
                    | ENABLE_MOUSE_INPUT;
                let new_out =
                    out_mode | ENABLE_PROCESSED_OUTPUT | ENABLE_VIRTUAL_TERMINAL_PROCESSING;
                if SetConsoleMode(in_handle, new_in) == 0 {
                    return Err(io::Error::last_os_error());
                }
                if SetConsoleMode(out_handle, new_out) == 0 {
                    let _ = SetConsoleMode(in_handle, in_mode);
                    return Err(io::Error::last_os_error());
                }
                Ok(Self {
                    in_handle,
                    out_handle,
                    in_mode,
                    out_mode,
                })
            }
        }
    }

    impl Drop for RawGuard {
        fn drop(&mut self) {
            // SAFETY: handles and mode values came from a successful enable() and belong to this RawGuard.
            unsafe {
                let _ = SetConsoleMode(self.in_handle, self.in_mode);
                let _ = SetConsoleMode(self.out_handle, self.out_mode);
            }
        }
    }

    pub fn is_tty() -> bool {
        // SAFETY: standard console handles are checked for null and mode pointers are valid locals.
        unsafe {
            let in_handle = GetStdHandle(STD_INPUT_HANDLE);
            let out_handle = GetStdHandle(STD_OUTPUT_HANDLE);
            if in_handle.is_null() || out_handle.is_null() {
                return false;
            }
            let mut in_mode = 0u32;
            let mut out_mode = 0u32;
            GetConsoleMode(in_handle, &mut in_mode) != 0
                && GetConsoleMode(out_handle, &mut out_mode) != 0
        }
    }
}

#[cfg(unix)]
mod imp {
    use std::io;

    pub struct RawGuard {
        orig: libc::termios,
    }

    impl RawGuard {
        pub fn enable() -> io::Result<Self> {
            // SAFETY: fd 0 and 1 are process standard descriptors; termios is a valid zeroed local.
            unsafe {
                if libc::isatty(0) != 1 || libc::isatty(1) != 1 {
                    return Err(io::Error::new(
                        io::ErrorKind::Unsupported,
                        "stdin/stdout is not a terminal",
                    ));
                }
                let mut orig: libc::termios = std::mem::zeroed();
                if libc::tcgetattr(0, &mut orig) != 0 {
                    return Err(io::Error::last_os_error());
                }
                let mut raw = orig;
                libc::cfmakeraw(&mut raw);
                if libc::tcsetattr(0, libc::TCSANOW, &raw) != 0 {
                    return Err(io::Error::last_os_error());
                }
                Ok(Self { orig })
            }
        }
    }

    impl Drop for RawGuard {
        fn drop(&mut self) {
            // SAFETY: fd 0 and the saved termios originated from a successful enable() on this terminal.
            unsafe {
                let _ = libc::tcsetattr(0, libc::TCSANOW, &self.orig);
            }
        }
    }

    pub fn is_tty() -> bool {
        // SAFETY: fd 0 and 1 are process standard descriptors; isatty has no pointer arguments.
        unsafe { libc::isatty(0) == 1 && libc::isatty(1) == 1 }
    }
}

pub use imp::{RawGuard, is_tty};

#[cfg(windows)]
pub fn size_cells() -> Option<(usize, usize)> {
    use windows_sys::Win32::System::Console::{
        CONSOLE_SCREEN_BUFFER_INFO, GetConsoleScreenBufferInfo, GetStdHandle, STD_OUTPUT_HANDLE,
    };
    // SAFETY: standard output handle is checked for null and the console info struct is a valid local.
    unsafe {
        let out = GetStdHandle(STD_OUTPUT_HANDLE);
        if out.is_null() {
            return None;
        }
        let mut info: CONSOLE_SCREEN_BUFFER_INFO = std::mem::zeroed();
        if GetConsoleScreenBufferInfo(out, &mut info) == 0 {
            return None;
        }
        let cols = info.srWindow.Right as i32 - info.srWindow.Left as i32 + 1;
        let rows = info.srWindow.Bottom as i32 - info.srWindow.Top as i32 + 1;
        if cols > 0 && rows > 0 {
            Some((cols as usize, rows as usize))
        } else {
            None
        }
    }
}

#[cfg(unix)]
pub fn size_cells() -> Option<(usize, usize)> {
    // SAFETY: ioctl TIOCGWINSZ writes into the valid local winsize struct on file descriptor 1.
    unsafe {
        let mut ws: libc::winsize = std::mem::zeroed();
        if libc::ioctl(1, libc::TIOCGWINSZ, &mut ws) == 0 && ws.ws_col > 0 && ws.ws_row > 0 {
            Some((ws.ws_col as usize, ws.ws_row as usize))
        } else {
            None
        }
    }
}

/// Blocking read of raw terminal bytes. Returns Ok(0) on EOF or terminal close.
pub fn read_stdin(buf: &mut [u8]) -> io::Result<usize> {
    #[cfg(unix)]
    // SAFETY: buf is a valid writable slice and fd 0 is the process standard input.
    unsafe {
        let n = libc::read(0, buf.as_mut_ptr() as *mut libc::c_void, buf.len());
        if n < 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(n as usize)
        }
    }
    #[cfg(windows)]
    {
        use std::io::Read;
        let stdin = std::io::stdin();
        let mut lock = stdin.lock();
        lock.read(buf)
    }
}

/// Poll stdin for terminal reply bytes without blocking past `timeout`.
/// Returns `Ok(None)` on timeout and `Ok(Some(0))` on EOF.
#[cfg(unix)]
pub fn read_stdin_poll(buf: &mut [u8], timeout: Duration) -> io::Result<Option<usize>> {
    let ms = timeout.as_millis().min(i32::MAX as u128) as i32;
    let mut pfd = libc::pollfd {
        fd: 0,
        events: libc::POLLIN,
        revents: 0,
    };
    // SAFETY: pfd is a valid pollfd for one element.
    let ready = unsafe { libc::poll(&mut pfd, 1, ms) };
    if ready < 0 {
        let err = io::Error::last_os_error();
        if err.kind() == io::ErrorKind::Interrupted {
            return Ok(None);
        }
        return Err(err);
    }
    if ready == 0 || (pfd.revents & (libc::POLLIN | libc::POLLHUP | libc::POLLERR)) == 0 {
        return Ok(None);
    }
    // SAFETY: buf is a valid writable slice and fd 0 is the process standard input.
    let n = unsafe { libc::read(0, buf.as_mut_ptr() as *mut libc::c_void, buf.len()) };
    if n < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(Some(n as usize))
    }
}

#[cfg(windows)]
pub fn read_stdin_poll(buf: &mut [u8], timeout: Duration) -> io::Result<Option<usize>> {
    use std::io::Read;
    use windows_sys::Win32::Foundation::{WAIT_OBJECT_0, WAIT_TIMEOUT};
    use windows_sys::Win32::System::Console::{GetStdHandle, STD_INPUT_HANDLE};
    use windows_sys::Win32::System::Threading::WaitForSingleObject;
    // SAFETY: standard input handle is checked for null and WaitForSingleObject is called with a valid timeout.
    unsafe {
        let handle = GetStdHandle(STD_INPUT_HANDLE);
        if handle.is_null() {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "stdin is not a console",
            ));
        }
        let ms = timeout.as_millis().min(u32::MAX as u128) as u32;
        match WaitForSingleObject(handle, ms) {
            WAIT_OBJECT_0 => {
                let mut lock = io::stdin().lock();
                match lock.read(buf) {
                    Ok(n) => Ok(Some(n)),
                    Err(err) => Err(err),
                }
            }
            WAIT_TIMEOUT => Ok(None),
            _ => Err(io::Error::last_os_error()),
        }
    }
}
