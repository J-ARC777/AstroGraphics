//! Runs the user's own StarNet command-line program on an image.
//!
//! StarNet is not part of this app: its license allows astrophotography use only and is no open source
//! license. The app writes a FITS file with 32-bit floats, starts the program, and reads the FITS file it makes.
//! Versions that do not say they take those get a 16-bit TIFF.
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
    /// It takes 32-bit floats and gives them back.
    pub float: bool,
    pub license: Option<PathBuf>,
}

/// The program that the user chose, or else one in the places where an installer puts it.
pub fn find(chosen: Option<&Path>) -> Option<Program> {
    if let Some(path) = chosen.filter(|p| p.is_file()) {
        // Older ones do not know the question and could do anything, so only the new name is asked.
        let (version, float) = ask(path).map_or((None, false), |(v, float)| (Some(v), float));
        return Some(Program { path: path.into(), version, float, license: license(path) });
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
        let (version, float) = ask(&path)?;
        Some(Program { version: Some(version), float, license: license(&path), path })
    })
}

fn is_2(program: &Path) -> bool {
    program.file_stem().is_some_and(|s| s.eq_ignore_ascii_case("starnet2"))
}

/// Asks the program which version it is, and whether it takes 32-bit floats.
fn ask(program: &Path) -> Option<(String, bool)> {
    if !is_2(program) {
        return None;
    }
    let start = std::time::Instant::now();
    let late = |_| if start.elapsed() > Duration::from_secs(5) { Err("no answer".into()) } else { Ok(()) };
    let said = call(program, &["--machine-info".as_ref()], &late).ok()?;
    let value = |key: &str| {
        let (_, rest) = said.split_once(&format!("\"{key}\""))?;
        rest.trim_start().strip_prefix(':')?.trim_start().strip_prefix('"')?.split('"').next()
    };
    value("product").filter(|p| *p == "starnet2")?;
    Some((value("version")?.into(), said.contains("\"float32\"")))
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

/// What a run did to the values on their way.
#[derive(Clone, PartialEq, Debug)]
pub struct Made {
    /// How many were outside 0 to 1, or no numbers, and were cut off.
    pub cut: usize,
    /// They went through 16 bits, and why.
    pub coarse: Option<String>,
}

/// Makes the result file.
pub fn run(job: Job, report: &dyn Fn(f32) -> Result<(), String>) -> Result<Made, String> {
    let Job { program, mut planes, linear, stride, to } = job;
    let dir = temp()?;
    let mono = planes.data.len() == 1;
    let mtf = linear.then(|| stretch_for(&planes));
    if let Some(t) = mtf {
        planes.data.iter_mut().flatten().for_each(|v| *v = t.at(*v as f64) as f32);
    }
    let cut = planes.data.iter().flatten().filter(|v| !(-1e-6..=1.0 + 1e-6).contains(*v)).count();
    // It refuses files with anything else in them.
    planes.data.iter_mut().flatten().for_each(|v| *v = if v.is_nan() { 0.0 } else { v.clamp(0.0, 1.0) });
    if mono {
        planes.data = vec![planes.data[0].clone(); 3]; // older versions take color images only
    }
    let size = planes.size;
    let mut coarse = Some("this version takes no 32-bit files".to_string());
    let mut made = Err(String::new());
    if ask(program).is_some_and(|(_, float)| float) {
        let files = [dir.0.join("input.fits"), dir.0.join("starless.fits")];
        image_io::write(&files[0], &planes, "32F", &|f| report(f * 0.03))?;
        made = start(program, files, stride, report)?;
        coarse = made.as_ref().err().map(|e| format!("it made nothing from a 32-bit file: {e}"));
    }
    if made.is_err() {
        let files = [dir.0.join("input.tif"), dir.0.join("starless.tif")];
        image_io::write(&files[0], &planes, "16", &|f| report(f * 0.03))?;
        made = start(program, files, stride, report)?;
    }
    drop(planes);
    let output = made.map_err(|last| {
        let small = size[0].min(size[1]) < 512;
        let why = format!(". It needs at least 512 x 512 pixels, and the image has {} x {}", size[0], size[1]);
        format!("StarNet made no image: {last}{}", if small { why } else { String::new() })
    })?;
    let mut result = image_io::read(&output, &|f| report(0.95 + 0.02 * f))?;
    if result.size != size {
        return Err("StarNet made an image of another size".into());
    }
    if mono {
        result.data.truncate(1);
    }
    if let Some(t) = mtf {
        result.data.iter_mut().flatten().for_each(|v| *v = t.back(v.clamp(0.0, 1.0) as f64) as f32);
    }
    if let Some(folder) = to.parent() {
        std::fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    }
    let depth = if linear || coarse.is_none() { "32F" } else { "16" };
    image_io::write(to, &result, depth, &|f| report(0.97 + 0.03 * f))?;
    Ok(Made { cut, coarse })
}

/// Lets the program make the second file from the first. If it made none, the inner error is what it said last.
fn start(
    program: &Path,
    [input, output]: [PathBuf; 2],
    stride: u32,
    report: &dyn Fn(f32) -> Result<(), String>,
) -> Result<Result<PathBuf, String>, String> {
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
            return Ok(Ok(output));
        }
    }
    let last = said.lines().map(str::trim).rfind(|l| !l.is_empty()).unwrap_or("it gave no reason");
    Ok(Err(last.into()))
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
    /// Says that it takes 32-bit floats, and does.
    pub const FLOAT: &str = "if \"%~1\"==\"--machine-info\" (echo { \"product\": \"starnet2\", \"version\": \"2.9.1\", \
                             \"types\": [\"float32\"] }) & exit /b\r\necho 40%% finished\r\ncopy /y %2 %4 >nul";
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
            let made = run(job, &|f| (seen.borrow_mut().push(f), Ok(())).1).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert!(made.coarse.is_some(), "it did not say that it takes more");
            let back = image_io::read(&to, &|_| Ok(())).unwrap();
            assert_eq!((back.size, back.depth, made.cut), ([30, 20], "16", 0));
            let far = planes.data.iter().flatten().zip(back.data.iter().flatten()).map(|(a, b)| (a - b).abs());
            assert!(far.fold(0.0, f32::max) < 1e-5);
            assert!(seen.borrow().is_sorted() && *seen.borrow().last().unwrap() == 1.0, "{:?}", seen.borrow());
            drop(dir);
        }
    }

    #[test]
    fn floats_go_there_and_back_bit_for_bit() {
        for channels in [1, 3] {
            let (program, _dir) = stand_in("starnet2", FLOAT);
            let to = program.with_file_name("result.tif");
            let mut planes = image(channels, 0.7);
            planes.data[0][3] = 0.123_456_79; // between two steps of 16 bits
            let go = |planes: &Planes| {
                let job = Job { program: &program, planes: planes.clone(), linear: false, stride: 256, to: &to };
                (run(job, &|_| Ok(())).unwrap(), image_io::read(&to, &|_| Ok(())).unwrap())
            };
            let (made, back) = go(&planes);
            assert_eq!(made, Made { cut: 0, coarse: None });
            assert_eq!((back.depth, &back.data), ("32F", &planes.data));
            // It takes nothing but numbers from 0 to 1.
            planes.data[0][..4].copy_from_slice(&[f32::NAN, f32::INFINITY, -0.5, 1.5]);
            let (made, back) = go(&planes);
            assert_eq!((made.cut, &back.data[0][..4]), (4, &[0.0, 1.0, 0.0, 1.0][..]));
        }
    }

    #[test]
    fn a_program_that_fails_with_floats_gets_16_bits() {
        let script = FLOAT.replace("copy /y", "if /i \"%~x2\"==\".fits\" (echo no such type) & exit /b 1\r\ncopy /y");
        let (program, _dir) = stand_in("starnet2", &script);
        let to = program.with_file_name("result.tif");
        let job = Job { program: &program, planes: image(3, 1.0), linear: false, stride: 256, to: &to };
        let made = run(job, &|_| Ok(())).unwrap();
        assert!(made.coarse.as_ref().is_some_and(|c| c.contains("no such type")), "{made:?}");
        assert_eq!(image_io::read(&to, &|_| Ok(())).unwrap().depth, "16");
    }

    #[test]
    fn the_program_is_found_by_its_answer() {
        let answer = "echo { \"product\": \"starnet2\", \"version\": \"2.9.1\" }";
        let (wrong, _a) = stand_in("starnet2", "echo hello");
        let (right, _b) = stand_in("starnet2", answer);
        let dir = right.parent().unwrap();
        std::fs::write(dir.join("LICENSE.txt"), "STARNET2 SOFTWARE LICENSE").unwrap();
        let want = Program {
            path: right.clone(),
            version: Some("2.9.1".into()),
            float: false,
            license: Some(dir.join("LICENSE.txt")),
        };
        let (float, _c) = stand_in("starnet2", FLOAT);
        assert!(find(Some(&float)).unwrap().float);
        let missing = PathBuf::from("Z:/no/starnet2.exe");
        assert_eq!(first([missing, wrong.clone(), right.clone()].into_iter()), Some(want.clone()));
        assert_eq!(first([wrong.clone()].into_iter()), None);
        assert_eq!(find(Some(&right)), Some(want));
        assert_eq!(find(Some(&wrong)).map(|p| (p.path, p.version)), Some((wrong, None)), "the user knows better");
    }

    #[test]
    fn linear_data_comes_back_linear() {
        for script in [NAMED, FLOAT] {
            linear_data_through(script);
        }
    }
    fn linear_data_through(script: &str) {
        let (program, _dir) = stand_in("starnet2", script);
        let to = program.with_file_name("result.tif");
        let mut planes = image(1, 0.02);
        planes.data[0][5] = 3.0; // brighter than white
        let job = Job { program: &program, planes: planes.clone(), linear: true, stride: 128, to: &to };
        assert_eq!(run(job, &|_| Ok(())).unwrap().cut, 0, "nothing is cut off");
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
        assert!(go(&program, &|_| Ok(())).unwrap().cut > 300, "values above 1 are counted");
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
