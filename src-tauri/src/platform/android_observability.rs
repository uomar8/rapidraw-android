use jni::JNIEnv;
use jni::objects::{JClass, JString};
use jni::sys::jlong;
use std::ffi::CStr;
use std::fs;
use std::io::Read;
use std::os::fd::FromRawFd;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{Mutex, Once, OnceLock};

#[link(name = "log")]
unsafe extern "C" {
    fn __android_log_write(
        prio: libc::c_int,
        tag: *const libc::c_char,
        text: *const libc::c_char,
    ) -> libc::c_int;
}

const ANDROID_LOG_INFO: libc::c_int = 4;
const ANDROID_LOG_ERROR: libc::c_int = 6;
const LOG_TAG: &[u8] = b"RapidRAW\0";

pub const LAST_LOG_NAME: &str = "rapidraw-last.log";
pub const PREV_LOG_NAME: &str = "rapidraw-prev.log";
pub const CRASH_LOG_NAME: &str = "rapidraw-crash.log";
pub const CRASH_FLAG_NAME: &str = "crash-pending.flag";

static INIT_ONCE: Once = Once::new();
static LOG_DIR: OnceLock<PathBuf> = OnceLock::new();
static LAST_LOG_FD: AtomicI32 = AtomicI32::new(-1);
static CRASH_IN_PROGRESS: AtomicBool = AtomicBool::new(false);

static mut CRASH_PATH_CSTR: [u8; 512] = [0; 512];
static mut FLAG_PATH_CSTR: [u8; 512] = [0; 512];
static mut VERSION_HEADER: [u8; 256] = [0; 256];
static mut VERSION_HEADER_LEN: usize = 0;

// Dedicated alternate signal stack (64 KiB) so stack-overflow SIGSEGVs still log cleanly.
static mut SIGALT_STACK: [u8; 65536] = [0; 65536];

static FILE_WRITE_LOCK: Mutex<()> = Mutex::new(());

pub fn android_log_dir() -> Option<PathBuf> {
    LOG_DIR.get().cloned()
}

pub fn init(ext_files_dir: &str, version_name: &str, version_code: i64) {
    INIT_ONCE.call_once(|| {
        init_inner(Path::new(ext_files_dir), version_name, version_code);
    });
}

fn init_inner(ext_dir: &Path, version_name: &str, version_code: i64) {
    let _ = fs::create_dir_all(ext_dir);
    let _ = LOG_DIR.set(ext_dir.to_path_buf());

    let last_path = ext_dir.join(LAST_LOG_NAME);
    let prev_path = ext_dir.join(PREV_LOG_NAME);
    let crash_path = ext_dir.join(CRASH_LOG_NAME);
    let flag_path = ext_dir.join(CRASH_FLAG_NAME);

    // Rotate previous session log: last -> prev
    if last_path.exists() {
        let _ = fs::remove_file(&prev_path);
        let _ = fs::rename(&last_path, &prev_path);
    }

    store_cstr(unsafe { &mut *std::ptr::addr_of_mut!(CRASH_PATH_CSTR) }, &crash_path);
    store_cstr(unsafe { &mut *std::ptr::addr_of_mut!(FLAG_PATH_CSTR) }, &flag_path);

    let header = format!(
        "[RapidRAW] {} (v{}) abi=arm64-v8a pid={}\n",
        version_name,
        version_code,
        std::process::id()
    );
    unsafe {
        let hdr_bytes = header.as_bytes();
        let copy_len = hdr_bytes.len().min(255);
        std::ptr::copy_nonoverlapping(
            hdr_bytes.as_ptr(),
            std::ptr::addr_of_mut!(VERSION_HEADER) as *mut u8,
            copy_len,
        );
        VERSION_HEADER_LEN = copy_len;
    }

    if let Some(last_cstr) = path_to_cstring_bytes(&last_path) {
        let fd = unsafe {
            libc::open(
                last_cstr.as_ptr() as *const libc::c_char,
                libc::O_CREAT | libc::O_WRONLY | libc::O_TRUNC | libc::O_CLOEXEC,
                0o644,
            )
        };
        if fd >= 0 {
            LAST_LOG_FD.store(fd, Ordering::Release);
            unsafe {
                let _ = write_all_raw(fd, header.as_bytes());
                let _ = libc::fsync(fd);
            }
        }
    }

    install_stdio_tee();
    install_signal_handlers();

    unsafe {
        let msg = format!("Observability initialized: {} (v{}) dir={}\0", version_name, version_code, ext_dir.display());
        __android_log_write(
            ANDROID_LOG_INFO,
            LOG_TAG.as_ptr() as *const libc::c_char,
            msg.as_ptr() as *const libc::c_char,
        );
    }
}

