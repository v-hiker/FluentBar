use std::backtrace::Backtrace;
use std::fmt::{self, Write as _};
use std::fs::{self, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI32, AtomicU32, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

use windows::core::{s, w, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, BOOL, GENERIC_WRITE, HANDLE};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_APPEND_DATA, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, FILE_SHARE_WRITE,
    OPEN_ALWAYS,
};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::System::SystemInformation::{GetLocalTime, GetTickCount64};
use windows::Win32::System::Threading::{GetCurrentProcessId, GetCurrentThreadId};

const MAX_CRASH_LOG_BYTES: u64 = 512 * 1024;
const KEEP_TAIL_BYTES: usize = 256 * 1024;
const MAX_BACKTRACE_LOG_BYTES: usize = 4096;
const DCOMP_OK_LOG_COOLDOWN_MS: u64 = 10_000;
pub const SLOW_OP_LOG_THRESHOLD_MS: u64 = 500;
const SLOW_OP_LOG_COOLDOWN_MS: u64 = 3_000;

type FnWriteFile = unsafe extern "system" fn(
    HANDLE,
    *const std::ffi::c_void,
    u32,
    *mut u32,
    *mut std::ffi::c_void,
) -> BOOL;

static CRASH_LOG_PATH_W: OnceLock<Vec<u16>> = OnceLock::new();
static KERNEL32_WRITE_FILE: OnceLock<Option<FnWriteFile>> = OnceLock::new();
static CRASH_LOG_MUTEX: Mutex<()> = Mutex::new(());

#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiagOp {
    None = 0,
    DwmpLivePreviewEnter = 1,
    DwmpLivePreviewExit = 2,
    DCompRecover = 3,
    RebuildMonitors = 4,
    ForceActivateWindow = 5,
    FullscreenSeamShow = 6,
}

impl DiagOp {
    fn from_u32(v: u32) -> Self {
        match v {
            1 => Self::DwmpLivePreviewEnter,
            2 => Self::DwmpLivePreviewExit,
            3 => Self::DCompRecover,
            4 => Self::RebuildMonitors,
            5 => Self::ForceActivateWindow,
            6 => Self::FullscreenSeamShow,
            _ => Self::None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::DwmpLivePreviewEnter => "dwm_peek_enter",
            Self::DwmpLivePreviewExit => "dwm_peek_exit",
            Self::DCompRecover => "dcomp_recover",
            Self::RebuildMonitors => "rebuild_monitors",
            Self::ForceActivateWindow => "force_activate_window",
            Self::FullscreenSeamShow => "fullscreen_seam_show",
        }
    }
}

static LAST_OP_CODE: AtomicU32 = AtomicU32::new(0);
static LAST_OP_IN_FLIGHT: AtomicU32 = AtomicU32::new(0);
static LAST_OP_DETAIL: AtomicU64 = AtomicU64::new(0);
static LAST_OP_TICK_MS: AtomicU64 = AtomicU64::new(0);
static LAST_PEEK_INFO: AtomicU64 = AtomicU64::new(0);
static LAST_PEEK_TICK_MS: AtomicU64 = AtomicU64::new(0);
static LAST_DCOMP_RECOVER_HR: AtomicI32 = AtomicI32::new(0);
static LAST_DCOMP_RECOVER_TICK_MS: AtomicU64 = AtomicU64::new(0);
static LAST_DCOMP_LOG_TICK_MS: AtomicU64 = AtomicU64::new(0);
static LAST_STALL_LOG_TICK_MS: AtomicU64 = AtomicU64::new(0);

pub struct OpBreadcrumbGuard {
    prev_in_flight: u32,
}

impl Drop for OpBreadcrumbGuard {
    fn drop(&mut self) {
        LAST_OP_IN_FLIGHT.store(self.prev_in_flight, Ordering::Release);
    }
}

pub fn enter_diag_op(op: DiagOp, detail: u64) -> OpBreadcrumbGuard {
    let op_raw = op as u32;
    let prev = LAST_OP_IN_FLIGHT.swap(op_raw, Ordering::AcqRel);
    LAST_OP_CODE.store(op_raw, Ordering::Relaxed);
    LAST_OP_DETAIL.store(detail, Ordering::Relaxed);
    LAST_OP_TICK_MS.store(unsafe { GetTickCount64() }, Ordering::Relaxed);
    OpBreadcrumbGuard { prev_in_flight: prev }
}

