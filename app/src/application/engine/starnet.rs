//! Runs the user's own StarNet command-line program on an image.
//!
//! StarNet is not part of this app: its license allows astrophotography use only and is no open source
//! license. The app writes a 16-bit TIFF, starts the program, and reads the TIFF it makes.
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

use crate::application::io::image_io::{self, Planes};
use crate::application::math::Mtf;

pub const SITE: &str = "https://starnetastro.com/";

/// The user's copy of the program.
#[derive(Clone, PartialEq, Debug)]
pub struct Program {
    pub path: PathBuf,
    /// Version 2.6 and later tell it.
    pub version: Option<String>,
    pub license: Option<PathBuf>,
}

/// The program that the user chose, or else one in the places where an installer puts it.
pub fn find(chosen: Option<&Path>) -> Option<Program> {
    if let Some(path) = chosen.filter(|p| p.is_file()) {
        // Older ones do not know the question and could do anything, so only the new name is asked.
        let version = if is_2(path) { version(path) } else { None };
        return Some(Program { path: path.into(), version, license: license(path) });
    }
    let path = std::env::var_os("PATH").unwrap_or_default();
    let path = std::env::split_paths(&path).filter(|d| d.is_absolute()).map(|d| d.join("starnet2.exe"));
    let usual = ["ProgramW6432", "ProgramFiles"].into_iter().filter_map(std::env::var_os);
    first(path.chain(usual.map(|d| PathBuf::from(d).join("StarNet2/bin/starnet2.exe"))))
}

/// The first one that answers as StarNet2 does.
fn first(places: impl Iterator<Item = PathBuf>) -> Option<Program> {
    places.filter(|p| p.is_file()).find_map(|p| {
        let path: PathBuf = p.components().collect();
        Some(Program { version: Some(version(&path)?), license: license(&path), path })
    })
}

fn is_2(program: &Path) -> bool {
    program.file_stem().is_some_and(|s| s.eq_ignore_ascii_case("starnet2"))
}

/// Asks the program what it is.
fn version(program: &Path) -> Option<String> {
    let start = std::time::Instant::now();
    let late = |_| if start.elapsed() > Duration::from_secs(5) { Err("no answer".into()) } else { Ok(()) };
    let said = call(program, &["--machine-info".as_ref()], &late).ok()?;
    let value = |key: &str| {
        let (_, rest) = said.split_once(&format!("\"{key}\""))?;
        rest.trim_start().strip_prefix(':')?.trim_start().strip_prefix('"')?.split('"').next()
    };
    value("product").filter(|p| *p == "starnet2")?;
    value("version").map(String::from)
}

/// The license text that came with the program.
fn license(program: &Path) -> Option<PathBuf> {
    program
        .ancestors()
        .skip(1)
        .take(2)
        .map(|d| d.join("LICENSE.txt"))
        .find(|l| std::fs::read(l).is_ok_and(|t| String::from_utf8_lossy(&t).to_lowercase().contains("starnet")))
}

/// Opens a page or a text in the program that the user has for it.
pub fn show(what: &std::ffi::OsStr) {
    let _ = Command::new("explorer.exe").arg(what).spawn();
}

pub struct Job<'a> {
    pub program: &'a Path,
    pub planes: Planes,
    /// The data is linear: stretch it for the program, and undo that afterwards.
    pub linear: bool,
    pub stride: u32,
    /// Where the result goes.
    pub to: &'a Path,
}