fn path_to_cstring_bytes(path: &Path) -> Option<Vec<u8>> {
    let s = path.to_str()?;
    let mut bytes = Vec::with_capacity(s.len() + 1);
    bytes.extend_from_slice(s.as_bytes());
    bytes.push(0);
    Some(bytes)
}

fn store_cstr(dst: &mut [u8; 512], path: &Path) {
    dst.fill(0);
    if let Some(s) = path.to_str() {
        let bytes = s.as_bytes();
        let n = bytes.len().min(511);
        dst[..n].copy_from_slice(&bytes[..n]);
        dst[n] = 0;
    }
}

fn install_stdio_tee() {
    let mut fds = [-1i32; 2];
    if unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC) } != 0 {
        return;
    }
    let read_fd = fds[0];
    let write_fd = fds[1];

    unsafe {
        libc::dup2(write_fd, libc::STDOUT_FILENO);
        libc::dup2(write_fd, libc::STDERR_FILENO);
        if write_fd > libc::STDERR_FILENO {
            libc::close(write_fd);
        }
    }

    let _ = std::thread::Builder::new()
        .name("rapidraw-log-tee".to_string())
        .spawn(move || {
            let mut reader = unsafe { fs::File::from_raw_fd(read_fd) };
            let mut buf = [0u8; 4096];
            let mut line_buf = Vec::with_capacity(512);
            loop {
                match reader.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        let chunk = &buf[..n];
                        let log_fd = LAST_LOG_FD.load(Ordering::Acquire);
                        if log_fd >= 0 {
                            let _guard = FILE_WRITE_LOCK.lock();
                            unsafe {
                                let _ = write_all_raw(log_fd, chunk);
                            }
                        }
                        for &b in chunk {
                            if b == b'\n' || line_buf.len() >= 900 {
                                if !line_buf.is_empty() {
                                    line_buf.push(0);
                                    unsafe {
                                        __android_log_write(
                                            ANDROID_LOG_INFO,
                                            LOG_TAG.as_ptr() as *const libc::c_char,
                                            line_buf.as_ptr() as *const libc::c_char,
                                        );
                                    }
                                    line_buf.clear();
                                }
                            } else if b != 0 {
                                line_buf.push(b);
                            }
                        }
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                    Err(_) => break,
                }
            }
        });
}

fn install_signal_handlers() {
    unsafe {
        let alt_stack = libc::stack_t {
            ss_sp: std::ptr::addr_of_mut!(SIGALT_STACK) as *mut libc::c_void,
            ss_flags: 0,
            ss_size: 65536,
        };
        let _ = libc::sigaltstack(&alt_stack, std::ptr::null_mut());

        let mut sa: libc::sigaction = std::mem::zeroed();
        libc::sigemptyset(&mut sa.sa_mask);
        sa.sa_flags = libc::SA_SIGINFO | libc::SA_ONSTACK;
        sa.sa_sigaction = crash_signal_handler as *const () as usize;

        for sig in [
            libc::SIGSEGV,
            libc::SIGABRT,
            libc::SIGBUS,
            libc::SIGFPE,
            libc::SIGILL,
            libc::SIGTRAP,
        ] {
            libc::sigaction(sig, &sa, std::ptr::null_mut());
        }
    }
}

