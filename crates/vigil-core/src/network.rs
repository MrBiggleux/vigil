//! Network use per process.
//!
//! - Connections per process: the TCP and UDP tables of the IP helper API
//!   (`GetExtendedTcpTable` / `GetExtendedUdpTable`), readable by any user.
//! - Bytes per process: Windows has no counter a normal user can read. The
//!   kernel reports every packet through ETW (provider Microsoft-Windows-
//!   Kernel-Network), the source of Resource Monitor; listening to it needs
//!   administrator rights or membership of the "Performance Log Users" group.
//!   When the trace can't start, only connections are known and
//!   `NetworkStats::per_app` tells the UI so.
//!
//! The parsing and the accumulation are plain functions, tested on any OS.

use std::collections::HashMap;

/// Which way bytes went, from the computer's point of view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Sent,
    Received,
}

/// Kernel-Network event ids carrying a payload size: TCP and UDP, IPv4 and IPv6.
/// (10/11 TCPv4 send/receive, 26/27 TCPv6, 42/43 UDPv4, 58/59 UDPv6.)
pub fn direction_of(event_id: u16) -> Option<Direction> {
    match event_id {
        10 | 26 | 42 | 58 => Some(Direction::Sent),
        11 | 27 | 43 | 59 => Some(Direction::Received),
        _ => None,
    }
}

/// Every send / receive event starts with the process id then the size, both
/// little-endian u32.
pub fn parse_payload(data: &[u8]) -> Option<(u32, u32)> {
    let pid = u32::from_le_bytes(data.get(0..4)?.try_into().ok()?);
    let size = u32::from_le_bytes(data.get(4..8)?.try_into().ok()?);
    Some((pid, size))
}

/// Bytes counted per process since the last `take`.
#[derive(Debug, Default)]
pub struct ByteCounter {
    per_pid: HashMap<u32, (u64, u64)>,
    events: u64,
}

impl ByteCounter {
    pub fn add(&mut self, pid: u32, size: u32, dir: Direction) {
        let entry = self.per_pid.entry(pid).or_default();
        match dir {
            Direction::Received => entry.0 += size as u64,
            Direction::Sent => entry.1 += size as u64,
        }
        self.events += 1;
    }

    /// Counts events from a raw ETW record (id + user data).
    pub fn add_event(&mut self, event_id: u16, data: &[u8]) {
        if let (Some(dir), Some((pid, size))) = (direction_of(event_id), parse_payload(data)) {
            self.add(pid, size, dir);
        }
    }

    /// Events seen since the trace started (not reset by `take`).
    pub fn events(&self) -> u64 {
        self.events
    }

    /// (received, sent) bytes per process since the previous call.
    pub fn take(&mut self) -> HashMap<u32, (u64, u64)> {
        std::mem::take(&mut self.per_pid)
    }
}

/// Bytes over `elapsed` seconds → bytes per second.
pub fn rate(bytes: u64, elapsed: f64) -> u64 {
    if elapsed <= 0.0 {
        0
    } else {
        (bytes as f64 / elapsed) as u64
    }
}

/// What the sampler reads at each tick.
#[derive(Debug, Default)]
pub struct NetSample {
    /// Open TCP connections (not listening sockets) and UDP endpoints per process.
    pub connections: HashMap<u32, u32>,
    /// (received, sent) bytes per process since the previous sample.
    pub bytes: HashMap<u32, (u64, u64)>,
    /// True when `bytes` is measured (the trace is running and delivering).
    pub per_app: bool,
}

/// Connections per process are re-read at most this often: the four tables
/// (TCP and UDP, IPv4 and IPv6) cost several system calls and buffers, and
/// connection counts move slowly compared with the 1–2 s tick.
#[cfg(windows)]
const CONNECTIONS_EVERY: std::time::Duration = std::time::Duration::from_secs(3);

/// Per-process network meter: owns the ETW trace on Windows.
pub struct NetMeter {
    #[cfg(windows)]
    trace: Option<etw::Trace>,
    #[cfg(windows)]
    connections: Option<(std::time::Instant, HashMap<u32, u32>)>,
}

impl NetMeter {
    /// Starts measuring. Never fails: without the rights for the trace, only
    /// connections are counted.
    pub fn new() -> Self {
        Self {
            #[cfg(windows)]
            trace: etw::Trace::start(),
            #[cfg(windows)]
            connections: None,
        }
    }

    pub fn sample(&mut self) -> NetSample {
        #[cfg(windows)]
        {
            let (bytes, per_app) = match &self.trace {
                Some(t) => (t.take(), t.delivering()),
                None => (HashMap::new(), false),
            };
            let fresh = self
                .connections
                .as_ref()
                .is_some_and(|(at, _)| at.elapsed() < CONNECTIONS_EVERY);
            if !fresh {
                self.connections = Some((std::time::Instant::now(), tables::connections()));
            }
            NetSample {
                connections: self
                    .connections
                    .as_ref()
                    .map(|(_, c)| c.clone())
                    .unwrap_or_default(),
                bytes,
                per_app,
            }
        }
        #[cfg(not(windows))]
        NetSample::default()
    }
}