/// A folder that goes away with its files.
struct Temp(PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn temp() -> Result<Temp, String> {
    use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let name = format!("node-editor-starnet-{}-{}", std::process::id(), COUNT.fetch_add(1, Relaxed));
    let dir = std::env::temp_dir().join(name);
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    Ok(Temp(dir))
}

/// The midtones stretch that puts the median sky at a quarter, the level StarNet was trained near.
fn stretch_for(planes: &Planes) -> Mtf {
    let stats: Vec<_> = planes.data.iter().map(|p| image_io::stats(p)).collect();
    let least = planes.data.iter().flatten().copied().filter(|v| v.is_finite()).fold(f32::MAX, f32::min);
    let most = stats.iter().fold(f32::MIN, |a, s| a.max(s.max));
    let (shadows, highlights) = (least as f64, (most as f64).max(least as f64 + 1e-6));
    let median = stats.iter().map(|s| s.median as f64).sum::<f64>() / stats.len() as f64;
    let x = ((median - shadows) / (highlights - shadows)).clamp(1e-4, 0.9999);
    let midtones = Mtf { shadows: 0.0, midtones: 0.25, highlights: 1.0 }.at(x).clamp(1e-4, 0.9999);
    Mtf { shadows, midtones, highlights }
}

/// Makes the result file. Returns how many values were cut off because they were outside 0 to 1.
pub fn run(job: Job, report: &dyn Fn(f32) -> Result<(), String>) -> Result<usize, String> {
    let Job { program, mut planes, linear, stride, to } = job;
    let dir = temp()?;
    let (input, output) = (dir.0.join("input.tif"), dir.0.join("starless.tif"));
    let mono = planes.data.len() == 1;
    let mtf = linear.then(|| stretch_for(&planes));
    if let Some(t) = mtf {
        planes.data.iter_mut().flatten().for_each(|v| *v = t.at(*v as f64) as f32);
    }
    let cut = planes.data.iter().flatten().filter(|v| !(-1e-6..=1.0 + 1e-6).contains(*v)).count();
    if mono {
        planes.data = vec![planes.data[0].clone(); 3]; // older versions take color images only
    }
    image_io::write(&input, &planes, "16", &|f| report(f * 0.03))?;
    let size = planes.size;
    drop(planes);

    // Version 2.5 and later want named arguments, the ones before that want them in order.
    let (i, o, s) = (input.as_os_str(), output.as_os_str(), stride.to_string());
    let named = [["-i".as_ref(), i], ["-o".as_ref(), o], ["-s".as_ref(), s.as_ref()]].concat();
    let plain = vec![i, o, s.as_ref()];
    let file = program.file_stem().unwrap_or_default().to_string_lossy().to_lowercase();
    let styles = match () {
        _ if is_2(program) => vec![named], // another try would only hide why the first one failed
        _ if file.contains("++") => vec![plain, named],
        _ => vec![named, plain],
    };
    let mut said = String::new();
    for args in styles {
        said = call(program, &args, &|f| report(0.03 + 0.92 * f))?;
        if output.exists() {
            break;
        }
    }
    if !output.exists() {
        let last = said.lines().map(str::trim).rfind(|l| !l.is_empty()).unwrap_or("it gave no reason");
        let small = size[0].min(size[1]) < 512;
        let why = format!(". It needs at least 512 x 512 pixels, and the image has {} x {}", size[0], size[1]);
        return Err(format!("StarNet made no image: {last}{}", if small { why } else { String::new() }));
    }
    let mut result = image_io::read(&output, &|f| report(0.95 + 0.02 * f))?;
    if result.size != size {
        return Err("StarNet made an image of another size".into());
    }
    if mono {
        result.data.truncate(1);
    }
    if let Some(t) = mtf {
        result.data.iter_mut().flatten().for_each(|v| *v = t.back(*v as f64) as f32);
    }
    if let Some(folder) = to.parent() {
        std::fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    }
    image_io::write(to, &result, if linear { "32F" } else { "16" }, &|f| report(0.97 + 0.03 * f))?;
    Ok(cut)
}

/// Runs the program to its end and returns what it printed.
fn call(
    program: &Path,
    args: &[&std::ffi::OsStr],
    report: &dyn Fn(f32) -> Result<(), String>,
) -> Result<String, String> {
    use std::os::windows::process::CommandExt as _;
    const NO_WINDOW: u32 = 0x0800_0000;
    let mut command = Command::new(program);
    // It looks for its weights in its own folder.
    command.args(args).current_dir(program.parent().unwrap_or(Path::new("."))).creation_flags(NO_WINDOW);
    command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = command.spawn().map_err(|e| format!("{} did not start: {e}", program.display()))?;
    let (send, output) = mpsc::channel::<Vec<u8>>();
    let (out, err) = (child.stdout.take().unwrap(), child.stderr.take().unwrap());
    let pipes: [Box<dyn Read + Send>; 2] = [Box::new(out), Box::new(err)];
    for mut pipe in pipes {
        let send = send.clone();
        std::thread::spawn(move || {
            let mut buffer = [0; 4096];
            while let Ok(n) = pipe.read(&mut buffer)
                && n > 0
                && send.send(buffer[..n].to_vec()).is_ok()
            {}
        });
    }
    drop(send);
    let mut said = String::new();
    let mut done = 0.0f32;
    loop {
        let part = output.recv_timeout(Duration::from_millis(50));
        if let Ok(part) = &part {
            said += &String::from_utf8_lossy(part);
            done = percent(&said).unwrap_or(done).max(done);
        }
        if let Err(e) = report(done) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(e);
        }
        if matches!(part, Err(mpsc::RecvTimeoutError::Disconnected)) {
            break;
        }
        // A helper process may keep the pipes open after the program itself is gone.
        if part.is_err() && child.try_wait().is_ok_and(|s| s.is_some()) {
            break;
        }
    }
    child.wait().map_err(|e| e.to_string())?;
    Ok(said)
}

