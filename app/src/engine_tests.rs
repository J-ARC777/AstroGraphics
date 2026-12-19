//! Runs on the real GPU and compares with plain CPU arithmetic.
use std::sync::OnceLock;

use super::*;
use crate::doc::{Edit, History, MODES};

fn wait<T>(f: impl Future<Output = T>) -> T {
    let mut f = std::pin::pin!(f);
    let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
    loop {
        if let std::task::Poll::Ready(v) = f.as_mut().poll(&mut cx) {
            return v;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn gpu() -> (wgpu::Device, wgpu::Queue) {
    static GPU: OnceLock<(wgpu::Device, wgpu::Queue)> = OnceLock::new();
    GPU.get_or_init(|| {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
        let adapter = wait(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::LowPower,
            ..Default::default()
        }))
        .expect("these tests need a GPU");
        wait(adapter.request_device(&Default::default())).expect("no device")
    })
    .clone()
}

/// GPU tests run one at a time: some measure how long an answer takes.
struct Test(Engine, #[expect(dead_code)] std::sync::MutexGuard<'static, ()>);
impl std::ops::Deref for Test {
    type Target = Engine;
    fn deref(&self) -> &Engine {
        &self.0
    }
}
fn engine(budget: u64) -> Test {
    static TURN: Mutex<()> = Mutex::new(());
    let turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let (d, q) = gpu();
    Test(Engine::new(d, q, budget, Arc::new(|| ()), Arc::default()), turn)
}

fn render_with(e: &Engine, doc: &Doc, id: NodeId, batch: f32) -> Result<Planes, String> {
    let mut k = Cooker::new(&e.shared, Stop { cook: &|| false, load: &|_| false }, &|_, _, _| ());
    k.batch = batch;
    k.render(doc, id).map_err(|f| format!("{f:?}"))
}
fn render(e: &Engine, doc: &Doc, id: NodeId) -> Result<Planes, String> {
    render_with(e, doc, id, BATCH)
}

struct File(PathBuf);
impl Drop for File {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Pixels from -0.2 to 1.6 in a fixed shuffled order.
fn image(name: &str, size: [u32; 2], channels: usize) -> (File, Planes) {
    let n = (size[0] * size[1]) as usize;
    let data = (0..channels)
        .map(|c| (0..n).map(|i| ((i * 7919 + c * 104_729) % 10_007) as f32 / 10_007.0 * 1.8 - 0.2).collect())
        .collect();
    let img = Planes { size, data, depth: "32F" };
    let path = std::env::temp_dir().join(format!("node-editor-{}-{name}.tif", std::process::id()));
    image_io::write(&path, &img, "32F", &|_| Ok(())).unwrap();
    (File(path), img)
}

fn with(doc: &Doc, edits: &[Edit]) -> Doc {
    let (mut d, mut h) = (doc.clone(), History::default());
    for e in edits {
        h.run(&mut d, e.clone()).unwrap();
    }
    d
}
fn set(id: NodeId, param: usize, value: Value) -> Edit {
    Edit::Set { id, param, value }
}
fn open(file: &File) -> Doc {
    with(&Doc::starter(), &[set(0, 0, Value::Path(file.0.clone()))])
}
fn close(got: &Planes, want: impl Fn(usize, usize) -> f32, tolerance: f32) {
    for (c, p) in got.data.iter().enumerate() {
        for (i, g) in p.iter().enumerate() {
            let w = want(c, i);
            assert!((g - w).abs() <= tolerance * w.abs().max(1.0), "channel {c} pixel {i}: got {g}, want {w}");
        }
    }
}

#[test]
fn neutral_nodes_change_no_bit() {
    let (f, img) = image("neutral", [101, 67], 3);
    let d = open(&f);
    let e = engine(1 << 30);
    for id in [0, 1, 2] {
        assert_eq!(render(&e, &d, id).unwrap().data, img.data, "node {id}");
    }
    let d = with(&d, &[set(3, 0, Value::Float(0.0)), set(4, 1, Value::Float(0.0))]);
    assert_eq!(render(&e, &d, 3).unwrap().data, img.data, "blur with radius 0");
    assert_eq!(render(&e, &d, 5).unwrap().data, img.data, "blend with opacity 0, through Write");
    // The viewer shows reduced copies; the saved pixels must not depend on that.
}

#[test]
fn exposure_matches_the_formula_with_mix_and_mask() {
    let (f, img) = image("expo", [101, 67], 3);
    let (m, mask) = image("expo-mask", [101, 67], 1);
    let d = with(
        &open(&f),
        &[
            set(1, 0, Value::Float(1.3)),
            set(1, 1, Value::Float(-0.1)),
            set(1, 2, Value::Float(2.2)),
            Edit::Mix { id: 1, value: 0.7 },
            Edit::Add { kind: Kind::Read, pos: Default::default() },
            set(6, 0, Value::Path(m.0.clone())),
        ],
    );
    let e = engine(1 << 30);
    let wet = |v: f32| {
        let o = v * 1.3f32.exp2() - 0.1;
        o.signum() * o.abs().powf(1.0 / 2.2)
    };
    let mixed = |v: f32, m: f32| v * (1.0 - m) + wet(v) * m;
    close(&render(&e, &d, 1).unwrap(), |c, i| mixed(img.data[c][i], 0.7), 2e-5);
    let d = with(&d, &[Edit::Connect { from: 6, to: 1, input: 1 }]);
    let m = |i: usize| 0.7 * mask.data[0][i].clamp(0.0, 1.0);
    close(&render(&e, &d, 1).unwrap(), |c, i| mixed(img.data[c][i], m(i)), 2e-5);
    // A color image is no mask.
    let d = with(&d, &[Edit::Connect { from: 0, to: 1, input: 1 }]);
    assert!(render(&e, &d, 1).unwrap_err().contains("mono"));
}

#[test]
fn curves_match_the_editor_and_do_not_clamp() {
    let (f, img) = image("curve", [64, 64], 3);
    let points = vec![[0.0, 0.05], [0.3, 0.2], [0.6, 0.75], [1.0, 0.95]];
    let m = slopes(&points);
    let e = engine(1 << 30);
    for channel in 0..4 {
        let d = with(&open(&f), &[set(2, 1, Value::Curve(points.clone()))]);
        let d = if channel > 0 { with(&d, &[set(2, 0, Value::Choice(channel))]) } else { d };
        let want = |c: usize, i: usize| {
            let v = img.data[c][i];
            if channel == 0 || channel == c + 1 { curve_at(&points, &m, v) } else { v }
        };
        close(&render(&e, &d, 2).unwrap(), want, 2e-6);
    }
    // Passes through its points, never overshoots a flat part, and goes on past the ends.
    assert!(points.iter().all(|[x, y]| (curve_at(&points, &m, *x) - y).abs() < 1e-6));
    assert!(curve_at(&points, &m, 1.5) > 0.95 && curve_at(&points, &m, -0.5) < 0.05);
    let flat = [[0.0, 0.0], [0.4, 0.5], [0.6, 0.5], [1.0, 1.0]];
    let m = slopes(&flat);
    assert!((40..=60).all(|i| (curve_at(&flat, &m, i as f32 / 100.0) - 0.5).abs() < 1e-6));
}

#[test]
fn blur_matches_a_direct_gaussian() {
    let (f, img) = image("blur", [61, 45], 3);
    let d = with(&open(&f), &[set(3, 0, Value::Float(2.5)), Edit::Mix { id: 3, value: 0.6 }]);
    let w = gaussian(2.5);
    let (sx, sy) = (61i32, 45i32);
    let direct = |c: usize, i: usize| {
        let (x, y) = (i as i32 % sx, i as i32 / sx);
        let r = w.len() as i32 - 1;
        let mut sum = 0f64;
        for dy in -r..=r {
            for dx in -r..=r {
                let at = ((y + dy).clamp(0, sy - 1) * sx + (x + dx).clamp(0, sx - 1)) as usize;
                sum += w[dx.unsigned_abs() as usize] as f64
                    * w[dy.unsigned_abs() as usize] as f64
                    * img.data[c][at] as f64;
            }
        }
        img.data[c][i] * 0.4 + sum as f32 * 0.6
    };
    close(&render(&engine(1 << 30), &d, 3).unwrap(), direct, 3e-6);
}

#[test]
fn every_blend_mode_and_mono_layers_work() {
    let (f, a) = image("base", [40, 24], 3);
    let (g, b) = image("layer", [40, 24], 1);
    let base = with(
        &open(&f),
        &[
            Edit::Add { kind: Kind::Read, pos: Default::default() },
            set(6, 0, Value::Path(g.0.clone())),
            Edit::Connect { from: 6, to: 4, input: 1 },
            set(4, 1, Value::Float(0.35)),
        ],
    );
    let e = engine(1 << 30);
    for (i, mode) in MODES.iter().enumerate() {
        let d = if i == 4 { base.clone() } else { with(&base, &[set(4, 0, Value::Choice(i))]) };
        let f = |a: f32, b: f32| match *mode {
            "Normal" => b,
            "Add" => a + b,
            "Subtract" => a - b,
            "Multiply" => a * b,
            "Screen" => a + b - a * b,
            "Overlay" if a < 0.5 => 2.0 * a * b,
            "Overlay" => 1.0 - 2.0 * (1.0 - a) * (1.0 - b),
            "Lighten" => a.max(b),
            "Darken" => a.min(b),
            _ => (a - b).abs(),
        };
        let want = |c: usize, i: usize| a.data[c][i] * 0.65 + f(a.data[c][i], b.data[0][i]) * 0.35;
        close(&render(&e, &d, 4).unwrap(), want, 2e-6);
    }
    // A color layer over a mono base gives color. Two rows apply in order.
    let d = with(
        &base,
        &[
            Edit::Connect { from: 6, to: 4, input: 0 },
            Edit::Connect { from: 0, to: 4, input: 1 },
            set(4, 0, Value::Choice(1)),
            Edit::AddRow(4),
            Edit::Connect { from: 6, to: 4, input: 3 },
            set(4, 2, Value::Choice(3)),
        ],
    );
    let want = |c: usize, i: usize| {
        let m = b.data[0][i];
        (m * 0.65 + (m + a.data[c][i]) * 0.35) * m
    };
    let got = render(&e, &d, 4).unwrap();
    assert_eq!(got.data.len(), 3);
    close(&got, want, 2e-6);
}

/// Starter graph plus a Pixel Math node (6) after the file.
fn math(f: &File, text: &str) -> Doc {
    let add = Edit::Add { kind: Kind::Math, pos: Default::default() };
    let wire = Edit::Connect { from: 0, to: 6, input: 0 };
    with(&open(f), &[add, wire, set(6, 0, Value::Expr(text.into()))])
}

#[test]
fn pixel_math_matches_the_cpu() {
    use crate::expr::{Expr, Var};
    let size = [101, 67];
    let (f, img) = image("math", size, 3);
    let e = engine(1 << 30);
    for text in [
        "v",
        "v * 1.5 - 0.01",
        "min(G, (R + B) / 2)",
        "v / (v > 0.5 ? R : 0)",
        "(v - 0.5) ^ 3 + v ^ 2 - abs(v) ^ 0.45",
        "(-1) ^ floor(v * 8) * v",
        "sqrt(v) + ln(v) * 0.1 + log10(v + 1) + exp(-v)",
        "mtf(0.2, v) + asinh(v * 10) / 3",
        "x / w + y / h * 0.5",
        "sin(v * 3) * cos(x / 20) + sign(v) * round(v * 4) % 3",
        "(v >= 0.5 && R < G) || !(B != 0) ? 1 : mix(v, 0.5, 0.25)",
        "clamp(v, 0.1, 0.9) + max(R, G, B, 0.3) + iif(v == v, ceil(v), pi)",
    ] {
        let expr = Expr::parse(text).unwrap();
        let want = |c: usize, i: usize| {
            let at = |v| match v {
                Var::Same(_) => Some(img.data[c][i]),
                Var::Channel(_, k) => Some(img.data[k][i]),
                Var::Place(n) => {
                    let w = size[0] as usize;
                    Some([(i % w) as f32, (i / w) as f32, size[0] as f32, size[1] as f32][n])
                }
            };
            expr.eval(&at).unwrap()
        };
        let got = render(&e, &math(&f, text), 6).unwrap_or_else(|e| panic!("{text}: {e}"));
        assert_eq!(got.data.len(), 3);
        for (c, p) in got.data.iter().enumerate() {
            for (i, g) in p.iter().enumerate() {
                let w = want(c, i);
                assert!((g - w).abs() <= 3e-4 * w.abs().max(1.0), "{text}: channel {c} pixel {i}: {g}, not {w}");
            }
        }
    }
    assert_eq!(render(&e, &math(&f, "v"), 6).unwrap().data, img.data, "v changes no bit");
}

#[test]
fn pixel_math_combines_images_and_makes_masks() {
    let (f, img) = image("math-a", [60, 40], 3);
    let (m, mono) = image("math-b", [60, 40], 1);
    let e = engine(1 << 30);
    let more = [
        Edit::Add { kind: Kind::Read, pos: Default::default() },
        set(7, 0, Value::Path(m.0.clone())),
        Edit::Connect { from: 7, to: 6, input: 2 },
        Edit::Connect { from: 0, to: 6, input: 3 },
    ];
    let d = with(&math(&f, "G = in2 * 0.5 + in3.r"), &more);
    let got = render(&e, &d, 6).unwrap();
    assert_eq!((&got.data[0], &got.data[2]), (&img.data[0], &img.data[2]), "channels that are not set stay");
    close(&got, |c, i| if c == 1 { mono.data[0][i] * 0.5 + img.data[0][i] } else { img.data[c][i] }, 1e-6);

    // Three mono images become one in color.
    let d = with(
        &d,
        &[Edit::Connect { from: 7, to: 6, input: 0 }, set(6, 0, Value::Expr("R = in1; G = in2; B = 0".into()))],
    );
    let got = render(&e, &d, 6).unwrap();
    assert_eq!(got.data.len(), 3);
    assert_eq!((&got.data[0], &got.data[1]), (&mono.data[0], &mono.data[0]));
    assert!(got.data[2].iter().all(|v| *v == 0.0));

    // K gives a mono image that works as a mask.
    let d =
        with(&math(&f, "K = R > 0.5"), &[Edit::Connect { from: 6, to: 1, input: 1 }, set(1, 1, Value::Float(0.25))]);
    assert_eq!(render(&e, &d, 6).unwrap().data.len(), 1);
    let offset = |i: usize| if img.data[0][i] > 0.5 { 0.25 } else { 0.0 };
    close(&render(&e, &d, 1).unwrap(), |c, i| img.data[c][i] + offset(i), 1e-6);

    let missing = render(&e, &math(&f, "v + in3"), 6).unwrap_err();
    assert!(missing.contains("in3, which is not connected"), "{missing}");
}

#[test]
fn the_longest_expressions_compile() {
    let (f, _) = image("math-long", [16, 16], 3);
    let e = engine(1 << 30);
    for text in ["v+".repeat(990) + "1", "(".repeat(20) + "v" + &"^2)".repeat(20)] {
        render(&e, &math(&f, &text), 6).unwrap();
    }
    assert_eq!(e.shared.gpu.math.lock().unwrap().len(), 2);
    render(&e, &math(&f, &("v+".repeat(990) + "2")), 6).unwrap();
    assert_eq!(e.shared.gpu.math.lock().unwrap().len(), 2, "another number needs no new shader");
}

#[test]
fn a_reference_comes_with_every_image() {
    let (f, _) = image("reference", [3000, 400], 3);
    let e = engine(1 << 30);
    let d = open(&f);
    for (i, fresh) in [(0, true), (1, false)] {
        let d = with(&d, &[set(1, 0, Value::Float(i as f32 + 0.5))]);
        e.view(Arc::new(d), 4, Some(1), None, fresh);
        let mut images = 0;
        loop {
            match next(&e, Duration::from_secs(20)) {
                Msg::Image { img, reference, .. } => {
                    let r = reference.expect("a reference");
                    assert_eq!((r.size, r.reduced, r.full), (img.size, img.reduced, img.full));
                    assert!(!Arc::ptr_eq(&r, &img));
                    images += 1;
                    if img.reduced == 0 {
                        break;
                    }
                }
                Msg::Failed { text, .. } => panic!("{text}"),
                _ => {}
            }
        }
        assert_eq!(images, if fresh { 1 } else { 2 });
    }
}

#[test]
fn errors_name_the_node_and_the_cause() {
    let (f, _) = image("err-a", [40, 24], 3);
    let (g, _) = image("err-b", [41, 24], 3);
    let e = engine(1 << 30);
    assert!(render(&e, &Doc::starter(), 1).unwrap_err().contains("no file chosen"));
    let d = with(&open(&f), &[Edit::Disconnect { to: 2, input: 0 }]);
    assert!(render(&e, &d, 5).unwrap_err().starts_with("Node(2"));
    let d = with(
        &open(&f),
        &[
            Edit::Add { kind: Kind::Read, pos: Default::default() },
            set(6, 0, Value::Path(g.0.clone())),
            Edit::Connect { from: 6, to: 4, input: 1 },
        ],
    );
    assert!(render(&e, &d, 4).unwrap_err().contains("41 x 24"));
}

#[test]
fn freeze_and_bypass_pick_the_right_pixels() {
    let (f, img) = image("freeze", [33, 21], 3);
    let e = engine(1 << 30);
    let d = with(&open(&f), &[set(1, 0, Value::Float(1.0)), Edit::Freeze(2), set(1, 0, Value::Float(3.0))]);
    close(&render(&e, &d, 2).unwrap(), |c, i| img.data[c][i] * 2.0, 0.0);
    let d = with(&d, &[Edit::Freeze(2)]);
    close(&render(&e, &d, 2).unwrap(), |c, i| img.data[c][i] * 8.0, 0.0);
    let d = with(&d, &[Edit::Bypass(1)]);
    assert_eq!(render(&e, &d, 2).unwrap().data, img.data);
}

/// A graph that uses every kind of node.
fn busy(f: &File) -> Doc {
    with(
        &open(f),
        &[
            set(1, 0, Value::Float(0.7)),
            set(1, 2, Value::Float(1.8)),
            set(2, 1, Value::Curve(vec![[0.0, 0.0], [0.25, 0.18], [0.75, 0.85], [1.0, 1.0]])),
            set(3, 0, Value::Float(6.0)),
            Edit::Mix { id: 3, value: 0.9 },
        ],
    )
}

#[test]
fn the_same_graph_gives_the_same_bits() {
    let (f, _) = image("same", [500, 333], 3);
    let d = busy(&f);
    let want = render(&engine(1 << 30), &d, 5).unwrap(); // this engine is gone before the next starts
    for (budget, batch) in [(1 << 30, 1e5), (0, BATCH), (20 << 20, 3e6)] {
        let e = engine(budget); // different strips, no cache, and a cache that keeps overflowing
        for _ in 0..2 {
            assert!(render_with(&e, &d, 5, batch).unwrap() == want, "budget {budget}, batch {batch}");
        }
    }
    // Both threads at work on one small cache.
    let shared = engine(20 << 20).shared.clone();
    std::thread::scope(|s| {
        for _ in 0..3 {
            s.spawn(|| {
                for _ in 0..6 {
                    let mut k = Cooker::new(&shared, Stop { cook: &|| false, load: &|_| false }, &|_, _, _| ());
                    k.batch = 2e6;
                    assert!(k.render(&d, 5).unwrap() == want);
                }
            });
        }
    });
}

fn next(e: &Engine, limit: Duration) -> Msg {
    let start = Instant::now();
    loop {
        if let Some(m) = e.poll() {
            return m;
        }
        assert!(start.elapsed() < limit, "no answer from the engine in {limit:?}");
        std::thread::sleep(Duration::from_micros(200));
    }
}
const LONG: Duration = Duration::from_secs(30);

#[test]
fn a_drag_keeps_updating_and_ends_on_the_last_value() {
    let (f, img) = image("drag", [3000, 2000], 3);
    let e = engine(1 << 30);
    let d = open(&f);
    e.view(Arc::new(d.clone()), 1, None, None, true);
    let Msg::Image { img: first, summary: Some(s), .. } = next(&e, LONG) else { panic!("expected an image") };
    assert_eq!((first.reduced, first.size), (0, [3000, 2000]));
    let max = img.data[0].iter().copied().fold(0.0, f32::max);
    assert_eq!(s.stats[0].max, max, "the maximum counts every pixel");
    assert!((s.stats[0].median - 0.7).abs() < 0.01 && s.histogram.iter().sum::<u32>() > 500_000);

    // 125 moves a second. A preview must show for most of them, although each one interrupts the cook.
    let (mut previews, mut answered) = (0, 0);
    for i in 1..=100 {
        let doc = with(&d, &[set(1, 0, Value::Float(i as f32 * 0.01))]);
        e.view(Arc::new(doc), 1, None, Some(Instant::now()), false);
        std::thread::sleep(Duration::from_millis(8));
        while let Some(m) = e.poll() {
            if let Msg::Image { img, at, .. } = m {
                previews += (img.reduced > 0) as u32;
                answered += at.is_some() as u32;
            }
        }
    }
    println!("{previews} previews for 100 moves");
    assert!(previews > 20 && answered > 20, "{previews} previews, {answered} timed");
    let last = loop {
        match next(&e, LONG) {
            Msg::Image { img, .. } if img.reduced == 0 => break img,
            _ => {}
        }
    };
    let mut k = Cooker::new(&e.shared, Stop { cook: &|| false, load: &|_| false }, &|_, _, _| ());
    let got = k.read_back(1, &last).unwrap();
    close(&got, |c, i| img.data[c][i] * 2.0, 1e-6);
}

#[test]
fn cancel_and_newer_requests_interrupt_a_slow_cook() {
    let (f, _) = image("slow", [4000, 3000], 3);
    let e = engine(3 << 30);
    let mut d = with(&open(&f), &[set(3, 0, Value::Float(100.0))]);
    // Slow enough on any GPU: six wide blurs in a row.
    for i in 6..11 {
        let from = if i == 6 { 3 } else { i - 1 };
        let blur = Edit::Add { kind: Kind::Blur, pos: Default::default() };
        d = with(&d, &[blur, Edit::Connect { from, to: i, input: 0 }, set(i, 0, Value::Float(99.0))]);
    }
    let d = Arc::new(d);
    e.view(d.clone(), 0, None, None, true);
    let Msg::Image { .. } = next(&e, LONG) else { panic!("expected the source") };

    e.view(d.clone(), 10, None, None, true);
    std::thread::sleep(Duration::from_millis(150));
    assert!(e.poll().is_none(), "the cook was meant to be slow");
    let start = Instant::now();
    e.view(d.clone(), 0, None, None, true);
    let Msg::Image { .. } = next(&e, LONG) else { panic!("expected the source again") };
    let newer = start.elapsed();

    e.view(d.clone(), 10, None, None, true);
    std::thread::sleep(Duration::from_millis(150));
    let start = Instant::now();
    e.cancel();
    let Msg::Cancelled("cook") = next(&e, LONG) else { panic!("expected a cancel") };
    let cancel = start.elapsed();
    println!("newer request answered in {newer:?}, cancel in {cancel:?}");
    assert!(newer < Duration::from_secs(1) && cancel < Duration::from_secs(1), "{newer:?} {cancel:?}");
    assert!(e.status().jobs[0].is_none());
}

#[test]
fn exports_are_identical_and_never_overwrite_a_source() {
    let (f, _) = image("export", [300, 200], 3);
    let e = engine(1 << 30);
    let mut files = vec![];
    for (i, ext) in ["tif", "tif", "fits", "fits"].into_iter().enumerate() {
        let out = File(f.0.with_extension(format!("{i}.{ext}")));
        let d = with(&busy(&f), &[set(5, 0, Value::Path(out.0.clone())), set(5, 1, Value::Choice(1))]);
        e.export(Arc::new(d), 5);
        let Msg::Exported { node: 5, .. } = next(&e, LONG) else { panic!("expected an export") };
        files.push(std::fs::read(&out.0).unwrap());
    }
    assert!(files[0] == files[1] && files[2] == files[3]);
    let before = std::fs::read(&f.0).unwrap();
    e.export(Arc::new(with(&open(&f), &[set(5, 0, Value::Path(f.0.clone()))])), 5);
    let Msg::Failed { node: 5, text, export: true } = next(&e, LONG) else { panic!("expected a refusal") };
    assert!(text.contains("not be overwritten"), "{text}");
    assert_eq!(std::fs::read(&f.0).unwrap(), before);
}

/// `cargo test --release -- --ignored --nocapture cook_cost`
#[test]
#[ignore = "measurement, not a check"]
fn cook_cost() {
    let f = File(std::env::temp_dir().join(format!("node-editor-{}-cost.tif", std::process::id())));
    image_io::write_sample(&f.0, 6000, 4000).unwrap();
    let e = engine(4 << 30);
    let d = busy(&f);
    for id in 0..5 {
        let times = Mutex::new(vec![]);
        let report = |n, _, ms: Option<(f32, &str)>| times.lock().unwrap().extend(ms.filter(|_| n == id).map(|m| m.0));
        for i in 0..6 {
            let d = if id == 1 { with(&d, &[set(1, 0, Value::Float(i as f32 * 0.01 + 0.01))]) } else { d.clone() };
            let d = if id == 3 { with(&d, &[set(3, 0, Value::Float(6.0 + 0.1 * (i + 1) as f32))]) } else { d };
            let d = if id == 2 { with(&d, &[Edit::Mix { id: 2, value: 0.9 - 0.1 * i as f32 }]) } else { d };
            let d = if id == 4 { with(&d, &[set(4, 1, Value::Float(0.4 + 0.1 * i as f32))]) } else { d };
            let mut k = Cooker::new(&e.shared, Stop { cook: &|| false, load: &|_| false }, &report);
            k.cook(&d, id).unwrap();
        }
        let v = times.lock().unwrap();
        println!(
            "{:<12} {:8.1} ms, repeat median {:.1} ms",
            d.nodes[&id].name,
            v[0],
            crate::metrics::percentile(&v, 0.5)
        );
    }
}