pub fn record_dwm_peek_event(activate: bool, peek_type: u32, is_iconic: bool, hr: i32) {
    let packed = (u64::from(activate) << 63)
        | (u64::from(is_iconic) << 62)
        | ((u64::from(peek_type) & 0xFF) << 32)
        | u64::from(hr as u32);
    LAST_PEEK_INFO.store(packed, Ordering::Relaxed);
    LAST_PEEK_TICK_MS.store(unsafe { GetTickCount64() }, Ordering::Relaxed);
}

pub fn record_dcomp_recover_event(cause_hr: i32, ok: bool, is_warp: bool) {
    let now_ms = unsafe { GetTickCount64() };
    LAST_DCOMP_RECOVER_HR.store(cause_hr, Ordering::Relaxed);
    LAST_DCOMP_RECOVER_TICK_MS.store(now_ms, Ordering::Relaxed);

    let should_log = if !ok {
        true
    } else {
        loop {
            let prev = LAST_DCOMP_LOG_TICK_MS.load(Ordering::Acquire);
            if prev != 0 && now_ms.saturating_sub(prev) < DCOMP_OK_LOG_COOLDOWN_MS {
                break false;
            }
            if LAST_DCOMP_LOG_TICK_MS
                .compare_exchange(prev, now_ms, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
            {
                break true;
            }
        }
    };
    if !should_log {
        return;
    }

    let mut line = StackBuf::<320>::new();
    write_timestamp_prefix(&mut line);
    let pid = unsafe { GetCurrentProcessId() };
    let tid = unsafe { GetCurrentThreadId() };
    let _ = writeln!(
        line,
        "[DCOMP] ver={} pid={} tid={} ok={} warp={} cause_hr=0x{:08X}",
        env!("CARGO_PKG_VERSION"),
        pid,
        tid,
        ok,
        is_warp,
        cause_hr as u32
    );
    append_crash_log_text_to(&crash_log_path(), line.as_str());
}

pub fn log_slow_rebuild_event(
    mode: &str,
    bars: usize,
    total_ms: u64,
    build_ms: u64,
    render_ms: u64,
    show_ms: u64,
    appbar_ms: u64,
    teardown_ms: u64,
) {
    if total_ms < 120 {
        return;
    }
    let mut line = StackBuf::<320>::new();
    write_timestamp_prefix(&mut line);
    let pid = unsafe { GetCurrentProcessId() };
    let tid = unsafe { GetCurrentThreadId() };
    let _ = writeln!(
        line,
        "[REBUILD] ver={} pid={} tid={} mode={} bars={} total_ms={} build_ms={} render_ms={} show_ms={} appbar_ms={} teardown_ms={}",
        env!("CARGO_PKG_VERSION"),
        pid,
        tid,
        mode,
        bars,
        total_ms,
        build_ms,
        render_ms,
        show_ms,
        appbar_ms,
        teardown_ms
    );
    append_crash_log_text_to(&crash_log_path(), line.as_str());
}

pub(crate) fn log_slow_op_event_to(
    path: &Path,
    phase: &str,
    total_ms: u64,
    breakdown: &str,
) -> bool {
    if total_ms < SLOW_OP_LOG_THRESHOLD_MS {
        return false;
    }
    let mut line = StackBuf::<384>::new();
    write_timestamp_prefix(&mut line);
    let pid = unsafe { GetCurrentProcessId() };
    let tid = unsafe { GetCurrentThreadId() };
    let _ = writeln!(
        line,
        "[STALL] ver={} pid={} tid={} phase={} total_ms={} {}",
        env!("CARGO_PKG_VERSION"),
        pid,
        tid,
        phase,
        total_ms,
        breakdown
    );
    append_crash_log_text_to(path, line.as_str());
    true
}

pub fn log_slow_op_event(phase: &str, total_ms: u64, breakdown: &str) {
    if total_ms < SLOW_OP_LOG_THRESHOLD_MS {
        return;
    }
    let now_ms = unsafe { GetTickCount64() };
    let should_log = loop {
        let prev = LAST_STALL_LOG_TICK_MS.load(Ordering::Acquire);
        if prev != 0 && now_ms.saturating_sub(prev) < SLOW_OP_LOG_COOLDOWN_MS {
            break false;
        }
        if LAST_STALL_LOG_TICK_MS
            .compare_exchange(prev, now_ms, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            break true;
        }
    };
    if !should_log {
        return;
    }
    let _ = log_slow_op_event_to(&crash_log_path(), phase, total_ms, breakdown);
}

pub fn crash_log_path() -> PathBuf {
    crate::config::Config::config_dir().join("crash.log")
}

pub fn init_crash_log_path() {
    let _ = CRASH_LOG_PATH_W.get_or_init(|| {
        let path = crash_log_path();
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        crate::native::to_wide(&path.to_string_lossy())
    });
    let _ = KERNEL32_WRITE_FILE.get_or_init(|| unsafe {
        let hmod = GetModuleHandleW(w!("kernel32.dll")).ok()?;
        let p = GetProcAddress(hmod, s!("WriteFile"))?;
        Some(std::mem::transmute::<_, FnWriteFile>(p))
    });
}

pub(crate) struct StackBuf<const N: usize> {
    buf: [u8; N],
    len: usize,
}

impl<const N: usize> StackBuf<N> {
    pub(crate) const fn new() -> Self {
        Self {
            buf: [0u8; N],
            len: 0,
        }
    }

    pub(crate) fn as_bytes(&self) -> &[u8] {
        &self.buf[..self.len]
    }

    pub(crate) fn as_str(&self) -> &str {
        core::str::from_utf8(self.as_bytes()).unwrap_or("")
    }

    fn push_bytes(&mut self, bytes: &[u8]) {
        let avail = N.saturating_sub(self.len);
        if avail == 0 {
            return;
        }
        let mut take = bytes.len().min(avail);
        while take > 0 && (bytes.len() > take) && (bytes[take] & 0xC0) == 0x80 {
            take -= 1;
        }
        self.buf[self.len..self.len + take].copy_from_slice(&bytes[..take]);
        self.len += take;
    }
}

impl<const N: usize> fmt::Write for StackBuf<N> {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        self.push_bytes(s.as_bytes());
        Ok(())
    }
}

