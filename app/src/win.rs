//! The two Win32 calls the status bar and console need.
#[repr(C)]
#[derive(Default)]
struct MemoryStatusEx {
    length: u32,
    load: u32,
    total_phys: u64,
    avail_phys: u64,
    rest: [u64; 5],
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GlobalMemoryStatusEx(status: *mut MemoryStatusEx) -> i32;
    fn GetLocalTime(time: *mut [u16; 8]);
}

/// System memory in GB: (used, total).
pub fn memory_gb() -> Option<(f32, f32)> {
    let mut m = MemoryStatusEx { length: size_of::<MemoryStatusEx>() as u32, ..Default::default() };
    // SAFETY: `m` matches the documented MEMORYSTATUSEX layout and its length field is set.
    let ok = unsafe { GlobalMemoryStatusEx(&mut m) } != 0;
    let gb = |b: u64| b as f32 / (1u64 << 30) as f32;
    ok.then(|| (gb(m.total_phys - m.avail_phys), gb(m.total_phys)))
}

/// Local time like `6:24:15 PM`.
pub fn clock() -> String {
    let mut t = [0u16; 8];
    // SAFETY: SYSTEMTIME is eight consecutive u16 values.
    unsafe { GetLocalTime(&mut t) };
    let (h, m, s) = (t[4], t[5], t[6]);
    format!("{}:{m:02}:{s:02} {}", if h % 12 == 0 { 12 } else { h % 12 }, if h < 12 { "AM" } else { "PM" })
}