impl Default for NetMeter {
    fn default() -> Self {
        Self::new()
    }
}

/// Stops the network trace, if any. Call it when the app exits: a real-time
/// ETW session outlives its process otherwise (the next start also cleans up
/// one left behind by a crash).
pub fn shutdown() {
    #[cfg(windows)]
    etw::stop_session();
}

#[cfg(windows)]
mod tables {
    use std::collections::HashMap;
    use std::ffi::c_void;

    use windows_sys::Win32::NetworkManagement::IpHelper::{
        GetExtendedTcpTable, GetExtendedUdpTable, MIB_TCP6ROW_OWNER_PID, MIB_TCPROW_OWNER_PID,
        MIB_UDP6ROW_OWNER_PID, MIB_UDPROW_OWNER_PID, TCP_TABLE_OWNER_PID_ALL, UDP_TABLE_OWNER_PID,
    };

    const AF_INET: u32 = 2;
    const AF_INET6: u32 = 23;
    const ERROR_INSUFFICIENT_BUFFER: u32 = 122;
    const MIB_TCP_STATE_LISTEN: u32 = 2;

    /// Calls a "get table" function, growing the buffer until it fits. The
    /// buffer is made of u64 so the rows are suitably aligned.
    fn table(get: impl Fn(*mut c_void, *mut u32) -> u32) -> Option<Vec<u64>> {
        let mut size: u32 = 16 * 1024;
        for _ in 0..4 {
            let mut buf = vec![0u64; (size as usize).div_ceil(8)];
            match get(buf.as_mut_ptr().cast(), &mut size) {
                0 => return Some(buf),
                ERROR_INSUFFICIENT_BUFFER => size += 4096,
                _ => return None,
            }
        }
        None
    }

    /// Rows after the `dwNumEntries` header (u32, padded to the row alignment).
    ///
    /// SAFETY: `buf` must hold a table returned by the API for rows of type `R`.
    unsafe fn rows<R: Copy>(buf: &[u64]) -> Vec<R> {
        let bytes = buf.len() * 8;
        let count = unsafe { *(buf.as_ptr() as *const u32) } as usize;
        let offset = std::mem::align_of::<R>().max(4);
        let fits = (bytes.saturating_sub(offset)) / std::mem::size_of::<R>();
        let first = unsafe { (buf.as_ptr() as *const u8).add(offset) as *const R };
        (0..count.min(fits))
            .map(|i| unsafe { *first.add(i) })
            .collect()
    }

    pub fn connections() -> HashMap<u32, u32> {
        let mut per_pid: HashMap<u32, u32> = HashMap::new();
        let mut count = |pid: u32| *per_pid.entry(pid).or_default() += 1;

        // SAFETY: each call gets a writable buffer and its size; rows are read
        // only within what the API filled in.
        unsafe {
            let tcp =
                |af| table(|p, s| GetExtendedTcpTable(p, s, 0, af, TCP_TABLE_OWNER_PID_ALL, 0));
            let udp = |af| table(|p, s| GetExtendedUdpTable(p, s, 0, af, UDP_TABLE_OWNER_PID, 0));
            if let Some(buf) = tcp(AF_INET) {
                for r in rows::<MIB_TCPROW_OWNER_PID>(&buf) {
                    if r.dwState != MIB_TCP_STATE_LISTEN {
                        count(r.dwOwningPid);
                    }
                }
            }
            if let Some(buf) = tcp(AF_INET6) {
                for r in rows::<MIB_TCP6ROW_OWNER_PID>(&buf) {
                    if r.dwState != MIB_TCP_STATE_LISTEN {
                        count(r.dwOwningPid);
                    }
                }
            }
            if let Some(buf) = udp(AF_INET) {
                for r in rows::<MIB_UDPROW_OWNER_PID>(&buf) {
                    count(r.dwOwningPid);
                }
            }
            if let Some(buf) = udp(AF_INET6) {
                for r in rows::<MIB_UDP6ROW_OWNER_PID>(&buf) {
                    count(r.dwOwningPid);
                }
            }
        }
        per_pid.remove(&0);
        per_pid
    }
}

#[cfg(windows)]
mod etw {
    use std::collections::HashMap;
    use std::mem::size_of;
    use std::sync::{Arc, Mutex, OnceLock};
    use std::time::{Duration, Instant};