extern "C" fn crash_signal_handler(
    sig: libc::c_int,
    info: *mut libc::siginfo_t,
    uctx: *mut libc::c_void,
) {
    if CRASH_IN_PROGRESS.swap(true, Ordering::SeqCst) {
        unsafe { libc::_exit(128 + sig) };
    }

    let mut w = StackWriter::new();
    let hdr_len = unsafe { VERSION_HEADER_LEN };
    if hdr_len > 0 {
        let hdr_slice = unsafe { &(&*std::ptr::addr_of!(VERSION_HEADER))[..hdr_len] };
        w.write_bytes(hdr_slice);
    }

    w.write_str("=== NATIVE SIGNAL CRASH ===\n");
    w.write_str("signal=");
    w.write_i64(sig as i64);
    w.write_str(" (");
    w.write_str(signal_name(sig));
    w.write_str(")\n");

    if !info.is_null() {
        let si = unsafe { &*info };
        w.write_str("si_code=");
        w.write_i64(si.si_code as i64);
        w.write_str(" si_addr=0x");
        w.write_hex_u64(unsafe { si.si_addr() } as usize as u64);
        w.write_str("\n");
    }

    #[cfg(target_arch = "aarch64")]
    if !uctx.is_null() {
        let uc = unsafe { &*(uctx as *const libc::ucontext_t) };
        let pc = uc.uc_mcontext.pc;
        let lr = uc.uc_mcontext.regs[30];
        let sp = uc.uc_mcontext.sp;
        let fault = uc.uc_mcontext.fault_address;
        let pstate = uc.uc_mcontext.pstate;

        w.write_str("pc=0x");
        w.write_hex_u64(pc);
        w.write_str(" lr=0x");
        w.write_hex_u64(lr);
        w.write_str(" sp=0x");
        w.write_hex_u64(sp);
        w.write_str("\nfault_address=0x");
        w.write_hex_u64(fault);
        w.write_str(" pstate=0x");
        w.write_hex_u64(pstate);
        w.write_str("\n");

        write_dladdr_line(&mut w, "PC", pc);
        write_dladdr_line(&mut w, "LR", lr);

        w.write_str("x0=0x");
        w.write_hex_u64(uc.uc_mcontext.regs[0]);
        w.write_str(" x1=0x");
        w.write_hex_u64(uc.uc_mcontext.regs[1]);
        w.write_str(" x2=0x");
        w.write_hex_u64(uc.uc_mcontext.regs[2]);
        w.write_str(" x29=0x");
        w.write_hex_u64(uc.uc_mcontext.regs[29]);
        w.write_str("\n");
    }

    let payload = w.as_bytes();

    unsafe {
        let crash_ptr = std::ptr::addr_of!(CRASH_PATH_CSTR) as *const libc::c_char;
        if *crash_ptr != 0 {
            let cfd = libc::open(
                crash_ptr,
                libc::O_CREAT | libc::O_WRONLY | libc::O_TRUNC | libc::O_CLOEXEC,
                0o644,
            );
            if cfd >= 0 {
                let _ = write_all_raw(cfd, payload);
                let _ = libc::fsync(cfd);
                libc::close(cfd);
            }
        }

        let flag_ptr = std::ptr::addr_of!(FLAG_PATH_CSTR) as *const libc::c_char;
        if *flag_ptr != 0 {
            let ffd = libc::open(
                flag_ptr,
                libc::O_CREAT | libc::O_WRONLY | libc::O_TRUNC | libc::O_CLOEXEC,
                0o644,
            );
            if ffd >= 0 {
                let _ = write_all_raw(ffd, b"signal\n");
                let _ = libc::fsync(ffd);
                libc::close(ffd);
            }
        }

        let log_fd = LAST_LOG_FD.load(Ordering::Relaxed);
        if log_fd >= 0 {
            let _ = write_all_raw(log_fd, payload);
            let _ = libc::fsync(log_fd);
        }

        // Write final nul-terminated copy to logcat if it fits in stack buffer
        if let Some(c_msg) = w.as_cstr_bytes() {
            __android_log_write(
                ANDROID_LOG_ERROR,
                LOG_TAG.as_ptr() as *const libc::c_char,
                c_msg.as_ptr() as *const libc::c_char,
            );
        }

        libc::_exit(128 + sig);
    }
}

#[cfg(target_arch = "aarch64")]
unsafe fn read_insn_if_aligned(addr: u64, dli: &libc::Dl_info) -> Option<u32> {
    if addr == 0 || (addr & 3) != 0 || dli.dli_fbase.is_null() {
        return None;
    }
    Some(unsafe { *(addr as *const u32) })
}

#[cfg(target_arch = "aarch64")]
fn write_dladdr_line(w: &mut StackWriter, label: &str, addr: u64) {
    w.write_str(label);
    w.write_str(": 0x");
    w.write_hex_u64(addr);
    let mut dli: libc::Dl_info = unsafe { std::mem::zeroed() };
    let ok = unsafe { libc::dladdr(addr as usize as *const libc::c_void, &mut dli) };
    if ok != 0 {
        let base = dli.dli_fbase as usize as u64;
        w.write_str(" offset=0x");
        w.write_hex_u64(addr.saturating_sub(base));
        if !dli.dli_fname.is_null() {
            w.write_str(" dso=");
            w.write_cstr(dli.dli_fname);
        }
        if !dli.dli_sname.is_null() {
            w.write_str(" sym=");
            w.write_cstr(dli.dli_sname);
        }
        if label == "PC"
            && let Some(insn) = unsafe { read_insn_if_aligned(addr, &dli) }
        {
            w.write_str(" raw_insn=0x");
            w.write_hex_u64(insn as u64);
        }
    } else {
        w.write_str(" (dladdr unresolved)");
    }
    w.write_str("\n");
}