fn write_timestamp_prefix<const N: usize>(out: &mut StackBuf<N>) {
    let st = unsafe { GetLocalTime() };
    let _ = write!(
        out,
        "[{:04}-{:02}-{:02} {:02}:{:02}:{:02}.{:03}] ",
        st.wYear, st.wMonth, st.wDay, st.wHour, st.wMinute, st.wSecond, st.wMilliseconds
    );
}

fn write_breadcrumbs<W: fmt::Write>(out: &mut W, now_ms: u64) {
    let in_flight = DiagOp::from_u32(LAST_OP_IN_FLIGHT.load(Ordering::Acquire)).as_str();
    let last_op = DiagOp::from_u32(LAST_OP_CODE.load(Ordering::Acquire)).as_str();
    let detail = LAST_OP_DETAIL.load(Ordering::Relaxed);
    let op_tick = LAST_OP_TICK_MS.load(Ordering::Relaxed);
    let op_age = if op_tick == 0 {
        u64::MAX
    } else {
        now_ms.saturating_sub(op_tick)
    };
    let peek_info = LAST_PEEK_INFO.load(Ordering::Relaxed);
    let peek_tick = LAST_PEEK_TICK_MS.load(Ordering::Relaxed);
    let peek_age = if peek_tick == 0 {
        u64::MAX
    } else {
        now_ms.saturating_sub(peek_tick)
    };
    let dcomp_hr = LAST_DCOMP_RECOVER_HR.load(Ordering::Relaxed) as u32;
    let dcomp_tick = LAST_DCOMP_RECOVER_TICK_MS.load(Ordering::Relaxed);
    let dcomp_age = if dcomp_tick == 0 {
        u64::MAX
    } else {
        now_ms.saturating_sub(dcomp_tick)
    };

    let _ = write!(
        out,
        "in_flight={} last_op={} detail=0x{:X} op_age_ms={} peek=0x{:016X} peek_age_ms={} dcomp_hr=0x{:08X} dcomp_age_ms={}",
        in_flight, last_op, detail, op_age, peek_info, peek_age, dcomp_hr, dcomp_age
    );
}