    use windows_sys::core::GUID;
    use windows_sys::Win32::System::Diagnostics::Etw::{
        CloseTrace, ControlTraceW, EnableTraceEx2, OpenTraceW, ProcessTrace, StartTraceW,
        CONTROLTRACE_HANDLE, EVENT_CONTROL_CODE_ENABLE_PROVIDER, EVENT_RECORD,
        EVENT_TRACE_CONTROL_STOP, EVENT_TRACE_LOGFILEW, EVENT_TRACE_PROPERTIES,
        EVENT_TRACE_REAL_TIME_MODE, PROCESSTRACE_HANDLE, PROCESS_TRACE_MODE_EVENT_RECORD,
        PROCESS_TRACE_MODE_REAL_TIME, TRACE_LEVEL_INFORMATION, WNODE_FLAG_TRACED_GUID,
    };

    use super::ByteCounter;

    /// Microsoft-Windows-Kernel-Network.
    const KERNEL_NETWORK: GUID = GUID::from_u128(0x7dd42a49_5329_4832_8dfd_43d979153a88);
    /// KERNEL_NETWORK_KEYWORD_IPV4 | KERNEL_NETWORK_KEYWORD_IPV6.
    const KEYWORDS: u64 = 0x10 | 0x20;
    const SESSION: &str = "Vigil-Network";
    const INVALID_HANDLE: u64 = u64::MAX;
    /// Without a single event this long after the start, the trace is not
    /// delivering (the provider can be refused even when the session starts).
    const GRACE: Duration = Duration::from_secs(30);

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// EVENT_TRACE_PROPERTIES followed by room for the session name, in a
    /// u64 buffer so the struct is aligned.
    struct Properties(Vec<u64>);

    impl Properties {
        fn new() -> Self {
            let name_bytes = (SESSION.len() + 1) * 2;
            let total = size_of::<EVENT_TRACE_PROPERTIES>() + name_bytes;
            let mut buf = vec![0u64; total.div_ceil(8)];
            let p = buf.as_mut_ptr() as *mut EVENT_TRACE_PROPERTIES;
            // SAFETY: the buffer is zeroed, aligned and large enough.
            unsafe {
                (*p).Wnode.BufferSize = total as u32;
                (*p).Wnode.Flags = WNODE_FLAG_TRACED_GUID;
                (*p).Wnode.ClientContext = 1; // QPC timestamps
                (*p).LogFileMode = EVENT_TRACE_REAL_TIME_MODE;
                (*p).FlushTimer = 1;
                (*p).LoggerNameOffset = size_of::<EVENT_TRACE_PROPERTIES>() as u32;
            }
            Self(buf)
        }

        fn ptr(&mut self) -> *mut EVENT_TRACE_PROPERTIES {
            self.0.as_mut_ptr() as *mut EVENT_TRACE_PROPERTIES
        }
    }

    /// The running session, kept so `stop_session` can end it at exit.
    static RUNNING: OnceLock<Mutex<Option<u64>>> = OnceLock::new();

    pub fn stop_session() {
        let name = wide(SESSION);
        let mut props = Properties::new();
        // SAFETY: stopping by name with a valid properties buffer; harmless
        // when no such session exists.
        unsafe {
            ControlTraceW(
                CONTROLTRACE_HANDLE { Value: 0 },
                name.as_ptr(),
                props.ptr(),
                EVENT_TRACE_CONTROL_STOP,
            );
        }
        if let Some(m) = RUNNING.get() {
            if let Ok(mut h) = m.lock() {
                *h = None;
            }
        }
    }

    struct Shared {
        counter: Mutex<ByteCounter>,
    }

    pub struct Trace {
        shared: Arc<Shared>,
        started: Instant,
    }

    unsafe extern "system" fn on_event(record: *mut EVENT_RECORD) {
        // SAFETY: ETW hands a valid record for the duration of the call;
        // UserContext is the `Shared` leaked in `start` (kept alive by an Arc).
        unsafe {
            let r = &*record;
            if r.UserContext.is_null() || r.UserData.is_null() {
                return;
            }
            let shared = &*(r.UserContext as *const Shared);
            let data =
                std::slice::from_raw_parts(r.UserData as *const u8, r.UserDataLength as usize);
            if let Ok(mut c) = shared.counter.lock() {
                c.add_event(r.EventHeader.EventDescriptor.Id, data);
            }
        }
    }