pub fn record_panic(location: &str, message: &str) {
    let hdr_len = unsafe { VERSION_HEADER_LEN };
    let hdr = if hdr_len > 0 {
        let s = unsafe { &(&*std::ptr::addr_of!(VERSION_HEADER))[..hdr_len] };
        String::from_utf8_lossy(s).into_owned()
    } else {
        String::new()
    };
    let report = format!(
        "{}=== RUST PANIC ===\nlocation: {}\nmessage: {}\n",
        hdr, location, message
    );

    if let Some(dir) = LOG_DIR.get() {
        let _guard = FILE_WRITE_LOCK.lock();
        let _ = fs::write(dir.join(CRASH_LOG_NAME), report.as_bytes());
        let _ = fs::write(dir.join(CRASH_FLAG_NAME), b"panic\n");
    }

    let log_fd = LAST_LOG_FD.load(Ordering::Acquire);
    if log_fd >= 0 {
        let _guard = FILE_WRITE_LOCK.lock();
        unsafe {
            let _ = write_all_raw(log_fd, report.as_bytes());
            let _ = libc::fsync(log_fd);
        }
    }

    let mut c_report = report.into_bytes();
    c_report.push(0);
    unsafe {
        __android_log_write(
            ANDROID_LOG_ERROR,
            LOG_TAG.as_ptr() as *const libc::c_char,
            c_report.as_ptr() as *const libc::c_char,
        );
    }
}

fn signal_name(sig: libc::c_int) -> &'static str {
    match sig {
        libc::SIGSEGV => "SIGSEGV",
        libc::SIGABRT => "SIGABRT",
        libc::SIGBUS => "SIGBUS",
        libc::SIGFPE => "SIGFPE",
        libc::SIGILL => "SIGILL",
        libc::SIGTRAP => "SIGTRAP",
        _ => "UNKNOWN",
    }
}

unsafe fn write_all_raw(fd: libc::c_int, data: &[u8]) -> isize {
    let mut off = 0usize;
    while off < data.len() {
        let n = unsafe {
            libc::write(
                fd,
                data[off..].as_ptr() as *const libc::c_void,
                data.len() - off,
            )
        };
        if n <= 0 {
            break;
        }
        off += n as usize;
    }
    off as isize
}

struct StackWriter {
    buf: [u8; 4096],
    len: usize,
}

impl StackWriter {
    const fn new() -> Self {
        Self {
            buf: [0; 4096],
            len: 0,
        }
    }

    fn write_bytes(&mut self, bytes: &[u8]) {
        let rem = self.buf.len().saturating_sub(1 + self.len);
        let n = bytes.len().min(rem);
        self.buf[self.len..self.len + n].copy_from_slice(&bytes[..n]);
        self.len += n;
    }

    fn write_str(&mut self, s: &str) {
        self.write_bytes(s.as_bytes());
    }

    fn write_cstr(&mut self, ptr: *const libc::c_char) {
        if ptr.is_null() {
            return;
        }
        let s = unsafe { CStr::from_ptr(ptr) };
        self.write_bytes(s.to_bytes());
    }

    fn write_i64(&mut self, mut val: i64) {
        if val < 0 {
            self.write_str("-");
            val = val.wrapping_neg();
        }
        self.write_u64(val as u64);
    }

    fn write_u64(&mut self, mut val: u64) {
        let mut tmp = [0u8; 20];
        let mut i = tmp.len();
        if val == 0 {
            self.write_str("0");
            return;
        }
        while val > 0 {
            i -= 1;
            tmp[i] = b'0' + (val % 10) as u8;
            val /= 10;
        }
        self.write_bytes(&tmp[i..]);
    }

    fn write_hex_u64(&mut self, val: u64) {
        const HEX: &[u8; 16] = b"0123456789abcdef";
        let mut tmp = [0u8; 16];
        for i in 0..16 {
            let shift = (15 - i) * 4;
            tmp[i] = HEX[((val >> shift) & 0xf) as usize];
        }
        // Trim leading zeros but keep at least 1 digit
        let first_nz = tmp.iter().position(|&c| c != b'0').unwrap_or(15);
        self.write_bytes(&tmp[first_nz..]);
    }

    fn as_bytes(&self) -> &[u8] {
        &self.buf[..self.len]
    }

    fn as_cstr_bytes(&mut self) -> Option<&[u8]> {
        if self.len < self.buf.len() {
            self.buf[self.len] = 0;
            Some(&self.buf[..=self.len])
        } else {
            None
        }
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_CyberTimon_RapidRAW_MainActivity_nativeInitObservability(
    mut env: JNIEnv,
    _class: JClass,
    ext_files_dir: JString,
    version_name: JString,
    version_code: jlong,
) {
    let ext_dir: String = env
        .get_string(&ext_files_dir)
        .map(Into::into)
        .unwrap_or_else(|_| "/data/local/tmp".to_string());
    let ver_name: String = env
        .get_string(&version_name)
        .map(Into::into)
        .unwrap_or_else(|_| "0.0.1".to_string());
    init(&ext_dir, &ver_name, version_code as i64);
}