pub(crate) fn append_crash_log_text_to(path: &Path, text: &str) {
    let _guard = CRASH_LOG_MUTEX.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(meta) = fs::metadata(path) {
        if meta.len() > MAX_CRASH_LOG_BYTES {
            if let Ok(mut f) = OpenOptions::new().read(true).write(true).open(path) {
                let len = meta.len();
                let keep = (KEEP_TAIL_BYTES as u64).min(len);
                let start = len.saturating_sub(keep);
                if f.seek(SeekFrom::Start(start)).is_ok() {
                    let mut tail = Vec::with_capacity(keep as usize);
                    if f.read_to_end(&mut tail).is_ok() {
                        let slice = if start > 0 {
                            if let Some(nl) = tail.iter().position(|&b| b == b'\n') {
                                &tail[nl + 1..]
                            } else {
                                &tail[..]
                            }
                        } else {
                            &tail[..]
                        };
                        let owned = slice.to_vec();
                        if f.set_len(0).is_ok() && f.seek(SeekFrom::Start(0)).is_ok() {
                            let _ = f.write_all(&owned);
                            let _ = f.flush();
                        }
                    }
                }
            }
        }
    }
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(path) {
        let _ = f.write_all(text.as_bytes());
        let _ = f.flush();
    }
}

pub fn log_exit_event(reason: &str, exit_code: i32, detail: u32) {
    let now_ms = unsafe { GetTickCount64() };
    let pid = unsafe { GetCurrentProcessId() };
    let tid = unsafe { GetCurrentThreadId() };
    let mut buf = StackBuf::<512>::new();
    write_timestamp_prefix(&mut buf);
    let _ = write!(
        buf,
        "[EXIT] ver={} pid={} tid={} reason={} exit_code={} detail=0x{:08X} ",
        env!("CARGO_PKG_VERSION"),
        pid,
        tid,
        reason,
        exit_code,
        detail
    );
    write_breadcrumbs(&mut buf, now_ms);
    let _ = writeln!(buf);
    append_crash_log_text_to(&crash_log_path(), buf.as_str());
}

pub fn log_watchdog_event(msg: &str) {
    let pid = unsafe { GetCurrentProcessId() };
    let mut buf = StackBuf::<512>::new();
    write_timestamp_prefix(&mut buf);
    let _ = writeln!(buf, "[WATCHDOG] ver={} pid={} {}", env!("CARGO_PKG_VERSION"), pid, msg);
    append_crash_log_text_to(&crash_log_path(), buf.as_str());
}

pub(crate) fn format_restore_log_line(pid: u32, tid: u32, msg: &str) -> String {
    let mut buf = StackBuf::<512>::new();
    write_timestamp_prefix(&mut buf);
    let _ = writeln!(
        buf,
        "[RESTORE] ver={} pid={} tid={} {}",
        env!("CARGO_PKG_VERSION"),
        pid,
        tid,
        msg
    );
    buf.as_str().to_string()
}

pub fn log_restore_event(msg: &str) {
    let pid = unsafe { GetCurrentProcessId() };
    let tid = unsafe { GetCurrentThreadId() };
    let line = format_restore_log_line(pid, tid, msg);
    append_crash_log_text_to(&crash_log_path(), &line);
}

pub(crate) fn format_takeover_log_line(pid: u32, tid: u32, msg: &str) -> String {
    let mut buf = StackBuf::<512>::new();
    write_timestamp_prefix(&mut buf);
    let _ = writeln!(
        buf,
        "[TAKEOVER] ver={} pid={} tid={} {}",
        env!("CARGO_PKG_VERSION"),
        pid,
        tid,
        msg
    );
    buf.as_str().to_string()
}

pub fn log_takeover_event(msg: &str) {
    let pid = unsafe { GetCurrentProcessId() };
    let tid = unsafe { GetCurrentThreadId() };
    let line = format_takeover_log_line(pid, tid, msg);
    append_crash_log_text_to(&crash_log_path(), &line);
}