/// The last finished percentage in the output, from 0 to 1.
fn percent(said: &str) -> Option<f32> {
    let before = &said[..said.rfind('%')?];
    let before = before.trim_end();
    let start = before
        .rfind(|c: char| !c.is_ascii_digit() && c != '.')
        .map_or(0, |i| i + before[i..].chars().next().unwrap().len_utf8());
    before[start..].parse::<f32>().ok().filter(|v| (0.0..=100.0).contains(v)).map(|v| v / 100.0)
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::cell::RefCell;

    /// A stand-in for StarNet that copies its input.
    pub fn stand_in(name: &str, script: &str) -> (PathBuf, impl Drop) {
        let dir = temp().unwrap();
        let path = dir.0.join(format!("{name}.cmd"));
        std::fs::write(&path, format!("@echo off\r\n{script}\r\n")).unwrap();
        (path, dir)
    }
    pub const PLAIN: &str =
        "if \"%~1\"==\"-i\" exit /b 1\r\nfor %%p in (10 55 100) do echo Working: %%p%% done\r\ncopy /y %1 %2 >nul";
    pub const NAMED: &str = "if not \"%~1\"==\"-i\" exit /b 1\r\necho 40%% finished\r\ncopy /y %2 %4 >nul";
    /// Takes a minute unless it is stopped.
    pub const SLOW: &str = "cd /d %SystemRoot%\r\necho 5%%\r\nping -n 60 127.0.0.1 >nul";

    fn image(channels: usize, max: f32) -> Planes {
        let data =
            (0..channels).map(|c| (0..600).map(|i| (i * (c + 1) % 600) as f32 / 599.0 * max).collect()).collect();
        Planes { size: [30, 20], data, depth: "32F" }
    }

    #[test]
    fn both_kinds_of_arguments_work() {
        for (name, script) in
            [("starnet++", PLAIN), ("starnet2", NAMED), ("my starnet", PLAIN), ("starnet++ new", NAMED)]
        {
            let (program, dir) = stand_in(name, script);
            let to = program.with_file_name("result.tif");
            let planes = image(3, 1.0);
            let seen = RefCell::new(vec![]);
            let job = Job { program: &program, planes: planes.clone(), linear: false, stride: 256, to: &to };
            let cut = run(job, &|f| (seen.borrow_mut().push(f), Ok(())).1).unwrap_or_else(|e| panic!("{name}: {e}"));
            let back = image_io::read(&to, &|_| Ok(())).unwrap();
            assert_eq!((back.size, back.depth, cut), ([30, 20], "16", 0));
            let far = planes.data.iter().flatten().zip(back.data.iter().flatten()).map(|(a, b)| (a - b).abs());
            assert!(far.fold(0.0, f32::max) < 1e-5);
            assert!(seen.borrow().is_sorted() && *seen.borrow().last().unwrap() == 1.0, "{:?}", seen.borrow());
            drop(dir);
        }
    }

    #[test]
    fn the_program_is_found_by_its_answer() {
        let answer = "echo { \"product\": \"starnet2\", \"version\": \"2.9.1\" }";
        let (wrong, _a) = stand_in("starnet2", "echo hello");
        let (right, _b) = stand_in("starnet2", answer);
        let dir = right.parent().unwrap();
        std::fs::write(dir.join("LICENSE.txt"), "STARNET2 SOFTWARE LICENSE").unwrap();
        let want =
            Program { path: right.clone(), version: Some("2.9.1".into()), license: Some(dir.join("LICENSE.txt")) };
        let missing = PathBuf::from("Z:/no/starnet2.exe");
        assert_eq!(first([missing, wrong.clone(), right.clone()].into_iter()), Some(want.clone()));
        assert_eq!(first([wrong.clone()].into_iter()), None);
        assert_eq!(find(Some(&right)), Some(want));
        assert_eq!(find(Some(&wrong)).map(|p| (p.path, p.version)), Some((wrong, None)), "the user knows better");
    }

    #[test]
    fn linear_data_comes_back_linear() {
        let (program, _dir) = stand_in("starnet2", NAMED);
        let to = program.with_file_name("result.tif");
        let mut planes = image(1, 0.02);
        planes.data[0][5] = 3.0; // brighter than white
        let job = Job { program: &program, planes: planes.clone(), linear: true, stride: 128, to: &to };
        assert_eq!(run(job, &|_| Ok(())).unwrap(), 0, "nothing is cut off");
        let back = image_io::read(&to, &|_| Ok(())).unwrap();
        assert_eq!((back.data.len(), back.depth), (1, "32F"));
        for (a, b) in planes.data[0].iter().zip(&back.data[0]) {
            assert!((a - b).abs() < 1e-5 + a * 1e-3, "{a} {b}");
        }
    }

    #[test]
    fn failures_and_cancel_are_reported() {
        let planes = || image(3, 1.5);
        let go = |program: &Path, report: &dyn Fn(f32) -> Result<(), String>| {
            let to = program.with_file_name("result.tif");
            run(Job { program, planes: planes(), linear: false, stride: 256, to: &to }, report)
        };
        let e = go(Path::new("Z:/no/starnet.exe"), &|_| Ok(())).unwrap_err();
        assert!(e.contains("did not start"), "{e}");
        let (program, _dir) = stand_in("starnet2", "echo weights not found 1>&2");
        let e = go(&program, &|_| Ok(())).unwrap_err();
        assert!(e.contains("weights not found"), "{e}");
        let (program, _dir) = stand_in("starnet2", NAMED);
        assert!(go(&program, &|_| Ok(())).unwrap() > 300, "values above 1 are counted");
        let (program, _dir) = stand_in("starnet2", SLOW);
        let start = std::time::Instant::now();
        let e = go(&program, &|f| if f > 0.05 { Err("cancelled".into()) } else { Ok(()) }).unwrap_err();
        assert!(e.contains("cancelled") && start.elapsed() < Duration::from_secs(10), "{e}");
    }

    #[test]
    fn percentages_are_read() {
        for (s, want) in [
            ("", None),
            ("12%", Some(0.12)),
            ("a 5%\r Working: 33.5 %", Some(0.335)),
            ("é7% 8", Some(0.07)),
            ("999%", None),
        ] {
            assert_eq!(percent(s), want, "{s}");
        }
    }
}