    impl Trace {
        /// None when the session can't start (no rights) or the provider is refused.
        pub fn start() -> Option<Self> {
            // A session left behind by a crash keeps the name: end it first.
            stop_session();

            let name = wide(SESSION);
            let mut props = Properties::new();
            let mut handle = CONTROLTRACE_HANDLE { Value: 0 };
            // SAFETY: valid name and properties buffer.
            let err = unsafe { StartTraceW(&mut handle, name.as_ptr(), props.ptr()) };
            if err != 0 {
                return None;
            }
            // SAFETY: handle from StartTraceW, a static GUID, no parameters.
            let err = unsafe {
                EnableTraceEx2(
                    handle,
                    &KERNEL_NETWORK,
                    EVENT_CONTROL_CODE_ENABLE_PROVIDER,
                    TRACE_LEVEL_INFORMATION as u8,
                    KEYWORDS,
                    0,
                    0,
                    std::ptr::null(),
                )
            };
            if err != 0 {
                stop_session();
                return None;
            }

            let shared = Arc::new(Shared {
                counter: Mutex::new(ByteCounter::default()),
            });
            // The callback's context: one strong reference handed to the
            // consumer thread, released when ProcessTrace returns.
            let context = Arc::into_raw(shared.clone()) as *mut std::ffi::c_void;

            let mut logger = wide(SESSION);
            // SAFETY: EVENT_TRACE_LOGFILEW is plain data; zeroed is its default.
            let mut logfile: EVENT_TRACE_LOGFILEW = unsafe { std::mem::zeroed() };
            logfile.LoggerName = logger.as_mut_ptr();
            logfile.Anonymous1.ProcessTraceMode =
                PROCESS_TRACE_MODE_REAL_TIME | PROCESS_TRACE_MODE_EVENT_RECORD;
            logfile.Anonymous2.EventRecordCallback = Some(on_event);
            logfile.Context = context;
            // SAFETY: logfile is fully set up and outlives the call.
            let consumer: PROCESSTRACE_HANDLE = unsafe { OpenTraceW(&mut logfile) };
            if consumer.Value == INVALID_HANDLE {
                // SAFETY: reclaims the reference handed out above.
                unsafe { drop(Arc::from_raw(context as *const Shared)) };
                stop_session();
                return None;
            }

            let context_addr = context as usize;
            let spawned = std::thread::Builder::new()
                .name("vigil-net-trace".into())
                .spawn(move || {
                    // Blocks until the session stops (stop_session or exit).
                    // SAFETY: consumer is a handle from OpenTraceW.
                    unsafe {
                        ProcessTrace(&consumer, 1, std::ptr::null(), std::ptr::null());
                        CloseTrace(consumer);
                        drop(Arc::from_raw(context_addr as *const Shared));
                    }
                });
            if spawned.is_err() {
                // SAFETY: the thread never ran: close and reclaim here.
                unsafe {
                    CloseTrace(consumer);
                    drop(Arc::from_raw(context as *const Shared));
                }
                stop_session();
                return None;
            }

            let running = RUNNING.get_or_init(|| Mutex::new(None));
            if let Ok(mut h) = running.lock() {
                *h = Some(handle.Value);
            }
            Some(Self {
                shared,
                started: Instant::now(),
            })
        }

        pub fn take(&self) -> HashMap<u32, (u64, u64)> {
            self.shared
                .counter
                .lock()
                .map(|mut c| c.take())
                .unwrap_or_default()
        }

        /// Events arrive (or the trace is too young to tell).
        pub fn delivering(&self) -> bool {
            let events = self.shared.counter.lock().map(|c| c.events()).unwrap_or(0);
            events > 0 || self.started.elapsed() < GRACE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn payload(pid: u32, size: u32) -> Vec<u8> {
        let mut v = pid.to_le_bytes().to_vec();
        v.extend(size.to_le_bytes());
        v.extend([0u8; 16]); // addresses and ports, ignored
        v
    }

    #[test]
    fn reads_pid_and_size() {
        assert_eq!(parse_payload(&payload(4242, 1500)), Some((4242, 1500)));
        assert_eq!(parse_payload(&[1, 2, 3]), None);
    }

    #[test]
    fn sorts_events_by_direction() {
        assert_eq!(direction_of(10), Some(Direction::Sent));
        assert_eq!(direction_of(59), Some(Direction::Received));
        // Connect, disconnect, retransmit… carry no traffic size.
        assert_eq!(direction_of(12), None);
        assert_eq!(direction_of(14), None);
    }

    #[test]
    fn accumulates_then_resets() {
        let mut c = ByteCounter::default();
        c.add_event(11, &payload(7, 1000)); // TCPv4 receive
        c.add_event(27, &payload(7, 500)); // TCPv6 receive
        c.add_event(42, &payload(7, 200)); // UDPv4 send
        c.add_event(10, &payload(9, 64)); // TCPv4 send, other process
        c.add_event(12, &payload(7, 99_999)); // connect: ignored
        let taken = c.take();
        assert_eq!(taken[&7], (1500, 200));
        assert_eq!(taken[&9], (0, 64));
        assert_eq!(c.events(), 4);
        assert!(c.take().is_empty());
    }

    #[test]
    fn rates_per_second() {
        assert_eq!(rate(3000, 1.5), 2000);
        assert_eq!(rate(10, 0.0), 0);
    }
}