pub(super) fn log_panic_info(info: &std::panic::PanicHookInfo<'_>) {
    let now_ms = unsafe { GetTickCount64() };
    let pid = unsafe { GetCurrentProcessId() };
    let tid = unsafe { GetCurrentThreadId() };
    let cur_thread = std::thread::current();
    let thread_name = cur_thread.name().unwrap_or("<unnamed>");

    let loc = info
        .location()
        .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
        .unwrap_or_else(|| "<unknown>".to_string());

    let payload = if let Some(s) = info.payload().downcast_ref::<&str>() {
        *s
    } else if let Some(s) = info.payload().downcast_ref::<String>() {
        s.as_str()
    } else {
        "<non-string payload>"
    };
    let payload_trimmed = if payload.len() > 512 {
        let mut end = 512;
        while !payload.is_char_boundary(end) {
            end -= 1;
        }
        &payload[..end]
    } else {
        payload
    };

    let mut bc = String::new();
    write_breadcrumbs(&mut bc, now_ms);

    let bt = Backtrace::force_capture().to_string();
    let bt_trimmed = if bt.len() > MAX_BACKTRACE_LOG_BYTES {
        let mut end = MAX_BACKTRACE_LOG_BYTES;
        while !bt.is_char_boundary(end) {
            end -= 1;
        }
        &bt[..end]
    } else {
        bt.as_str()
    };

    let mut hdr = StackBuf::<256>::new();
    write_timestamp_prefix(&mut hdr);
    let entry = format!(
        "{}[PANIC] ver={} pid={} tid={} thread={} loc={} msg={} {}\nBacktrace:\n{}\n",
        hdr.as_str(),
        env!("CARGO_PKG_VERSION"),
        pid,
        tid,
        thread_name,
        loc,
        payload_trimmed,
        bc,
        bt_trimmed
    );
    append_crash_log_text_to(&crash_log_path(), &entry);
}

#[repr(C)]
struct RawExceptionRecord {
    exception_code: u32,
    exception_flags: u32,
    next: *const RawExceptionRecord,
    exception_address: *const std::ffi::c_void,
}

#[repr(C)]
struct RawExceptionPointers {
    exception_record: *const RawExceptionRecord,
    context_record: *const std::ffi::c_void,
}

