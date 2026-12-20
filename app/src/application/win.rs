//! The few Win32 calls the app needs.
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
    fn GetCurrentProcess() -> isize;
    fn GetCurrentThread() -> isize;
    fn SetThreadPriority(thread: isize, priority: i32) -> i32;
    fn SetProcessInformation(process: isize, class: i32, info: *const [u32; 3], size: u32) -> i32;
}

#[link(name = "user32")]
unsafe extern "system" {
    fn GetClientRect(window: isize, rect: *mut [i32; 4]) -> i32;
    fn SystemParametersInfoW(action: u32, param: u32, out: *mut [i32; 4], change: u32) -> i32;
}

/// Size of a window's content in pixels. Zero while it is minimized. Works from any thread.
pub fn client_size(window: isize) -> Option<[u32; 2]> {
    let mut r = [0; 4];
    // SAFETY: RECT is four consecutive i32 values, and a stale handle only makes the call fail.
    let ok = unsafe { GetClientRect(window, &mut r) } != 0;
    ok.then(|| [(r[2] - r[0]) as u32, (r[3] - r[1]) as u32])
}

/// The main screen without the taskbar: left, top, width and height. Call it before a window exists.
pub fn work_area() -> Option<[f32; 4]> {
    const GET_WORK_AREA: u32 = 0x30;
    let mut r = [0; 4];
    // SAFETY: this action writes one RECT, four i32 values.
    let ok = unsafe { SystemParametersInfoW(GET_WORK_AREA, 0, &mut r, 0) } != 0;
    (ok && r[2] > r[0] && r[3] > r[1]).then(|| [r[0], r[1], r[2] - r[0], r[3] - r[1]].map(|v| v as f32))
}

/// Asks Windows not to slow this process down while its window is in the background.
pub fn full_speed() {
    const POWER_THROTTLING: i32 = 4;
    // Version 1, control execution speed, and turn its throttling off.
    let state = [1u32, 1, 0];
    // SAFETY: `state` matches PROCESS_POWER_THROTTLING_STATE, three u32 values.
    unsafe { SetProcessInformation(GetCurrentProcess(), POWER_THROTTLING, &state, size_of_val(&state) as u32) };
}

/// Lets this thread work only where others leave time for it, on the disk too.
pub fn stay_behind() {
    const BACKGROUND: i32 = 0x10000;
    // SAFETY: takes the handle of the current thread, which is always valid, and a documented mode.
    unsafe { SetThreadPriority(GetCurrentThread(), BACKGROUND) };
}

/// System memory in GB: (used, total).
pub fn memory_gb() -> Option<(f32, f32)> {
    let mut m = MemoryStatusEx { length: size_of::<MemoryStatusEx>() as u32, ..Default::default() };
    // SAFETY: `m` matches the documented MEMORYSTATUSEX layout and its length field is set.
    let ok = unsafe { GlobalMemoryStatusEx(&mut m) } != 0;
    let gb = |b: u64| b as f32 / (1u64 << 30) as f32;
    ok.then(|| (gb(m.total_phys - m.avail_phys), gb(m.total_phys)))
}

/// Local time like `18:24:15`.
pub fn clock() -> String {
    let mut t = [0u16; 8];
    // SAFETY: SYSTEMTIME is eight consecutive u16 values.
    unsafe { GetLocalTime(&mut t) };
    let (h, m, s) = (t[4], t[5], t[6]);
    format!("{h:02}:{m:02}:{s:02}")
}
