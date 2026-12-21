use std::io;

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
            unsafe {
                let _ = SetConsoleMode(self.in_handle, self.in_mode);
                let _ = SetConsoleMode(self.out_handle, self.out_mode);
            }
        }
    }

    pub fn is_tty() -> bool {
        unsafe {
            let out_handle = GetStdHandle(STD_OUTPUT_HANDLE);
            if out_handle.is_null() {
                return false;
            }
            let mut mode = 0u32;
            GetConsoleMode(out_handle, &mut mode) != 0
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
            unsafe {
                let _ = libc::tcsetattr(0, libc::TCSANOW, &self.orig);
            }
        }
    }

    pub fn is_tty() -> bool {
        unsafe { libc::isatty(1) == 1 }
    }
}

pub use imp::{RawGuard, is_tty};

#[cfg(windows)]
pub fn size_cells() -> Option<(usize, usize)> {
    use windows_sys::Win32::System::Console::{
        CONSOLE_SCREEN_BUFFER_INFO, GetConsoleScreenBufferInfo, GetStdHandle, STD_OUTPUT_HANDLE,
    };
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