pub(super) unsafe fn log_seh_exception_no_alloc(info: *const std::ffi::c_void) {
    let Some(path_w) = CRASH_LOG_PATH_W.get() else {
        return;
    };
    let mut code = 0u32;
    let mut addr = 0usize;
    if !info.is_null() {
        let ptrs = &*(info as *const RawExceptionPointers);
        if !ptrs.exception_record.is_null() {
            let rec = &*ptrs.exception_record;
            code = rec.exception_code;
            addr = rec.exception_address as usize;
        }
    }

    let now_ms = GetTickCount64();
    let pid = GetCurrentProcessId();
    let tid = GetCurrentThreadId();
    let mut buf = StackBuf::<512>::new();
    write_timestamp_prefix(&mut buf);
    let _ = write!(
        buf,
        "[SEH] ver={} pid={} tid={} code=0x{:08X} addr=0x{:X} ",
        env!("CARGO_PKG_VERSION"),
        pid,
        tid,
        code,
        addr
    );
    write_breadcrumbs(&mut buf, now_ms);
    let _ = writeln!(buf);

    let Some(write_file_fn) = KERNEL32_WRITE_FILE.get().and_then(|f| *f) else {
        return;
    };
    let desired_access = FILE_APPEND_DATA.0 | GENERIC_WRITE.0;
    if let Ok(h) = CreateFileW(
        PCWSTR(path_w.as_ptr()),
        desired_access,
        FILE_SHARE_READ | FILE_SHARE_WRITE,
        None,
        OPEN_ALWAYS,
        FILE_ATTRIBUTE_NORMAL,
        None,
    ) {
        let bytes = buf.as_bytes();
        let mut written = 0u32;
        let _ = write_file_fn(
            h,
            bytes.as_ptr() as *const std::ffi::c_void,
            bytes.len() as u32,
            &mut written,
            std::ptr::null_mut(),
        );
        let _ = CloseHandle(h);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stack_buf_truncates_cleanly_without_panicking() {
        let mut buf = StackBuf::<12>::new();
        let _ = write!(buf, "hello world from batten");
        assert_eq!(buf.as_str(), "hello world ");
        let mut utf8_buf = StackBuf::<5>::new();
        let _ = write!(utf8_buf, "ab中文c");
        assert_eq!(utf8_buf.as_str(), "ab中");
    }

    #[test]
    fn op_breadcrumb_guard_tracks_and_restores_nested_in_flight_state() {
        assert_eq!(
            DiagOp::from_u32(LAST_OP_IN_FLIGHT.load(Ordering::Acquire)),
            DiagOp::None
        );
        {
            let _outer = enter_diag_op(DiagOp::RebuildMonitors, 2);
            assert_eq!(
                DiagOp::from_u32(LAST_OP_IN_FLIGHT.load(Ordering::Acquire)),
                DiagOp::RebuildMonitors
            );
            assert_eq!(
                DiagOp::from_u32(LAST_OP_CODE.load(Ordering::Acquire)),
                DiagOp::RebuildMonitors
            );
            {
                let _inner = enter_diag_op(DiagOp::DCompRecover, 0x887A_0005);
                assert_eq!(
                    DiagOp::from_u32(LAST_OP_IN_FLIGHT.load(Ordering::Acquire)),
                    DiagOp::DCompRecover
                );
                assert_eq!(LAST_OP_DETAIL.load(Ordering::Acquire), 0x887A_0005);
            }
            assert_eq!(
                DiagOp::from_u32(LAST_OP_IN_FLIGHT.load(Ordering::Acquire)),
                DiagOp::RebuildMonitors
            );
        }
        assert_eq!(
            DiagOp::from_u32(LAST_OP_IN_FLIGHT.load(Ordering::Acquire)),
            DiagOp::None
        );
        assert_eq!(
            DiagOp::from_u32(LAST_OP_CODE.load(Ordering::Acquire)),
            DiagOp::DCompRecover
        );
    }

    #[test]
    fn append_crash_log_creates_appends_and_rotates_over_limit() {
        let dir = crate::test_support::TempTestDir::new("batten-crash-diag-test");
        let path = dir.path().join("crash.log");

        append_crash_log_text_to(&path, "first-line\n");
        append_crash_log_text_to(&path, "second-line\n");
        let initial = fs::read_to_string(&path).expect("read initial crash log");
        assert!(initial.contains("first-line"));
        assert!(initial.contains("second-line"));

        let chunk = format!("{}\n", "X".repeat(1023));
        for _ in 0..550 {
            append_crash_log_text_to(&path, &chunk);
        }
        append_crash_log_text_to(&path, "newest-marker-entry\n");

        let meta = fs::metadata(&path).expect("metadata after rotate");
        assert!(meta.len() <= MAX_CRASH_LOG_BYTES + 1024);
        let final_text = fs::read_to_string(&path).expect("read rotated crash log");
        assert!(final_text.contains("newest-marker-entry"));
        assert!(!final_text.contains("first-line"));
    }

    #[test]
    fn format_restore_log_line_includes_restore_tag_and_appends_cleanly() {
        let dir = crate::test_support::TempTestDir::new("batten-restore-diag-test");
        let path = dir.path().join("crash.log");

        let line = format_restore_log_line(4242, 77, "all_bars_ok=true auto_ok=true");
        assert!(line.contains("[RESTORE] ver="));
        assert!(line.contains("pid=4242 tid=77 all_bars_ok=true auto_ok=true"));
        assert!(line.ends_with('\n'));

        append_crash_log_text_to(&path, &line);
        let written = fs::read_to_string(&path).expect("read restore diag log");
        assert_eq!(written, line);
    }

    #[test]
    fn format_takeover_log_line_includes_takeover_tag() {
        let line = format_takeover_log_line(1234, 56, "deferred reason=waiting_xaml_bridge");
        assert!(line.contains("[TAKEOVER] ver="));
        assert!(line.contains("pid=1234 tid=56 deferred reason=waiting_xaml_bridge"));
        assert!(line.ends_with('\n'));
    }

    #[test]
    fn log_slow_op_event_to_filters_below_threshold_and_formats_stall_line() {
        let dir = crate::test_support::TempTestDir::new("batten-stall-diag-test");
        let path = dir.path().join("crash.log");

        assert!(!log_slow_op_event_to(
            &path,
            "slow_tick",
            SLOW_OP_LOG_THRESHOLD_MS - 1,
            "luma_ms=10"
        ));
        assert!(!path.exists());

        assert!(log_slow_op_event_to(
            &path,
            "slow_tick",
            SLOW_OP_LOG_THRESHOLD_MS,
            "fs_ms=1 luma_ms=499"
        ));
        let written = fs::read_to_string(&path).expect("read stall diag log");
        assert!(written.contains("[STALL] ver="));
        assert!(written.contains("phase=slow_tick total_ms=500 fs_ms=1 luma_ms=499"));
        assert!(written.ends_with('\n'));
    }
}
