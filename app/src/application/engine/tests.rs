//! Runs on the real GPU and compares with plain CPU arithmetic.
use std::sync::OnceLock;

use super::*;
use crate::application::graph::doc::{Edit, History, KINDS, Value};
use crate::application::math::{curve_at, gaussian, slopes};
use crate::nodes::channel::blend::MODES;
use crate::nodes::stretch::{asinh::asinh, ghs::Ghs};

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
    let d = with(&d, &[Edit::Connect { from: 6, to: 1, input: 1, out: 0 }]);
    let m = |i: usize| 0.7 * mask.data[0][i].clamp(0.0, 1.0);
    close(&render(&e, &d, 1).unwrap(), |c, i| mixed(img.data[c][i], m(i)), 2e-5);
    // A color image is no mask.
    let d = with(&d, &[Edit::Connect { from: 0, to: 1, input: 1, out: 0 }]);
    assert!(render(&e, &d, 1).unwrap_err().contains("mono"));
}

#[test]
fn curves_match_the_editor_and_do_not_clamp() {
    let (f, img) = image("curve", [64, 64], 3);
    let points = vec![[0.0, 0.05], [0.3, 0.2], [0.6, 0.75], [1.0, 0.95]];
    let m = slopes(&points);
    let e = engine(1 << 30);
    for channel in 0..4 {
        let d = with(&open(&f), &[set(2, channel, Value::Curve(points.clone()))]);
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
            Edit::Connect { from: 6, to: 4, input: 1, out: 0 },
            set(4, 1, Value::Float(0.35)),
        ],
    );
    let e = engine(1 << 30);
    // Color mixes the channels, and has a test of its own.
    for (i, mode) in MODES.iter().enumerate().filter(|m| *m.1 != "Color") {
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
            Edit::Connect { from: 6, to: 4, input: 0, out: 0 },
            Edit::Connect { from: 0, to: 4, input: 1, out: 0 },
            set(4, 0, Value::Choice(1)),
            Edit::AddRow(4),
            Edit::Connect { from: 6, to: 4, input: 3, out: 0 },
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
    let wire = Edit::Connect { from: 0, to: 6, input: 0, out: 0 };
    with(&open(f), &[add, wire, set(6, 0, Value::Expr(text.into()))])
}

#[test]
fn pixel_math_matches_the_cpu() {
    use crate::application::graph::expr::{Expr, Var};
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
        Edit::Connect { from: 7, to: 6, input: 2, out: 0 },
        Edit::Connect { from: 0, to: 6, input: 3, out: 0 },
    ];
    let d = with(&math(&f, "G = in2 * 0.5 + in3.r"), &more);
    let got = render(&e, &d, 6).unwrap();
    assert_eq!((&got.data[0], &got.data[2]), (&img.data[0], &img.data[2]), "channels that are not set stay");
    close(&got, |c, i| if c == 1 { mono.data[0][i] * 0.5 + img.data[0][i] } else { img.data[c][i] }, 1e-6);

    // Three mono images become one in color.
    let d = with(
        &d,
        &[Edit::Connect { from: 7, to: 6, input: 0, out: 0 }, set(6, 0, Value::Expr("R = in1; G = in2; B = 0".into()))],
    );
    let got = render(&e, &d, 6).unwrap();
    assert_eq!(got.data.len(), 3);
    assert_eq!((&got.data[0], &got.data[1]), (&mono.data[0], &mono.data[0]));
    assert!(got.data[2].iter().all(|v| *v == 0.0));

    // K gives a mono image that works as a mask.
    let d = with(
        &math(&f, "K = R > 0.5"),
        &[Edit::Connect { from: 6, to: 1, input: 1, out: 0 }, set(1, 1, Value::Float(0.25))],
    );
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
        e.view(Arc::new(d), 4, Some(1), None, None, fresh);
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
            Edit::Connect { from: 6, to: 4, input: 1, out: 0 },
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

/// Pixels as bits, because `==` takes -0 for 0 and no two NaN are equal.
fn bits(p: &Planes) -> Vec<Vec<u32>> {
    p.data.iter().map(|c| c.iter().map(|v| v.to_bits()).collect()).collect()
}

/// Every pixel op, masks, mono layers and more extra images than one pass can read.
fn crowded(f: &File) -> Doc {
    let mut d = with(&Doc::default(), &[Edit::Add { kind: Kind::Read, pos: Default::default() }]);
    let mut add = |kind, inputs: &[(usize, NodeId)], params: &[(usize, Value)], mix| {
        let id = d.add(kind, Default::default());
        let n = d.node_mut(id).unwrap();
        if kind == Kind::Blend && inputs.len() > 3 {
            let rows = inputs.len() / 2;
            n.params = (0..rows).flat_map(|r| [Value::Choice(r % MODES.len()), Value::Float(0.6)]).collect();
            n.inputs = vec![None; 1 + rows * 2];
        }
        inputs.iter().for_each(|(i, from)| n.inputs[*i] = Some(*from));
        params.iter().for_each(|(i, v)| n.params[*i] = v.clone());
        n.mix = mix;
        id
    };
    let v = Value::Float;
    let mut masks = vec![];
    for i in 0..5 {
        masks.push(add(Kind::Luma, &[(0, 0)], &[(0, v(0.1 * i as f32)), (2, v(0.2))], 1.0));
    }
    let mut at = add(Kind::Exposure, &[(0, 0), (1, masks[0])], &[(0, v(0.37)), (1, v(-0.011)), (2, v(1.31))], 0.83);
    at = add(
        Kind::Curves,
        &[(0, at)],
        &[(0, Value::Choice(2)), (1, Value::Curve(vec![[0.0, 0.02], [0.3, 0.41], [1.0, 0.97]]))],
        1.0,
    );
    at = add(Kind::Mtf, &[(0, at), (1, masks[1])], &[(0, v(0.013)), (1, v(0.31))], 1.0);
    at = add(Kind::Ghs, &[(0, at)], &[(0, v(1.7)), (1, v(0.6)), (2, v(0.21))], 0.91);
    at = add(Kind::Asinh, &[(0, at), (1, masks[2])], &[(0, v(1.2)), (1, v(0.004))], 1.0);
    let layers = [(0, at), (1, 0), (2, masks[0]), (3, masks[3]), (4, masks[1]), (5, 0), (6, masks[2])];
    at = add(Kind::Blend, &layers, &[], 1.0);
    let more = [(0, at), (1, masks[4]), (2, masks[0]), (3, 0), (4, masks[3])];
    at = add(Kind::Blend, &more, &[], 1.0);
    for i in 0..40 {
        let by = v(if i % 2 == 0 { 0.137 } else { -0.129 });
        at = add(Kind::Exposure, &[(0, at), (1, masks[i % 5])], &[(0, by), (2, v(1.01))], 0.97);
    }
    d.viewed = Some(at);
    with(&d, &[set(0, 0, Value::Path(f.0.clone()))])
}

#[test]
fn a_run_gives_the_same_bits_as_its_ops_one_by_one() {
    // Also numbers at the edge of what a float holds, where a register could keep more than a texture.
    let (f, mut img) = image("runs", [211, 97], 3);
    let odd = [0.0, -0.0, 1e-42, -1e-42, 1e-38, 3e38, -3e38, 1e-20, 1.0, f32::MIN_POSITIVE];
    img.data.iter_mut().for_each(|c| c[..10].copy_from_slice(&odd));
    image_io::write(&f.0, &img, "32F", &|_| Ok(())).unwrap();
    for d in [crowded(&f), busy(&f)] {
        let id = d.viewed.unwrap();
        let id = if d.nodes.len() < 10 { 5 } else { id };
        let cook = |longest, budget| {
            let e = engine(budget);
            let mut k = Cooker::new(&e.shared, Stop { cook: &|| false, load: &|_| false }, &|_, _, _| ());
            k.longest = longest;
            bits(&k.render(&d, id).unwrap())
        };
        let want = cook(1, 1 << 30);
        for (longest, budget) in [(2, 1 << 30), (7, 0), (RUN, 1 << 30), (RUN, 0)] {
            assert!(cook(longest, budget) == want, "runs of {longest}, budget {budget}");
        }
    }
}

/// Checks an area of a part against the whole image.
fn same_part(got: &Planes, img: &Img, want: &[Vec<u32>], area: Area) {
    let (w, [x0, y0], [left, top]) = (img.size[0], area.at, img.start());
    for (plane, want) in bits(got).iter().zip(want) {
        for y in y0..area.to[1] {
            for x in x0..area.to[0] {
                let g = plane[((y - top) * got.size[0] + x - left) as usize];
                assert!(g == want[(y * w + x) as usize], "{area:?} at {x}, {y}");
            }
        }
    }
}

#[test]
fn parts_are_the_same_as_in_the_whole() {
    let (f, _) = image("parts", [403, 301], 3);
    let mut d = with(&busy(&f), &[Edit::Add { kind: Kind::Luma, pos: Default::default() }]);
    let refine = d.add(Kind::MaskRefine, Default::default());
    let luma = refine - 1;
    d.node_mut(luma).unwrap().inputs[0] = Some(2);
    d.node_mut(refine).unwrap().inputs[0] = Some(luma);
    d = with(&d, &[set(refine, 0, Value::Float(5.0)), set(refine, 1, Value::Float(3.0))]);
    d.node_mut(4).unwrap().inputs[2] = Some(refine);
    let want = bits(&render(&engine(1 << 30), &d, 5).unwrap());
    let e = engine(1 << 30);
    let cooker = || Cooker::new(&e.shared, Stop { cook: &|| false, load: &|_| false }, &|_, _, _| ());
    for (at, to) in [([130, 90], [200, 160]), ([210, 100], [290, 140]), ([0, 250], [60, 301]), ([390, 20], [403, 29])] {
        let area = Area { at, to };
        let mut k = cooker();
        k.timed = false;
        k.count(&d, &[5]);
        let img = k.cook_part(&d, 5, area).unwrap();
        let got = k.read_back(5, &img).unwrap();
        assert!(img.has(area) && !img.has(Area::ALL));
        assert!(img.tex.shape()[0] <= to[0] - at[0] + 80, "a part takes little memory");
        same_part(&got, &img, &want, area);
    }
    assert!(bits(&cooker().render(&d, 5).unwrap()) == want);
}

#[test]
fn what_is_in_sight_comes_first_and_sharp() {
    let (f, _) = image("sight", [3000, 2000], 3);
    let d = busy(&f);
    let want = bits(&render(&engine(2 << 30), &d, 5).unwrap());
    let e = engine(2 << 30);
    e.view(Arc::new(with(&d, &[set(1, 0, Value::Float(0.5))])), 5, None, None, None, true);
    let Msg::Image { part: None, .. } = next(&e, LONG) else { panic!("the first image is always whole") };
    let read = |img: &Arc<Img>| {
        let mut k = Cooker::new(&e.shared, Stop { cook: &|| false, load: &|_| false }, &|_, _, _| ());
        k.read_back(5, img).unwrap()
    };
    e.look(Look { part: [0.5, 0.25, 0.75, 0.5], zoom: 1.0 });
    for (stops, same) in [(0.9, false), (0.7, true)] {
        let doc = with(&d, &[set(1, 0, Value::Float(stops))]);
        e.view(Arc::new(doc.clone()), 5, Some(3), None, None, false);
        let Msg::Image { img, part: Some(part), reference: Some(r), .. } = next(&e, LONG) else { panic!("no part") };
        assert_eq!((img.reduced, r.reduced), (0, 0), "one to one shows real pixels");
        assert!(part[0] <= 0.5 && part[1] <= 0.25 && part[2] >= 0.75 && part[3] >= 0.5, "{part:?}");
        assert!(part[2] - part[0] < 0.27 && part[3] - part[1] < 0.27, "{part:?}");
        let got = read(&img);
        if same {
            same_part(&got, &img, &want, Area { at: [1500, 500], to: [2250, 1000] });
        }
        // The histogram is that of the whole image, not of the part.
        let Msg::Scope { histogram, .. } = next(&e, LONG) else { panic!("a histogram must follow") };
        assert!(histogram.bins.iter().sum::<u32>() > 300_000);
        let Msg::Image { img, part: None, .. } = next(&e, LONG) else { panic!("the whole image must follow") };
        assert_eq!(bits(&read(&img)) == want, same);
        let Msg::Summary { .. } = next(&e, LONG) else { panic!("statistics come last") };
        // What the edited node reads stays at hand, at full size and for the preview.
        assert!(e.shared.cache.lock().unwrap().pinned.contains(&Keys::new(&stat).key(&doc, 0)));
    }
}

#[test]
fn the_first_look_is_sharp_but_never_too_much() {
    let first = |part, zoom, full| Look::first(Some(Look { part, zoom }), full);
    let all = [0.0, 0.0, 1.0, 1.0];
    assert_eq!(first(all, 0.225, [6000, 4000]), (2, Area::ALL));
    assert_eq!(first(all, 1.0, [6000, 4000]), (2, Area::ALL), "all of it does not fit at full size");
    assert_eq!(first(all, 1.0, [1500, 1000]), (0, Area::ALL));
    assert_eq!(first([0.25, 0.25, 0.5, 0.5], 1.0, [6000, 4000]).0, 0);
    assert_eq!(first([0.0, 0.0, 0.5, 0.5], 0.4, [6000, 4000]).0, 1);
    assert_eq!(first([1.2, 0.0, 1.5, 1.0], 8.0, [6000, 4000]), (2, Area::ALL), "nothing in sight");
    for zoom in [0.01, 0.3, 0.6, 1.0, 32.0] {
        for wide in [0.01, 0.3, 0.8, 1.0] {
            let (level, area) = first([0.0, 0.0, wide, 1.0], zoom, [20_000, 9000]);
            let size = [20_000 >> level, 9000 >> level];
            let a = area.inside(size);
            assert!(a.to[0] * a.to[1] <= PREVIEW_SIZE * PREVIEW_SIZE && a.to[0] > 0, "{zoom} {wide}: {level} {a:?}");
        }
    }
}

#[test]
fn the_budget_leaves_room_for_others() {
    let gb = |used, total, held: f32, shared| fair_budget(Some((used, total)), (held * GB) as u64, shared) as f32 / GB;
    assert!((gb(8.0, 16.0, 0.0, true) - 16.0 / 3.0).abs() < 0.01, "no more than a third");
    assert!((gb(12.0, 16.0, 1.0, true) - 3.0).abs() < 0.01, "4 free and 1 held, less 2");
    assert_eq!(gb(15.9, 16.0, 0.0, true), 1.0, "never nothing");
    assert_eq!(gb(30.0, 64.0, 0.0, false), 8.0);
    let e = engine(1 << 30);
    let (f, _) = image("budget", [2000, 1000], 3);
    render(&e, &busy(&f), 5).unwrap();
    assert!(e.memory().0 > 100 << 20);
    e.set_budget(50 << 20);
    assert!(e.memory().0 <= 50 << 20, "a smaller budget takes effect at once");
}

#[test]
fn the_cache_keeps_what_is_dear_to_make() {
    let e = engine(0);
    let gpu = &e.shared.gpu;
    let img = || {
        let t = gpu.device.create_texture(&texture([64, 64, 1], 7));
        Arc::new(Img::new(Arc::new(Tex { texture: t, levels: 7 }), 0, [64, 64], 0, "32F", false))
    };
    let one = bytes([64, 64, 1]);
    let mut c = Cache { budget: one * 4, ..Default::default() };
    for (key, cost) in [(1, 300.0), (2, 1.0), (3, 2.0), (4, 1.0)] {
        c.insert(key, img(), (key as u32, 0), cost);
    }
    c.pinned.insert(2);
    let held = c.get(4).unwrap(); // the viewer shows it
    assert!(c.make_room([64, 64, 1], 7).is_some());
    assert!(!c.map.contains_key(&3), "the cheapest that is neither held nor read by the edited node goes");
    assert_eq!(c.map.len(), 3);
    drop(held);
    // Something dear still leaves once enough other work has passed without it.
    let mut rounds = 0;
    while c.map.contains_key(&1) {
        rounds += 1;
        assert!(rounds < 2000, "unused results must age");
        c.spare.clear();
        c.make_room([64, 64, 1], 7);
        c.insert(100 + rounds, img(), (100 + rounds as u32, 0), 1.0);
    }
    assert!(rounds > 100 && c.map.contains_key(&2), "{rounds}");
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
    e.view(Arc::new(d.clone()), 1, None, None, None, true);
    let Msg::Image { img: first, summary: Some(s), .. } = next(&e, LONG) else { panic!("expected an image") };
    assert_eq!((first.reduced, first.size), (0, [3000, 2000]));
    let max = img.data[0].iter().copied().fold(0.0, f32::max);
    assert_eq!(s.stats[0].max, max, "the maximum counts every pixel");
    assert!((s.stats[0].median - 0.7).abs() < 0.01 && s.histogram.bins.iter().sum::<u32>() > 500_000);

    // 125 moves a second. A preview must show for most of them, although each one interrupts the cook.
    let (mut previews, mut answered) = (0, 0);
    for i in 1..=100 {
        let doc = with(&d, &[set(1, 0, Value::Float(i as f32 * 0.01))]);
        e.view(Arc::new(doc), 1, None, None, Some(Instant::now()), false);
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
        d = with(&d, &[blur, Edit::Connect { from, to: i, input: 0, out: 0 }, set(i, 0, Value::Float(99.0))]);
    }
    let d = Arc::new(d);
    e.view(d.clone(), 0, None, None, None, true);
    let Msg::Image { .. } = next(&e, LONG) else { panic!("expected the source") };

    e.view(d.clone(), 10, None, None, None, true);
    std::thread::sleep(Duration::from_millis(150));
    assert!(e.poll().is_none(), "the cook was meant to be slow");
    let start = Instant::now();
    e.view(d.clone(), 0, None, None, None, true);
    let Msg::Image { .. } = next(&e, LONG) else { panic!("expected the source again") };
    let newer = start.elapsed();

    e.view(d.clone(), 10, None, None, None, true);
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
        let d = with(&busy(&f), &[set(5, 0, Value::Path(out.0.clone()))]);
        e.export(Arc::new(d), 5);
        let Msg::Exported { node: 5, .. } = next(&e, LONG) else { panic!("expected an export") };
        files.push(std::fs::read(&out.0).unwrap());
    }
    assert!(files[0] == files[1] && files[2] == files[3]);
    let before = std::fs::read(&f.0).unwrap();
    e.export(Arc::new(with(&open(&f), &[set(5, 0, Value::Path(f.0.clone()))])), 5);
    let Msg::Exported { node: 5, path, .. } = next(&e, LONG) else { panic!("expected an export") };
    let path = File(path);
    assert!(path.0 != f.0 && path.0.to_string_lossy().ends_with("export_2.tif"), "{}", path.0.display());
    e.export(Arc::new(open(&f)), 5);
    let Msg::Failed { node: 5, text, export: true } = next(&e, LONG) else { panic!("expected a refusal") };
    assert!(text.contains("no folder"), "{text}");
    assert_eq!(std::fs::read(&f.0).unwrap(), before);
}

#[test]
fn a_sequence_is_exported_image_by_image() {
    let folder = std::env::temp_dir().join(format!("astrographics-{}-frames", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let mut files = vec![];
    for i in 1..=4 {
        let (f, _) = image(&format!("frame-{i}"), [40 + i, 30], 1);
        files.push(folder.join(format!("l_{i}.tif")));
        std::fs::copy(&f.0, files.last().unwrap()).unwrap();
    }
    std::fs::write(&files[1], "not an image").unwrap();
    let e = engine(1 << 30);
    let start =
        with(&Doc::starter(), &[Edit::Sequence(files[0].clone(), None), set(5, 0, Value::Path(folder.join("out")))]);
    let ids = |d: &Doc| crate::application::graph::doc::sequences(&d.flat().0, 5);
    let id = ids(&start).unwrap()[0];
    let turns = || files.iter().map(|f| vec![(id, f.clone())]).collect::<Vec<_>>();
    // Each image is what a Read File node with it gives, and the one that cannot be read stops nothing.
    e.export_all(Arc::new(start.flat().0), 5, turns(), 7);
    let Msg::Skipped { file, .. } = next(&e, LONG) else { panic!("expected a file that cannot be read") };
    assert_eq!(file, files[1]);
    let Msg::Swept { node: 5, key: 7, written: 3, count: 4, stopped: false, .. } = next(&e, LONG) else {
        panic!("expected the end")
    };
    assert!(e.status().sweep.is_none() && e.status().queue.is_empty());
    for i in [0, 2, 3] {
        let one = with(&Doc::starter(), &[set(0, 0, Value::Path(files[i].clone()))]);
        let want = render(&e, &one, 5).unwrap();
        let got = image_io::read(&folder.join("out").join(format!("l_{}_edit.tif", i + 1)), &|_| Ok(())).unwrap();
        assert!(got.size == want.size && got.data == want.data, "image {i}");
    }
    // A name of one's own gets numbers.
    let named = with(&start, &[set(5, 1, Value::Expr("m42.fits".into()))]);
    e.export_all(Arc::new(named.flat().0), 5, turns()[2..].to_vec(), 7);
    let Msg::Swept { written: 2, .. } = next(&e, LONG) else { panic!("expected the end") };
    assert!(folder.join("out/m42_001.fits").exists() && folder.join("out/m42_002.fits").exists());
    // Finished pixels of one image have no place in the others.
    let frozen = with(&start, &[Edit::Freeze(1)]);
    assert!(ids(&frozen).unwrap_err().contains("one image"));
    let starless = with(&start, &[Edit::Insert { kind: Kind::StarNet, after: 1 }]);
    assert!(ids(&starless).unwrap_err().contains("one image at a time"));
    let id = starless.last_added().unwrap();
    assert_eq!(ids(&with(&starless, &[Edit::Bypass(id)])).unwrap().len(), 1);
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn stretches_match_the_formulas_and_are_neutral_at_first() {
    let (f, img) = image("stretch", [101, 67], 3);
    let (m, mono) = image("stretch-mono", [64, 64], 1);
    let e = engine(1 << 30);
    let node = |f: &File, kind, edits: &[(usize, Value)]| {
        let edits: Vec<_> = edits.iter().map(|(p, v)| set(6, *p, v.clone())).collect();
        with(&with(&open(f), &[Edit::Insert { kind, after: 0 }]), &edits)
    };
    for kind in [Kind::Mtf, Kind::Ghs, Kind::Asinh] {
        assert_eq!(render(&e, &node(&f, kind, &[]), 6).unwrap().data, img.data, "{kind:?} is not neutral");
    }
    let num = |v: f32| Value::Float(v);
    let at = |c: usize, i: usize| img.data[c][i] as f64;

    let d = node(&f, Kind::Mtf, &[(0, num(0.1)), (1, num(0.02)), (2, num(0.9)), (3, Value::Choice(1))]);
    let t = Mtf { shadows: 0.1f32 as f64, midtones: 0.02f32 as f64, highlights: 0.9f32 as f64 };
    close(&render(&e, &d, 6).unwrap(), |c, i| t.at(at(c, i)) as f32, 2e-5);

    for b in [-3.0, -1.0, 0.0, 1.5, 8.0] {
        let p = [3.0, b, 0.2, 0.05, 0.7];
        let mut edits: Vec<_> = p.iter().enumerate().map(|(i, v)| (i, num(*v))).filter(|e| e.1 != num(0.0)).collect();
        edits.push((5, Value::Choice(0)));
        let d = node(&f, Kind::Ghs, &edits);
        let g = Ghs::new(3.0, b as f64, 0.2, 0.05, 0.7);
        close(&render(&e, &d, 6).unwrap(), |c, i| g.at(at(c, i)) as f32, 3e-5);
    }

    let d = node(&f, Kind::Asinh, &[(0, num(5.0)), (2, Value::Choice(1))]);
    close(&render(&e, &d, 6).unwrap(), |c, i| asinh(5.0, at(c, i)) as f32, 2e-5);
    let d = node(&m, Kind::Asinh, &[(0, num(5.0))]);
    close(&render(&e, &d, 6).unwrap(), |c, i| asinh(5.0, mono.data[c][i] as f64) as f32, 2e-5);

    // Keeping colors: channel ratios stay, and the brightness follows the curve.
    let d = node(&f, Kind::Asinh, &[(0, num(5.0)), (1, num(0.05))]);
    let got = render(&e, &d, 6).unwrap();
    let light = |p: &Planes, i: usize| 0.2126 * p.data[0][i] + 0.7152 * p.data[1][i] + 0.0722 * p.data[2][i];
    for i in (0..img.data[0].len()).filter(|i| light(&img, *i) > 0.1) {
        let want = asinh(5.0, (light(&img, i) as f64 - 0.05) / 0.95) as f32;
        assert!((light(&got, i) - want).abs() < 3e-5, "pixel {i}");
        let factor = want / (light(&img, i) - 0.05);
        assert!((got.data[0][i] - (img.data[0][i] - 0.05) * factor).abs() < 1e-4, "pixel {i}");
    }
}

#[test]
fn an_mtf_stretch_keeps_hues() {
    // Orange, a red with nearly no blue, a pale sky, one below the black point, one below 0, and a bright orange star.
    let colors = [
        [0.06, 0.03, 0.01],
        [0.05, 0.02, 0.001],
        [0.021, 0.02, 0.019],
        [0.012, 0.008, 0.004],
        [-0.01, 0.002, -0.004],
        [0.9, 0.5, 0.1f32],
        [3.0, 1.5, 0.5],
    ];
    let (f, _) = painted("hues", [7, 1], 3, |c, x, _| colors[x as usize][c]);
    let e = engine(1 << 30);
    for (shadows, midtones) in [(0.0, 0.02), (0.01, 0.02), (0.01, 0.5), (0.002, 0.8)] {
        let (d, id) = only(&f, Kind::Mtf, &[("shadows", F(shadows)), ("midtones", F(midtones))]);
        let got = render(&e, &d, id).unwrap();
        let t = Mtf { shadows: shadows as f64, midtones: midtones as f64, highlights: 1.0 };
        for (i, from) in colors.into_iter().enumerate() {
            let to = [0, 1, 2].map(|c| got.data[c][i]);
            let what = format!("{from:?} became {to:?} with {shadows} and {midtones}");
            let cpu = t.color(from);
            assert!((0..3).all(|c| (to[c] - cpu[c]).abs() < 1e-4 * cpu[c].abs().max(1.0)), "{what}, not {cpu:?}");
            let light = crate::application::math::luminance;
            let want = t.at(light(from) as f64) as f32;
            assert!((light(to) - want).abs() < 1e-4 * want.abs().max(1.0), "{what}: the brightness");
            // The hue is where the middle channel lies between the other two.
            let hue = |v: [f32; 3]| (v[1] - v[2]) / (v[0] - v[2]);
            if light(from) > shadows {
                assert!((hue(to) - hue(from)).abs() < 2e-3, "{what}: the hue");
            }
            if from[0] <= 1.0 {
                assert!(to[0] <= 1.0001, "{what}: brighter than white");
            }
        }
    }
}

#[test]
fn masks_match_the_cpu() {
    let (a, pa) = image("mask-a", [90, 70], 3);
    let (b, pb) = image("mask-b", [90, 70], 1);
    let e = engine(1 << 30);
    let new = |kind| Edit::Add { kind, pos: Default::default() };
    let join = |from, to, input| Edit::Connect { from, to, input, out: 0 };
    let d = with(
        &open(&a),
        &[
            new(Kind::Read), // 6
            set(6, 0, Value::Path(b.0.clone())),
            new(Kind::Luma),      // 7
            new(Kind::MaskMerge), // 8
            join(0, 7, 0),
            join(7, 8, 0),
            join(6, 8, 1),
        ],
    );
    let smooth = |lo: f32, hi: f32, v: f32| {
        let t = ((v - lo) / (hi - lo)).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    let light = |i: usize| 0.2126 * pa.data[0][i] + 0.7152 * pa.data[1][i] + 0.0722 * pa.data[2][i];
    let luma = |i: usize| smooth(0.1, 0.3, light(i));
    let got = render(&e, &d, 7).unwrap();
    assert_eq!(got.data.len(), 1, "a mask has one channel");
    close(&got, |_, i| luma(i), 1e-5);
    let band = with(&d, &[set(7, 1, Value::Float(0.6)), set(7, 3, Value::Choice(1))]);
    close(&render(&e, &band, 7).unwrap(), |_, i| 1.0 - luma(i) * (1.0 - smooth(0.5, 0.7, light(i))), 1e-5);

    let second = |i: usize| pb.data[0][i].clamp(0.0, 1.0);
    type Op = fn(f32, f32) -> f32;
    let ops: [Op; 6] = [
        |a, b| 1.0 - (1.0 - a) * (1.0 - b),
        |a, b| a * b,
        |a, b| a * (1.0 - b),
        f32::max,
        f32::min,
        |a, b| a.min(1.0 - b),
    ];
    for (k, op) in ops.into_iter().enumerate() {
        let mut edits = vec![];
        if k % 3 > 0 {
            edits.push(set(8, 0, Value::Choice(k % 3)));
        }
        if k > 2 {
            edits.push(set(8, 1, Value::Choice(1)));
        }
        close(&render(&e, &with(&d, &edits), 8).unwrap(), |_, i| op(luma(i), second(i)), 1e-5);
    }
}

#[test]
fn mask_refine_grows_round_and_undoes_nothing_else() {
    // One white square in the dark.
    let size = [101u32, 101];
    let inside = |x: i32, y: i32| (48..53).contains(&x) && (48..53).contains(&y);
    let data = (0..101 * 101).map(|i| inside(i % 101, i / 101) as u32 as f32).collect();
    let f = File(std::env::temp_dir().join(format!("node-editor-{}-refine.tif", std::process::id())));
    image_io::write(&f.0, &Planes { size, data: vec![data], depth: "32F" }, "32F", &|_| Ok(())).unwrap();
    let e = engine(1 << 30);
    let d = with(&open(&f), &[Edit::Add { kind: Kind::MaskRefine, pos: Default::default() }]);
    let d = with(&d, &[Edit::Connect { from: 0, to: 6, input: 0, out: 0 }]);
    let at = |p: &Planes, x: usize, y: usize| p.data[0][y * 101 + x];
    let plain = render(&e, &d, 6).unwrap();
    assert!((at(&plain, 50, 50), at(&plain, 47, 50)) == (1.0, 0.0), "neutral at first");
    let grown = render(&e, &with(&d, &[set(6, 0, Value::Float(20.0))]), 6).unwrap();
    for angle in 0..32 {
        let (s, c) = (angle as f32 / 32.0 * std::f32::consts::TAU).sin_cos();
        let to = |r: f32| ((50.0 + c * r).round() as usize, (50.0 + s * r).round() as usize);
        let (near, far) = (to(19.0), to(26.0));
        assert_eq!((at(&grown, near.0, near.1), at(&grown, far.0, far.1)), (1.0, 0.0), "angle {angle}");
    }
    let gone = render(&e, &with(&d, &[set(6, 0, Value::Float(-3.0))]), 6).unwrap();
    assert!(gone.data[0].iter().all(|v| *v == 0.0), "shrinking by 3 removes a square of 5");
    let soft = with(&d, &[set(6, 1, Value::Float(3.0)), set(6, 4, Value::Choice(1))]);
    let soft = render(&e, &soft, 6).unwrap();
    let edge = at(&soft, 46, 50);
    assert!(at(&soft, 50, 50) < edge && edge < at(&soft, 10, 10), "feathered and inverted");
}

#[test]
fn stars_become_points_and_a_mask() {
    // Flat sky with stars on a grid, wide enough to survive the quick preview.
    let size = [3000u32, 2000];
    let mut data = vec![0.02f32; 3000 * 2000];
    let mut places = vec![];
    for i in 0..60i32 {
        let (cx, cy) = (150 + i % 10 * 290, 180 + i / 10 * 320);
        places.push((cx as f32, cy as f32));
        for (y, x) in (cy - 20..cy + 20).flat_map(|y| (cx - 20..cx + 20).map(move |x| (y, x))) {
            let d = ((x - cx).pow(2) + (y - cy).pow(2)) as f32;
            data[y as usize * 3000 + x as usize] += 0.5 * (-d / 18.0).exp();
        }
    }
    let f = File(std::env::temp_dir().join(format!("node-editor-{}-star-grid.tif", std::process::id())));
    let planes = Planes { size, data: vec![data.clone(), data.clone(), data], depth: "32F" };
    image_io::write(&f.0, &planes, "32F", &|_| Ok(())).unwrap();
    let e = engine(2 << 30);
    let d = with(
        &open(&f),
        &[Edit::Insert { kind: Kind::Stars, after: 0 }, Edit::Insert { kind: Kind::StarMask, after: 6 }],
    );
    e.view(Arc::new(d.clone()), 6, None, None, None, true);
    let (img, stars) = match next(&e, LONG) {
        Msg::Image { img, stars: Some(stars), .. } => (img, stars),
        Msg::Failed { text, .. } => panic!("expected stars, but {text}"),
        _ => panic!("expected stars"),
    };
    assert_eq!((img.full, img.channels, stars.list.len()), (size, 3, 60), "the image itself, with its stars");
    for (x, y) in &places {
        assert!(stars.list.iter().any(|s| (s.x - x).hypot(s.y - y) < 0.3 && (s.fwhm / 7.06 - 1.0).abs() < 0.1));
    }
    assert!(e.status().notes[&6].starts_with("60 stars · FWHM 7"), "{:?}", e.status().notes);
    let mask = render(&e, &d, 7).unwrap();
    assert_eq!(mask.data.len(), 1);
    let at = |x: f32, y: f32| mask.data[0][y as usize * 3000 + x as usize];
    assert!(places.iter().all(|(x, y)| at(*x, *y) == 1.0 && at(x + 60.0, *y) == 0.0));
    // A quick preview of the mask has the same stars in the same places.
    let mut k = Cooker::new(&e.shared, Stop { cook: &|| false, load: &|_| false }, &|_, _, _| ());
    k.level = 1;
    let small = k.cook(&d, 7).unwrap();
    let small = k.read_back(7, &small).unwrap();
    assert_eq!(small.size, [1500, 1000]);
    assert!(places.iter().all(|(x, y)| small.data[0][(*y as usize / 2) * 1500 + *x as usize / 2] > 0.99));
}

#[test]
fn merged_nodes_hold_their_pixels() {
    let (f, _) = image("merge", [120, 80], 3);
    let e = engine(1 << 30);
    let d = with(&open(&f), &[set(1, 0, Value::Float(0.5)), set(3, 0, Value::Float(2.0))]);
    let flat = |d: &Doc| d.flat().0;
    let before = render(&e, &d, 4).unwrap().data;
    for bake in [false, true] {
        let m = with(&d, &[Edit::Merge { ids: vec![1, 2, 3, 4], bake }]);
        let id = m.last_added().unwrap();
        assert_eq!(render(&e, &flat(&m), id).unwrap().data, before);
        e.forget(); // the pixels must also come back from nothing
        assert_eq!(render(&e, &flat(&m), id).unwrap().data, before);
        let off = with(&m, &[Edit::Bypass(id)]);
        assert_eq!(render(&e, &flat(&off), id).unwrap().data, render(&e, &d, 0).unwrap().data, "bypass");
    }
}

#[test]
fn a_bake_is_a_file_that_needs_nothing_else() {
    let (f, _) = image("bake", [90, 70], 3);
    let e = engine(1 << 30);
    let folder = std::env::temp_dir().join(format!("node-editor-{}-bakes", std::process::id()));
    // Values below black and beyond white must come back too.
    let d = with(&open(&f), &[set(1, 1, Value::Float(-0.2)), set(1, 0, Value::Float(2.0))]);
    let before = render(&e, &d, 2).unwrap().data;
    assert!(before[0].iter().any(|v| *v < 0.0) && before[0].iter().any(|v| *v > 1.0));
    let d = with(&d, &[Edit::Merge { ids: vec![0, 1, 2], bake: true }]);
    let id = d.last_added().unwrap();
    let frozen = d.nodes[&id].unstored().unwrap().clone();
    let (flat, key) = (d.flat().0, Keys::of(&d.flat().0, id));
    e.bake(Arc::new(flat.clone()), id, frozen.clone(), folder.clone());
    let path = match next(&e, LONG) {
        Msg::Baked { path, frozen: same, .. } if same.same(&frozen) => path,
        Msg::Failed { text, .. } => panic!("{text}"),
        _ => panic!("expected the bake"),
    };
    frozen.store(path.clone());
    assert!(d.nodes[&id].unstored().is_none() && d.stale().is_empty() && Keys::of(&flat, id) == key);
    // The image it was made from is gone, and so is everything in memory.
    e.forget();
    let source = f.0.clone();
    drop(f);
    assert!(!source.exists());
    assert_eq!(render(&e, &flat, id).unwrap().data, before);
    // Unpacked, it needs the image again.
    let live = with(&d, &[Edit::Thaw(id)]).flat().0;
    assert!(render(&e, &live, id).is_err());
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn starnet_runs_in_the_queue_and_its_result_stays() {
    use crate::application::engine::starnet::tests::{FLOAT, SLOW, stand_in};
    let (f, img) = image("starnet", [80, 60], 3);
    let e = engine(1 << 30);
    // The offset pushes some values beyond white, which StarNet does not take.
    let d = with(&open(&f), &[set(1, 1, Value::Float(0.2)), Edit::Insert { kind: Kind::StarNet, after: 1 }]);
    assert!(render(&e, &d, 6).unwrap_err().contains("has not run"));
    let (program, dir) = stand_in("starnet2", FLOAT);
    let results = program.with_file_name("results");
    let tool = Tool { program, results };
    e.starnet(Arc::new(d.clone()), 6, tool.clone());
    assert_eq!(e.status().queue, [6]);
    let (path, key) = loop {
        match next(&e, LONG) {
            Msg::Ran { node: 6, path, key, made, .. } => {
                assert!(made.cut > 0 && made.coarse.is_none(), "the test image goes beyond white: {made:?}");
                break (path, key);
            }
            Msg::Failed { text, .. } => panic!("{text}"),
            _ => {}
        }
    };
    assert!(e.status().queue.is_empty() && path.exists());
    let d = with(&d, &[Edit::Result { id: 6, path, key: Some(key) }]);
    assert!(d.stale().is_empty());
    let cut = |c: usize, i: usize| (img.data[c][i] + 0.2).clamp(0.0, 1.0);
    close(&render(&e, &d, 6).unwrap(), cut, 2e-5);
    let stars = with(&d, &[set(6, 1, Value::Choice(1))]);
    close(&render(&e, &stars, 6).unwrap(), |c, i| img.data[c][i] + 0.2 - cut(c, i), 2e-5);
    let half = with(&d, &[Edit::Mix { id: 6, value: 0.5 }]);
    close(&render(&e, &half, 6).unwrap(), |c, i| (img.data[c][i] + 0.2 + cut(c, i)) * 0.5, 2e-5);

    let (slow, slow_dir) = stand_in("starnet2", SLOW);
    e.starnet(Arc::new(d.clone()), 6, Tool { program: slow, ..tool });
    std::thread::sleep(Duration::from_millis(600));
    let start = Instant::now();
    e.cancel();
    let Msg::Cancelled("StarNet") = next(&e, LONG) else { panic!("expected a cancel") };
    assert!(start.elapsed() < Duration::from_secs(5) && e.status().queue.is_empty());
    drop((dir, slow_dir));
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
        let report = |n, _, ms: Option<Cooked>| times.lock().unwrap().extend(ms.filter(|_| n == id).map(|m| m.ms));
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
            crate::application::metrics::percentile(&v, 0.5)
        );
    }
}

/// `cargo test --release -- --ignored --nocapture graph_cost`
#[test]
#[ignore = "measurement, not a check"]
fn graph_cost() {
    crate::application::win::full_speed();
    let f = File(std::env::temp_dir().join(format!("node-editor-{}-graphs.tif", std::process::id())));
    image_io::write_sample(&f.0, 6000, 4000).unwrap();
    let ms = |t: Instant| t.elapsed().as_secs_f32() * 1e3;
    let only = std::env::var("NODES").ok().map(|n| n.parse().unwrap());
    for count in [12, 50, 200].into_iter().filter(|c| only.is_none_or(|o: usize| o == *c)) {
        let e = engine(4 << 30);
        let mut d = with(&Doc::long(count), &[set(0, 0, Value::Path(f.0.clone()))]);
        let last = d.viewed.unwrap();
        // Until the first picture, or until the full one.
        let ask = |d: &Doc, fresh: bool, all: bool| -> f32 {
            let t = Instant::now();
            e.view(Arc::new(d.clone()), last, None, None, None, fresh);
            let id = e.mail.latest.load(SeqCst);
            loop {
                match next(&e, LONG) {
                    Msg::Image { id: i, img, part, .. } if i == id => {
                        if !all || img.reduced == 0 && part.is_none() {
                            return ms(t);
                        }
                    }
                    Msg::Failed { text, .. } => panic!("{text}"),
                    _ => {}
                }
            }
        };
        e.view(Arc::new(d.clone()), 0, None, None, None, true);
        while !matches!(next(&e, LONG), Msg::Image { .. }) {}
        println!("{count} nodes: first cook {:.0} ms", ask(&d, true, true));
        let last_exposure = (count as u32 - 2) / 10 * 10 + 1;
        for (place, at) in [("second", 1), ("middle", count as u32 / 20 * 10 + 7), ("last exposure", last_exposure)] {
            for (view, look) in [("whole", None), ("1:1", Some(Look { part: [0.4, 0.4, 0.63, 0.62], zoom: 1.0 }))] {
                *e.mail.look.lock().unwrap() = look;
                // A drag: every move right after the picture of the one before, then a rest.
                let mut moves: Vec<f32> = vec![];
                for i in 0..10 {
                    let v = (0.03 + 0.01 * i as f32) * if look.is_some() { -1.0 } else { 1.0 };
                    d = with(&d, &[set(at, 0, Value::Float(v))]);
                    moves.push(ask(&d, false, false));
                }
                d = with(&d, &[set(at, 0, Value::Float(if look.is_some() { -0.5 } else { 0.5 }))]);
                let full = ask(&d, false, true);
                let mid = crate::application::metrics::percentile(&moves[1..], 0.5);
                println!("  {place:<14} {view:<6} first move {:6.1}  drag {mid:6.1}  full {full:7.1} ms", moves[0]);
            }
        }
        println!("  cache {:.2} GB", e.memory().0 as f32 / 1e9);
    }
}

/// A graph of a file and one node of this kind, with parameters by name.
fn only(f: &File, kind: Kind, params: &[(&str, Value)]) -> (Doc, NodeId) {
    let mut d = Doc::default();
    let read = d.add(Kind::Read, Default::default());
    d.node_mut(read).unwrap().params[0] = Value::Path(f.0.clone());
    let id = d.add(kind, Default::default());
    let n = d.node_mut(id).unwrap();
    n.inputs[0] = Some(read);
    for (name, v) in params {
        let i = (0..n.params.len()).find(|i| n.param(*i).name == *name).unwrap_or_else(|| panic!("no {name}"));
        n.params[i] = v.clone();
    }
    (d, id)
}

/// An image made from a formula of the channel and place.
fn painted(name: &str, size: [u32; 2], channels: usize, v: impl Fn(usize, u32, u32) -> f32) -> (File, Planes) {
    let (f, mut img) = image(name, size, channels);
    for (c, plane) in img.data.iter_mut().enumerate() {
        plane.iter_mut().enumerate().for_each(|(i, p)| *p = v(c, i as u32 % size[0], i as u32 / size[0]));
    }
    image_io::write(&f.0, &img, "32F", &|_| Ok(())).unwrap();
    (f, img)
}

/// A soft, colorful picture without sharp ends, and some noise.
fn picture(name: &str, size: [u32; 2]) -> (File, Planes) {
    painted(name, size, 3, |c, x, y| {
        let wave = ((x as f32 * 0.07 + c as f32).sin() + (y as f32 * 0.05).cos()) * 0.2 + 0.45;
        wave + ((x * 7919 + y * 104_729 + c as u32 * 31) % 1009) as f32 / 1009.0 * 0.02
    })
}

const F: fn(f32) -> Value = Value::Float;
const C: fn(usize) -> Value = Value::Choice;

#[test]
fn color_nodes_match_their_formulas() {
    let (f, img) = picture("color", [97, 61]);
    let e = engine(1 << 30);
    let lum = |v: [f32; 3]| 0.2126 * v[0] + 0.7152 * v[1] + 0.0722 * v[2];
    let check = |kind, params: &[(&str, Value)], want: &dyn Fn([f32; 3]) -> [f32; 3]| {
        let (d, id) = only(&f, kind, params);
        let got = render(&e, &d, id).unwrap();
        close(&got, |c, i| want([0, 1, 2].map(|k| img.data[k][i]))[c], 3e-5);
    };
    check(Kind::Levels, &[("black", F(0.1)), ("white", F(0.9)), ("gamma", F(2.0)), ("out_white", F(0.5))], &|v| {
        v.map(|v| {
            let x = (v - 0.1) / 0.8;
            x.signum() * x.abs().sqrt() * 0.5
        })
    });
    // All channels first, then each by itself.
    check(Kind::Levels, &[("white", F(0.5)), ("red_out_white", F(0.5)), ("blue_gamma", F(0.5))], &|v| {
        let [r, g, b] = v.map(|v| v * 2.0);
        [r * 0.5, g, b.signum() * b * b]
    });
    check(Kind::Invert, &[], &|v| v.map(|v| 1.0 - v));
    check(Kind::Saturation, &[("saturation", F(1.7))], &|v| v.map(|x| lum(v) + (x - lum(v)) * 1.7));
    check(Kind::BlackWhite, &[("red", F(1.0)), ("green", F(0.0)), ("blue", F(0.0))], &|v| [v[0]; 3]);
    check(Kind::Mixer, &[("red_r", F(0.0)), ("red_b", F(1.0)), ("blue_b", F(0.0)), ("blue_r", F(1.0))], &|v| {
        [v[2], v[1], v[0]]
    });
    check(Kind::Scnr, &[("brightness", C(1))], &|v| [v[0], v[1].min((v[0] + v[2]) / 2.0), v[2]]);
    check(Kind::ColorBalance, &[("lift_r", F(0.1)), ("gain_g", F(1.5)), ("gamma_b", F(2.0))], &|v| {
        [v[0] + 0.1 * (1.0 - v[0]), v[1] * 1.5, v[2].sqrt()]
    });
    check(Kind::Threshold, &[("bits", F(4.0))], &|v| v.map(|v| (v * 15.0 + 0.5).floor() / 15.0));
    check(Kind::Threshold, &[("threshold", F(0.3))], &|v| v.map(|v| if v >= 0.3 { 1.0 } else { 0.0 }));
    for (i, top) in [(0, 255.0f32), (1, 65535.0)] {
        check(Kind::BitDepth, &[("depth", C(i))], &|v| v.map(|v| (v * top + 0.5).floor() / top));
    }
    check(Kind::BitDepth, &[("depth", C(2))], &|v| v);
    check(Kind::Swizzle, &[("red", C(2)), ("green", C(3)), ("blue", C(5))], &|v| [v[2], lum(v), 1.0]);
    check(Kind::Extract, &[("blue", C(1))], &|v| [v[0], 0.0, v[2]]);
    // A turn by a third moves the channels on; the brightness stays.
    let (d, id) = only(&f, Kind::Hsl, &[("hue", F(120.0))]);
    let got = render(&e, &d, id).unwrap();
    for i in 0..img.data[0].len() {
        let (a, b) = ([0, 1, 2].map(|c| img.data[c][i]), [0, 1, 2].map(|c| got.data[c][i]));
        assert!((lum(a) - lum(b)).abs() < 1e-5);
        assert!(((b[1] - b[0]) - (a[0] - a[2])).abs() < 1e-5 && ((b[2] - b[1]) - (a[1] - a[0])).abs() < 1e-5);
    }
    // White balance keeps the brightness of grey.
    let (d, id) = only(&f, Kind::WhiteBalance, &[("temperature", F(40.0)), ("tint", F(-20.0))]);
    let got = render(&e, &d, id).unwrap();
    let gains = [0, 1, 2].map(|c| got.data[c][0] / img.data[c][0]);
    assert!((lum(gains) - 1.0).abs() < 1e-5 && gains[0] > gains[1] && gains[1] > gains[2], "{gains:?}");
}

#[test]
fn neutral_new_nodes_change_no_bit() {
    let (f, img) = image("neutral-new", [90, 70], 3);
    let (g, grey) = image("neutral-grey", [90, 70], 1);
    let e = engine(1 << 30);
    for (kind, params) in [
        (Kind::Levels, vec![]),
        (Kind::WhiteBalance, vec![]),
        (Kind::Saturation, vec![]),
        (Kind::Hsl, vec![]),
        (Kind::HueCurves, vec![]),
        (Kind::ColorBalance, vec![]),
        (Kind::Mixer, vec![]),
        (Kind::Vignette, vec![("amount", F(0.0))]),
        (Kind::Crop, vec![]),
        (Kind::Rotate, vec![]),
        (Kind::Resample, vec![("scale", F(1.0))]),
        (Kind::BoxBlur, vec![("radius", F(0.0))]),
        (Kind::Minimum, vec![("radius", F(0.0))]),
        (Kind::Unsharp, vec![("amount", F(0.0))]),
        (Kind::Wavelets, vec![("2px", F(1.0)), ("4px", F(1.0))]),
        (Kind::Denoise, vec![("luminance", F(0.0)), ("color", F(0.0))]),
        (Kind::ShadowsHighlights, vec![("shadows", F(0.0)), ("highlights", F(0.0))]),
    ] {
        let (d, id) = only(&f, kind, &params);
        assert!(render(&e, &d, id).unwrap().data == img.data, "{}", kind.name());
    }
    // Color nodes leave a mono image alone.
    for kind in [Kind::BlackWhite, Kind::Hsl, Kind::Scnr, Kind::Neutralize] {
        let (d, id) = only(&g, kind, &[]);
        assert!(render(&e, &d, id).unwrap().data == grey.data, "{}", kind.name());
    }
    // And with the mix at 0, nothing changes anything.
    for k in
        KINDS.into_iter().filter(|k| k.has_strip() && !matches!(k, Kind::LumInsert | Kind::StarNet | Kind::Relight))
    {
        let (mut d, id) = only(&f, k, &[]);
        d.node_mut(id).unwrap().mix = 0.0;
        assert!(render(&e, &d, id).unwrap().data == img.data, "{}", k.name());
    }
}

#[test]
fn small_filters_match_a_direct_search() {
    let (f, img) = image("small", [53, 41], 3);
    let e = engine(1 << 30);
    let near = |c: usize, i: usize, r: i32| -> Vec<f32> {
        let (x, y) = (i as i32 % 53, i as i32 / 53);
        let at = |x: i32, y: i32| img.data[c][(y.clamp(0, 40) * 53 + x.clamp(0, 52)) as usize];
        (-r..=r).flat_map(|dy| (-r..=r).map(move |dx| at(x + dx, y + dy))).collect()
    };
    for r in [1, 2, 3] {
        let (d, id) = only(&f, Kind::Median, &[("radius", F(r as f32))]);
        close(&render(&e, &d, id).unwrap(), |c, i| median(&mut near(c, i, r)), 0.0);
    }
    let (d, id) = only(&f, Kind::BoxBlur, &[("radius", F(2.0))]);
    close(&render(&e, &d, id).unwrap(), |c, i| near(c, i, 2).iter().sum::<f32>() / 25.0, 1e-5);
    for (kind, best) in [(Kind::Minimum, f32::min as fn(f32, f32) -> f32), (Kind::Maximum, f32::max)] {
        let (d, id) = only(&f, kind, &[("radius", F(1.0))]);
        close(&render(&e, &d, id).unwrap(), |c, i| near(c, i, 1).into_iter().reduce(best).unwrap(), 0.0);
    }
    let (d, id) = only(&f, Kind::Unsharp, &[("radius", F(2.0)), ("amount", F(1.5))]);
    let (b, blur) = only(&f, Kind::Blur, &[("radius", F(2.0))]);
    let blurred = render(&e, &b, blur).unwrap();
    let want = |c: usize, i: usize| img.data[c][i] + (img.data[c][i] - blurred.data[c][i]) * 1.5;
    close(&render(&e, &d, id).unwrap(), want, 1e-5);
}

#[test]
fn geometry_moves_whole_pixels_exactly() {
    let (f, img) = image("geometry", [60, 40], 3);
    let e = engine(1 << 30);
    let at = |c: usize, x: usize, y: usize| img.data[c][y * 60 + x];
    let (d, id) = only(&f, Kind::Crop, &[("left", F(0.25)), ("right", F(0.75)), ("top", F(0.5))]);
    let got = render(&e, &d, id).unwrap();
    assert_eq!(got.size, [30, 20]);
    close(&got, |c, i| at(c, 15 + i % 30, 20 + i / 30), 0.0);
    for (turn, flip) in (0..4).flat_map(|t| (0..3).map(move |f| (t, f))) {
        let (d, id) = only(&f, Kind::Rotate, &[("turn", C(turn)), ("flip", C(flip))]);
        let got = render(&e, &d, id).unwrap();
        let w = if turn % 2 == 0 { 60 } else { 40 };
        assert_eq!(got.size[0] as usize, w);
        let want = |c: usize, i: usize| {
            let (x, y) = (i % w, i / w);
            // Clockwise: the left column ends up on top.
            let (x, y) = [(x, y), (y, 39 - x.min(39)), (59 - x.min(59), 39 - y.min(39)), (59 - y.min(59), x)][turn];
            at(c, if flip == 1 { 59 - x } else { x }, if flip == 2 { 39 - y } else { y })
        };
        close(&got, want, 0.0);
    }
    // Half the size is the mean of nearby pixels, so a smooth image keeps its values.
    let (s, _) = painted("smooth", [200, 120], 3, |c, x, y| 0.2 + 0.002 * x as f32 + 0.001 * y as f32 + 0.1 * c as f32);
    for sampling in 0..3 {
        for scale in [0.5, 1.7] {
            let (d, id) = only(&s, Kind::Resample, &[("scale", F(scale)), ("sampling", C(sampling))]);
            let got = render(&e, &d, id).unwrap();
            let [w, h] = got.size;
            for i in (0..w * h).filter(|i| (9..w - 9).contains(&(i % w)) && (9..h - 9).contains(&(i / w))) {
                let place = |v: u32| (v as f32 + 0.5) / scale - 0.5;
                let want = 0.2 + 0.002 * place(i % w) + 0.001 * place(i / w);
                let v = got.data[0][i as usize];
                assert!((v - want).abs() < 2e-3, "sampling {sampling}, scale {scale}: {v}, want {want}");
            }
        }
    }
    // Turning by an angle and back gives the middle again.
    let (d, id) = only(&s, Kind::Rotate, &[("angle", F(20.0))]);
    let got = render(&e, &d, id).unwrap();
    let mid = (got.size[1] / 2 * got.size[0] + got.size[0] / 2) as usize;
    assert!((got.data[0][mid] - 0.46).abs() < 3e-3 && got.data[0][0] == 0.0);
}

#[test]
fn channels_come_apart_and_together() {
    let (f, img) = image("apart", [50, 30], 3);
    let e = engine(1 << 30);
    let (mut d, r) = only(&f, Kind::Extract, &[]);
    let mut ids = vec![r];
    for c in 1..3 {
        let id = d.add(Kind::Extract, Default::default());
        let n = d.node_mut(id).unwrap();
        n.inputs[0] = Some(0);
        n.params = (0..3).map(|i| C((i == c) as usize)).collect();
        ids.push(id);
    }
    let lum = |v: [f32; 3]| 0.2126 * v[0] + 0.7152 * v[1] + 0.0722 * v[2];
    for (mode, want) in
        [(1, &|v: [f32; 3]| (v[0] + v[1] + v[2]) / 3.0), (2, &|v| v[0]), (3, &|v| v[0].max(v[1]).max(v[2])), (0, &lum)]
            as [(usize, &dyn Fn([f32; 3]) -> f32); 4]
    {
        let id = d.add(Kind::ToLuminance, Default::default());
        let n = d.node_mut(id).unwrap();
        (n.inputs[0], n.params) = (Some(0), vec![C(mode), F(1.0), F(0.0), F(0.0)]);
        let got = render(&e, &d, id).unwrap();
        assert_eq!(got.data.len(), 1);
        close(&got, |_, i| want([0, 1, 2].map(|c| img.data[c][i])), 1e-6);
        ids.truncate(3);
        ids.push(id);
    }
    let all = d.add(Kind::Combine, Default::default());
    d.node_mut(all).unwrap().inputs = vec![Some(ids[0]), Some(ids[1]), None];
    assert!(render(&e, &d, all).unwrap_err().contains("blue"));
    d.node_mut(all).unwrap().inputs[2] = Some(ids[2]);
    assert!(render(&e, &d, all).unwrap().data == img.data);
    assert_eq!(render(&e, &d, ids[2]).unwrap().data, [img.data[2].clone()]);
    // An image with its own brightness put in again is the same.
    let l = d.add(Kind::LumInsert, Default::default());
    for mode in 0..2 {
        let n = d.node_mut(l).unwrap();
        (n.inputs, n.params[0]) = (vec![Some(0), None, Some(ids[3])], C(mode));
        close(&render(&e, &d, l).unwrap(), |c, i| img.data[c][i], 2e-5);
    }
}

#[test]
fn noise_goes_and_detail_stays() {
    // Nearly a bell curve, from twelve random numbers.
    let mut seed = 1u64;
    let mut random = || {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (seed >> 40) as f32 / (1u64 << 24) as f32
    };
    let noise: Vec<f32> = (0..256 * 256 * 3).map(|_| ((0..12).map(|_| random()).sum::<f32>() - 6.0) * 0.02).collect();
    let clean =
        |c: usize, x: u32, y: u32| 0.3 + 0.1 * (x as f32 * 0.02 + c as f32).sin() + if y > 128 { 0.3 } else { 0.0 };
    let (f, _) = painted("noisy", [256, 256], 3, |c, x, y| clean(c, x, y) + noise[((y * 256 + x) as usize) * 3 + c]);
    let e = engine(1 << 30);
    let (d, id) = only(&f, Kind::Denoise, &[("luminance", F(3.0)), ("color", F(3.0))]);
    let error = |p: &Planes| {
        let off = |(i, v): (usize, &f32)| (v - clean(0, i as u32 % 256, i as u32 / 256)).powi(2);
        (p.data[0].iter().enumerate().map(off).sum::<f32>() / p.data[0].len() as f32).sqrt()
    };
    let (before, after) = (error(&render(&e, &d, 0).unwrap()), error(&render(&e, &d, id).unwrap()));
    assert!((before - 0.02).abs() < 1e-3 && after < before * 0.45, "from {before} to {after}");
    let mut k = Cooker::new(&e.shared, Stop { cook: &|| false, load: &|_| false }, &|_, _, _| ());
    let m = k.measure(&d, 0, id, true).unwrap();
    assert!(m.noise.iter().all(|n| (n - 0.02).abs() < 2e-3), "{:?}", m.noise);
    // Even grain is in the layers as the numbers for it say. The coarser ones have the waves of the image.
    for (l, left) in kernels::LAYER_NOISE.iter().enumerate().take(3) {
        let want = 0.02 * left / 3f32.sqrt();
        assert!((m.layers[l][0] / want - 1.0).abs() < 0.25, "layer {l}: {} not {want}", m.layers[l][0]);
    }
}

#[test]
fn blotches_go_too_and_stars_stay() {
    // Noise as in a stacked image: fine grain, and stronger blotches some pixels wide.
    let mut seed = 7u64;
    let mut random = |_: usize| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (seed >> 40) as f32 / (1u64 << 24) as f32 - 0.5
    };
    let (w, h) = (700usize, 600usize);
    let grain: Vec<f32> = (0..w * h).map(&mut random).collect();
    let dots: Vec<f32> = (0..w * h).map(&mut random).collect();
    let near = |v: &[f32], i: usize, step: usize| {
        (0..9).map(|k| v[(i + k * step).saturating_sub(4 * step).min(v.len() - 1)]).sum::<f32>() / 9.0
    };
    let row: Vec<f32> = (0..w * h).map(|i| near(&dots, i, 1)).collect();
    let blotch: Vec<f32> = (0..w * h).map(|i| near(&row, i, w)).collect();
    let star = |x: u32, y: u32| 0.5 * (-((x as f32 - 350.0).powi(2) + (y as f32 - 300.0).powi(2)) / 18.0).exp();
    let (f, _) = painted("blotches", [w as u32, h as u32], 3, |_, x, y| {
        let i = y as usize * w + x as usize;
        0.2 + 0.01 * grain[i] + 0.2 * blotch[i] + star(x, y)
    });
    let e = engine(1 << 30);
    let left = |measure: usize, limit: f32| {
        let params = [("luminance", F(limit)), ("color", F(limit)), ("scales", F(6.0)), ("measure", C(measure))];
        let (d, id) = only(&f, Kind::Denoise, &params);
        let got = render(&e, &d, id).unwrap();
        let sky = got.data[0].iter().enumerate().filter(|(i, _)| i / w > 20 && i / w < 220);
        let (n, sum) = sky.fold((0, 0.0), |(n, s), (_, v)| (n + 1, s + (v - 0.2).powi(2)));
        ((sum / n as f32).sqrt(), got.data[0][300 * w + 350])
    };
    let (none, peak) = left(0, 0.0);
    let (finest, _) = left(1, 7.0);
    let (each, kept) = left(0, 3.0);
    println!("{none} finest {finest} each {each}, peak {peak} to {kept}");
    assert!(each < none * 0.35 && each < finest * 0.6, "{none} finest {finest} each {each}");
    assert!((kept - peak).abs() < 0.03, "{peak} became {kept}");
}

#[test]
fn deconvolution_undoes_a_blur() {
    let star = |x: u32, y: u32, s: f32| {
        let d = |a: u32, b: f32| (a as f32 - b).powi(2);
        0.1 + 0.6 / (s * s) * (-(d(x, 40.0) + d(y, 32.0)) / (2.0 * s * s)).exp()
    };
    // A blur of 2 on a star of 1 makes one of the root of 5.
    let wide = 5f32.sqrt();
    let (f, img) = painted("psf", [80, 64], 1, |_, x, y| star(x, y, wide));
    let e = engine(1 << 30);
    let params = [("fwhm", F(2.0 * 2.3548)), ("iterations", F(40.0)), ("protect", F(0.0))];
    let (d, id) = only(&f, Kind::Deconvolve, &params);
    let got = render(&e, &d, id).unwrap();
    let peak = |p: &Planes| p.data[0][32 * 80 + 40] - 0.1;
    assert!(peak(&got) > peak(&img) * 2.2, "{} from {}", peak(&got), peak(&img));
    let sum = |p: &Planes| p.data[0].iter().sum::<f32>();
    assert!((sum(&got) / sum(&img) - 1.0).abs() < 2e-3, "the light stays the same");
}

#[test]
fn a_gradient_comes_off() {
    let (f, _) = painted("gradient", [300, 200], 3, |c, x, y| {
        let object = 0.4 * (-((x as f32 - 180.0).powi(2) + (y as f32 - 90.0).powi(2)) / 800.0).exp();
        0.1 + 0.0004 * x as f32 + 0.02 * c as f32 + object + ((x * 31 + y * 17) % 13) as f32 * 1e-4
    });
    let e = engine(1 << 30);
    for (model, correction) in [(0, 0), (1, 0), (0, 1)] {
        let params = [("model", C(model)), ("degree", F(1.0)), ("correction", C(correction))];
        let (d, id) = only(&f, Kind::Background, &params);
        let got = render(&e, &d, id).unwrap();
        for p in &got.data {
            let (l, r) = (p[100 * 300 + 5], p[100 * 300 + 294]);
            assert!((l - r).abs() < 0.012, "model {model}: {l} and {r}");
            assert!(p[90 * 300 + 180] > l + 0.3, "the object stays");
        }
        assert!(e.fit(Keys::of(&d, id)).unwrap().contains("samples used"));
    }
    let (d, id) = only(&f, Kind::Neutralize, &[]);
    let got = render(&e, &d, id).unwrap();
    let mids: Vec<f32> = got.data.into_iter().map(|mut p| median(&mut p)).collect();
    assert!((mids[0] - mids[2]).abs() < 1e-3, "{mids:?}");
}

#[test]
fn masks_have_their_shape() {
    let (f, _) = painted("shape", [200, 100], 3, |c, x, _| if (c == 0) == (x < 100) { 0.8 } else { 0.1 });
    let e = engine(1 << 30);
    let at = |kind, params: &[(&str, Value)], places: &[(usize, usize, f32)]| {
        let (d, id) = only(&f, kind, params);
        let got = render(&e, &d, id).unwrap();
        assert_eq!(got.data.len(), 1);
        for (x, y, want) in places {
            let v = got.data[0][y * 200 + x];
            assert!((v - want).abs() < 0.02, "{} at {x}, {y}: {v}, want {want}", kind.name());
        }
    };
    at(Kind::LinearGradient, &[], &[(10, 5, 0.0), (190, 50, 0.5), (100, 95, 1.0)]);
    at(Kind::RadialGradient, &[], &[(100, 50, 1.0), (100, 1, 0.0), (5, 50, 0.0)]);
    // Its long side goes from the upper left to the lower right.
    let turned = [("width", F(0.9)), ("height", F(0.2)), ("softness", F(0.1)), ("angle", F(45.0))];
    at(Kind::RadialGradient, &turned, &[(125, 75, 1.0), (75, 25, 1.0), (125, 25, 0.0), (75, 75, 0.0), (140, 50, 0.0)]);
    at(Kind::ColorRange, &[], &[(20, 50, 1.0), (180, 50, 0.0)]);
    at(Kind::ColorRange, &[("invert", C(1))], &[(20, 50, 0.0), (180, 50, 1.0)]);
}

#[test]
fn a_turned_oval_keeps_its_shape() {
    let (f, _) = image("turned", [200, 120], 3);
    let e = engine(1 << 30);
    let oval = |w, h, angle| {
        let params = [("width", F(w)), ("height", F(h)), ("x", F(0.4)), ("angle", F(angle))];
        let (d, id) = only(&f, Kind::RadialGradient, &params);
        render(&e, &d, id).unwrap()
    };
    let same = |a: Planes, b: Planes| close(&a, |c, i| b.data[c][i], 1e-4);
    same(oval(0.8, 0.3, 90.0), oval(0.3, 0.8, 0.0));
    same(oval(0.8, 0.3, 180.0), oval(0.8, 0.3, 0.0));
    same(oval(0.5, 0.5, 33.0), oval(0.5, 0.5, 0.0)); // a circle
}

#[test]
fn the_channels_are_as_foretold() {
    let e = engine(1 << 30);
    for channels in [1, 3] {
        let (f, _) = image(&format!("foretold{channels}"), [64, 48], channels);
        let file = |_: &Path| Some(image_io::info(&f.0).unwrap().channels);
        let skip =
            |k: &Kind| k.reads() || matches!(k, Kind::StarNet | Kind::Write | Kind::Input | Kind::Output | Kind::Group);
        for kind in KINDS.into_iter().filter(|k| !skip(k) && k.spec().output.is_some_and(|o| o != Ty::Points)) {
            let (mut d, id) = only(&f, kind, &[]);
            let sockets = d.nodes[&id].sockets();
            let stars = (sockets.first() == Some(&Ty::Points)).then(|| d.add(Kind::Stars, Default::default()));
            let grey = d.add(Kind::Extract, Default::default());
            d.node_mut(grey).unwrap().inputs[0] = Some(0);
            if let Some(s) = stars {
                d.node_mut(s).unwrap().inputs[0] = Some(0);
            }
            for (k, ty) in sockets.iter().enumerate() {
                let from = match ty {
                    Ty::Points => stars,
                    Ty::Image if kind != Kind::Combine => Some(0),
                    _ => Some(grey),
                };
                d.node_mut(id).unwrap().inputs[k] = from;
            }
            let got = render(&e, &d, id).unwrap_or_else(|e| panic!("{}: {e}", kind.name()));
            let want = crate::application::graph::doc::Channels::new(&file).of(&d, id);
            assert_eq!(Some(got.data.len() as u32), want, "{} of {channels}", kind.name());
        }
    }
}

/// Every node, cooked in strips, in part and with other nodes around it, gives the same bits.
#[test]
fn parts_of_every_node_are_the_same_as_in_the_whole() {
    let (f, _) = picture("new-parts", [403, 301]);
    let e = engine(1 << 30);
    // Those that need one image and nothing else.
    let alone = |k: &Kind| {
        let s = k.spec();
        let more = matches!(k, Kind::StarNet | Kind::Write | Kind::Combine | Kind::LumInsert | Kind::Relight);
        s.inputs.first() == Some(&Ty::Image) && s.output != Some(Ty::Points) && !more
    };
    for kind in KINDS.into_iter().filter(alone) {
        let s = kind.spec();
        let mut params: Vec<(&str, Value)> = match kind {
            Kind::HueCurves => vec![("saturation", Value::Curve(vec![[0.0, 0.5], [0.4, 0.9], [1.0, 0.5]]))],
            Kind::Rotate => vec![("angle", F(11.0)), ("flip", C(1))],
            Kind::Crop => vec![("left", F(0.2)), ("bottom", F(0.9))],
            Kind::Deconvolve => vec![("iterations", F(4.0))],
            _ => vec![],
        };
        // Move the first slider off its place, so that no node stays neutral.
        if let Some(p) = s.params.first()
            && let crate::application::graph::doc::ParamKind::Float { max, default, .. } = p.kind
            && !params.iter().any(|q| q.0 == p.name)
            && !matches!(kind, Kind::Median | Kind::Deconvolve | Kind::Rotate)
        {
            params.push((p.name, F(default + (max - default) * 0.1)));
        }
        let (mut d, id) = only(&f, kind, &params);
        let last = d.add(Kind::Exposure, Default::default());
        let n = d.node_mut(last).unwrap();
        (n.inputs[0], n.params[0]) = (Some(id), F(0.3));
        let whole = render(&e, &d, last).unwrap();
        let want = bits(&whole);
        assert!(bits(&render_with(&e, &d, last, 1e5).unwrap()) == want, "{} in strips", s.name);
        let [w, h] = whole.size;
        for area in [Area { at: [130, 90], to: [200, 160] }, Area { at: [w - 40, h - 30], to: [w, h] }] {
            let mut k = Cooker::new(&e.shared, Stop { cook: &|| false, load: &|_| false }, &|_, _, _| ());
            k.timed = false;
            e.shared.cache.lock().unwrap().map.clear();
            k.count(&d, &[last]);
            let img = k.cook_part(&d, last, area).unwrap();
            assert!(img.has(area), "{}", s.name);
            let got = k.read_back(last, &img).unwrap();
            same_part(&got, &img, &want, area);
        }
        // A smaller copy looks like the whole.
        let mut k = Cooker::new(&e.shared, Stop { cook: &|| false, load: &|_| false }, &|_, _, _| ());
        (k.level, k.timed) = (1, false);
        let img = k.cook(&d, last).unwrap();
        assert_eq!(img.size, [w / 2, h / 2], "{}", s.name);
        let small = k.read_back(last, &img).unwrap();
        let mean = |p: &Planes| p.data[0].iter().sum::<f32>() / p.data[0].len() as f32;
        assert!((mean(&small) - mean(&whole)).abs() < 0.02, "{}: {} and {}", s.name, mean(&small), mean(&whole));
    }
}

#[test]
fn the_properties_get_a_histogram_and_a_picture() {
    let (f, img) = painted("plot", [300, 200], 3, |c, x, _| if x < 75 { -0.5 } else { 0.1 * (c + 1) as f32 });
    let e = engine(1 << 30);
    let (d, id) = only(&f, Kind::Crop, &[("bottom", F(0.5))]);
    let d = Arc::new(d);
    // An image asked for at the same time must not lose it.
    e.plot(d.clone(), id, 7);
    e.view(d.clone(), id, None, None, None, true);
    let plot = loop {
        if let Msg::Plot { key: 7, plot } = next(&e, LONG) {
            break plot;
        }
    };
    assert_eq!((plot.size, plot.picture.resolution()), ([300, 100], [300, 100]));
    for (c, tones) in plot.tones.iter().enumerate() {
        let columns = tones.columns(&|v| v, 1.0, 64);
        let full = (img.data[c][200] * 64.0) as usize;
        let [here, all] = [columns[full], columns.iter().sum()];
        assert!(
            [here, all].iter().all(|n| (n - 225.0 * 100.0).abs() < 1.0),
            "values below 0 are left out: {here} {all}"
        );
    }
}

#[test]
fn the_result_in_the_properties_is_what_the_node_makes() {
    let (f, _) = image("result", [400, 300], 3);
    let e = engine(1 << 30);
    // The properties work out the result of a node from this. It must be what the node really makes.
    let (n, levels) = only(
        &f,
        Kind::Levels,
        &[("black", F(0.1)), ("gamma", F(1.7)), ("red_white", F(0.8)), ("blue_out_white", F(0.9))],
    );
    let read = n.nodes[&levels].inputs[0].unwrap();
    let mut k = Cooker::new(&e.shared, Stop { cook: &|| false, load: &|_| false }, &|_, _, _| ());
    let plot = k.plot(&n, read).unwrap();
    let made = render(&e, &n, levels).unwrap();
    for (c, (white, high)) in [(0.8, 1.0), (1.0, 1.0), (1.0, 0.9)].into_iter().enumerate() {
        let curve = |v: f32| {
            let v = (v - 0.1) / 0.9;
            v.signum() * v.abs().powf(1.0 / 1.7) / white * high
        };
        let guess = plot.tones[c].columns(&curve, 1.0, 64);
        let mut real = [0.0f32; 64];
        for v in made.data[c].iter().filter(|v| (0.0..1.0).contains(*v)) {
            real[(v * 64.0) as usize] += 1.0;
        }
        // One value per column of the image: a step of the histogram may fall on the other side of an edge.
        let off = |i: usize| (guess[..i].iter().sum::<f32>() - real[..i].iter().sum::<f32>()).abs();
        assert!((1..64).all(|i| off(i) <= 200.0), "channel {c}: {guess:?} {real:?}");
        let mut all = made.data[c].clone();
        let middle = crate::application::math::median(&mut all);
        assert!((plot.tones[c].middle(&curve).unwrap() - middle).abs() < 0.01, "{middle}");
    }
}

#[test]
fn the_histogram_of_a_stretch_that_keeps_colors_is_what_it_makes() {
    use crate::application::ui::plots::Live;
    use crate::nodes::stretch::{asinh::asinh, ghs::Ghs};
    let (f, _) = image("live", [400, 300], 3);
    let e = engine(1 << 30);
    let ghs = Ghs::new(2.0, 1.0, 0.3, 0.0, 1.0);
    let bent = |v: f32| ghs.at(v as f64) as f32;
    let arc = |v: f32| asinh(3.0, ((v - 0.05) / 0.95) as f64) as f32;
    let of = [("stretch", F(2.0)), ("focus", F(1.0)), ("symmetry", F(0.3)), ("color", Value::Choice(1))];
    let mtf = Mtf { shadows: 0.05, midtones: 0.2, highlights: 1.0 };
    let (whole, each) = (|v: [f32; 3]| mtf.color(v), |_: usize, v: f32| mtf.at(v as f64) as f32);
    for (kind, set, live) in [
        (Kind::Mtf, &[("shadows", F(0.05)), ("midtones", F(0.2))][..], Live::Color(&whole, &each)),
        (Kind::Ghs, &of[..], Live::Ratio(&bent, 0.0)),
        (Kind::Asinh, &[("stretch", F(3.0)), ("black", F(0.05))][..], Live::Ratio(&arc, 0.05)),
    ] {
        for mix in [1.0, 0.4] {
            let (d, id) = only(&f, kind, set);
            let d = with(&d, &[Edit::Mix { id, value: mix }]);
            let mut k = Cooker::new(&e.shared, Stop { cook: &|| false, load: &|_| false }, &|_, _, _| ());
            let plot = k.plot(&d, d.nodes[&id].inputs[0].unwrap()).unwrap();
            let (columns, middles) = live.columns(&plot.tones, &plot.some, mix, 1.0, 32);
            let made = render(&e, &d, id).unwrap();
            for (c, all) in made.data.iter().enumerate() {
                let sum = columns[c].iter().sum::<f32>();
                let inside = all.iter().filter(|v| (0.0..1.0).contains(*v)).count() as f32 / all.len() as f32;
                assert!((sum / plot.some.len() as f32 - inside).abs() < 0.03, "{} channel {c}", kind.name());
                for i in 1..32 {
                    let guess = columns[c][..i].iter().sum::<f32>() / plot.some.len() as f32;
                    let edge = i as f32 / 32.0;
                    let real = all.iter().filter(|v| (0.0..edge).contains(*v)).count() as f32 / all.len() as f32;
                    assert!((guess - real).abs() < 0.03, "{} channel {c} at {edge}: {guess}, {real}", kind.name());
                }
                let middle = crate::application::math::median(&mut all.clone());
                assert!((middles[c].unwrap() - middle).abs() < 0.03, "{} channel {c}: {middle}", kind.name());
            }
        }
    }
}

#[test]
fn a_star_above_1_leaves_the_histogram_of_the_rest() {
    let bins = |star: f32| {
        let (f, _) =
            painted(
                &format!("scope-{star}"),
                [64, 48],
                3,
                move |_, x, y| {
                    if x < 2 && y < 2 { star } else { x as f32 / 80.0 }
                },
            );
        let e = engine(1 << 30);
        e.view(Arc::new(open(&f)), 1, None, None, None, true);
        let Msg::Image { summary: Some(s), .. } = next(&e, LONG) else { panic!("expected an image") };
        s.histogram.bins
    };
    let plain = bins(1.0);
    assert_eq!(plain[255], 12);
    assert_eq!(bins(2.8), plain);
}

#[test]
fn the_scope_follows_a_drag() {
    let (f, _) = image("scope", [3000, 2000], 3);
    let e = engine(1 << 30);
    let d = open(&f);
    let share = |h: &[u32]| h[..128].iter().sum::<u32>() as f32 / h.iter().sum::<u32>() as f32;
    e.view(Arc::new(d.clone()), 1, None, None, None, true);
    let Msg::Image { summary: Some(_), .. } = next(&e, LONG) else { panic!("expected an image") };
    let mut scopes = 0;
    for i in 1..=100 {
        let doc = with(&d, &[set(1, 0, Value::Float(i as f32 * -0.03))]);
        e.view(Arc::new(doc), 1, None, None, None, false);
        std::thread::sleep(Duration::from_millis(10));
        while let Some(m) = e.poll() {
            scopes += matches!(m, Msg::Scope { .. }) as u32;
        }
    }
    println!("{scopes} histograms in a second");
    assert!(scopes >= 4, "{scopes}");
    // The last one of a drag comes before the whole image, and says the same.
    let mut early = None;
    let whole = loop {
        match next(&e, LONG) {
            Msg::Scope { histogram, .. } => early = Some(histogram),
            Msg::Summary { summary, .. } => break summary.histogram,
            _ => {}
        }
    };
    if let Some(early) = early {
        assert!(
            (share(&early.bins) - share(&whole.bins)).abs() < 0.03,
            "{} and {}",
            share(&early.bins),
            share(&whole.bins)
        );
    }
}

/// Two stars, blurred to a known width, on a noisy sky. Returns the peaks of both.
fn blurred_stars(name: &str, fwhm: f32, noise: f32, stretch: bool) -> (File, Planes) {
    let s = fwhm / 2.3548;
    painted(name, [160, 100], 3, move |c, x, y| {
        let star = |cx: f32, cy: f32, peak: f32| {
            let r = (x as f32 - cx).powi(2) + (y as f32 - cy).powi(2);
            peak * (-r / (2.0 * s * s)).exp()
        };
        let r = (x * 7919 + y * 104729 + c as u32 * 31).wrapping_mul(2654435761);
        let u = |k: u32| (r.wrapping_mul(k) >> 8) as f32 / (1 << 24) as f32 + 1e-7;
        let n = (-2.0 * u(1).ln()).sqrt() * (std::f32::consts::TAU * u(2246822519)).cos();
        let v = 0.01 + star(40.0, 50.0, 0.5) + star(110.0, 50.0, 0.03) * (1.0 + 0.3 * c as f32) + n * noise;
        if stretch { (v * 100.0).asinh() / 100f32.asinh() } else { v }
    })
}

#[test]
fn deconvolution_sharpens_stars_as_it_comes() {
    let e = engine(1 << 30);
    let at = |p: &Planes, c: usize, x: usize, y: usize| p.data[c][y * 160 + x];
    for (fwhm, noise, stretch) in [(3.0, 0.0, false), (3.0, 0.0005, false), (3.0, 0.0005, true), (4.5, 0.0005, false)] {
        let what = format!("fwhm {fwhm} noise {noise} stretch {stretch}");
        let (f, img) = blurred_stars("deconvolution", fwhm, noise, stretch);
        let (d, id) = only(&f, Kind::Deconvolve, &[]);
        let out = render(&e, &d, id).unwrap();
        let (d, id) = only(&f, Kind::Deconvolve, &[("deringing", F(0.0))]);
        let rings = render(&e, &d, id).unwrap();
        for c in 0..3 {
            for x in [40, 110] {
                let gain = at(&out, c, x, 50) / at(&img, c, x, 50);
                assert!(gain > 1.25, "{what}: the star in channel {c} got only {gain} times as bright");
            }
            // The lowest value around the bright star, against the sky.
            let low = |p: &Planes| (32..49).map(|x| at(p, c, x, 50)).fold(f32::MAX, f32::min);
            let sky = low(&img);
            assert!(low(&rings) < sky * 0.95, "{what}: there were no rings to hold back");
            let spread = |p: &Planes| {
                let v = &p.data[c][..1600];
                let mean = v.iter().sum::<f32>() / 1600.0;
                (v.iter().map(|x| (x - mean).powi(2)).sum::<f32>() / 1600.0).sqrt()
            };
            assert!(spread(&out) <= spread(&img) * 1.25 + 1e-6, "{what}: the noise grew");
            let least = sky * 0.98 - spread(&img) * 2.0;
            assert!(low(&out) > least, "{what}: a dark ring of {} in a sky of {sky}", low(&out));
        }
        // A star keeps its color.
        if !stretch {
            let color = |p: &Planes| (at(p, 2, 110, 50) - 0.01) / (at(p, 0, 110, 50) - 0.01);
            assert!((color(&out) / color(&img) - 1.0).abs() < 0.2, "{what}: {} {}", color(&out), color(&img));
        }
    }
}

#[test]
fn all_curves_of_a_node_apply_and_the_shared_one_comes_first() {
    use crate::application::math::{curve_at, slopes};
    let e = engine(1 << 30);
    let (f, img) = picture("curves", [40, 30]);
    let curve = |y: f32| vec![[0.0, 0.0], [0.5, y], [1.0, 1.0]];
    let (all, red, blue) = (curve(0.7), curve(0.4), curve(0.6));
    let at = |c: &[[f32; 2]], v: f32| curve_at(c, &slopes(c), v);
    let set = [("rgb", &all), ("red", &red), ("blue", &blue)].map(|(n, c)| (n, Value::Curve(c.clone())));
    let (d, id) = only(&f, Kind::Curves, &set);
    let out = render(&e, &d, id).unwrap();
    for (c, own) in [(0, Some(&red)), (1, None), (2, Some(&blue))] {
        for (v, o) in img.data[c].iter().zip(&out.data[c]) {
            let want = at(&all, *v);
            let want = own.map_or(want, |c| at(c, want));
            assert!((o - want).abs() < 2e-6, "channel {c}: {v} became {o}, not {want}");
        }
    }
    // A mono image has no channels of its own.
    let (f, img) = painted("curves mono", [40, 30], 1, |_, x, _| x as f32 / 40.0);
    let (d, id) = only(&f, Kind::Curves, &set);
    let out = render(&e, &d, id).unwrap();
    assert!(img.data[0].iter().zip(&out.data[0]).all(|(v, o)| (o - at(&all, *v)).abs() < 2e-6));
}

#[test]
fn hsl_regions_change_their_own_colors() {
    let e = engine(1 << 30);
    // One column for each 10 degrees of hue, and one of grey at the end.
    let (f, img) = painted("regions", [37, 4], 3, |c, x, _| {
        let h = (x as f32 * 10.0 - c as f32 * 120.0).to_radians();
        if x == 36 { 0.4 + c as f32 * 0.001 } else { 0.4 + 0.2 * h.cos() }
    });
    let hsl = |p: &[(&str, Value)]| {
        let (d, id) = only(&f, Kind::Hsl, p);
        render(&e, &d, id).unwrap()
    };
    let same = |a: &Planes, x: usize| (0..3).all(|c| (a.data[c][x] - img.data[c][x]).abs() < 1e-6);
    let hue = |a: &Planes, x: usize| {
        let [r, g, b] = [0, 1, 2].map(|c| a.data[c][x]);
        (0.75f32.sqrt() * (g - b)).atan2(r - 0.5 * (g + b)).to_degrees().rem_euclid(360.0)
    };
    // Red lies on both sides of zero.
    let out = hsl(&[("red_hue", F(30.0))]);
    for x in [0, 1, 35] {
        let moved = (hue(&out, x) - x as f32 * 10.0).rem_euclid(360.0);
        assert!(x != 0 || (moved - 30.0).abs() < 0.1, "red moved by {moved}");
        assert!((5.0..30.1).contains(&moved), "hue {} moved by {moved}", x * 10);
    }
    assert!((3..32).all(|x| same(&out, x)), "other colors changed too");
    assert!(same(&out, 36), "grey changed");
    // Two regions at once do what each does alone.
    let blue = hsl(&[("blue_saturation", F(-1.0))]);
    let both = hsl(&[("blue_saturation", F(-1.0)), ("red_hue", F(30.0))]);
    for x in 0..37 {
        let one = if (3..32).contains(&x) { &blue } else { &out };
        assert!((0..3).all(|c| (both.data[c][x] - one.data[c][x]).abs() < 1e-6), "hue {}", x * 10);
    }
    let spread = |a: &Planes, x: usize| (a.data[0][x] - a.data[1][x]).abs() + (a.data[1][x] - a.data[2][x]).abs();
    assert!(spread(&blue, 24) < 1e-6 && spread(&img, 24) > 0.1);
    // Lightness in stops, and all there is for a mono image.
    let bright = hsl(&[("green_lightness", F(1.0))]);
    assert!((bright.data[1][12] / img.data[1][12] - 2.0).abs() < 1e-5);
    let (f, img) = painted("regions mono", [9, 4], 1, |_, x, _| x as f32 / 9.0);
    let (d, id) = only(&f, Kind::Hsl, &[("hue", F(50.0)), ("lightness", F(1.0)), ("red_lightness", F(1.0))]);
    let out = render(&e, &d, id).unwrap();
    assert!(img.data[0].iter().zip(&out.data[0]).all(|(v, o)| (v * 2.0 - o).abs() < 1e-6));
}

#[test]
fn the_finest_layer_sharpens_stars_and_not_noise() {
    let e = engine(1 << 30);
    let mut seed = 7u64;
    let mut random = || {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (seed >> 40) as f32 / (1u64 << 24) as f32
    };
    let n: Vec<f32> = (0..258 * 258).map(|_| (0..12).map(|_| random()).sum::<f32>() - 6.0).collect();
    let g = |x: u32, y: u32| n[(y * 258 + x) as usize] * 0.01;
    // Debayering and aligning leave neighbors alike.
    let smooth = |x: u32, y: u32| (g(x, y) + g(x + 1, y) + g(x, y + 1) + g(x + 1, y + 1)) * 0.5;
    for (name, smoothed) in [("grainy", false), ("grainy-smooth", true)] {
        let (f, img) = painted(name, [256, 256], 1, |_, x, y| {
            let d = (x as f32 - 64.0).powi(2) + (y as f32 - 64.0).powi(2);
            0.1 + 0.4 * (-d / 3.4).exp() + if smoothed { smooth(x, y) } else { g(x, y) }
        });
        let spread = |p: &Planes| {
            let v: Vec<f32> = (150 * 256..250 * 256).map(|i| p.data[0][i]).collect();
            let m = v.iter().sum::<f32>() / v.len() as f32;
            (v.iter().map(|x| (x - m).powi(2)).sum::<f32>() / v.len() as f32).sqrt()
        };
        let peak = |p: &Planes| p.data[0][64 * 256 + 64] - 0.1;
        let with = |set: &[(&str, Value)]| {
            let all = [&[("2px", F(1.0)), ("4px", F(1.0))], set].concat();
            let (d, id) = only(&f, Kind::Wavelets, &all);
            render(&e, &d, id).unwrap()
        };
        let strong = with(&[("1px", F(5.0))]); // the noise setting as it comes
        assert!(spread(&strong) < spread(&img) * 1.05, "{name} {} {}", spread(&strong), spread(&img));
        assert!(peak(&strong) > peak(&img) * 2.0, "{name} {} {}", peak(&strong), peak(&img));
        // What is taken out goes with its noise.
        let without = with(&[("1px", F(0.0))]);
        assert!(spread(&without) < spread(&img) * 0.7, "{name} {} {}", spread(&without), spread(&img));
    }
}

#[test]
fn strong_wavelet_gains_leave_the_noise_alone() {
    let e = engine(1 << 30);
    // A flat sky with noise, and one soft star.
    let (f, img) = blurred_stars("gains", 4.5, 0.002, false);
    let wavelets = |noise: f32| {
        let (d, id) =
            only(&f, Kind::Wavelets, &[("1px", F(1.0)), ("2px", F(30.0)), ("4px", F(1.0)), ("noise", F(noise))]);
        render(&e, &d, id).unwrap()
    };
    let spread = |p: &Planes| {
        let v = &p.data[0][..1600];
        let mean = v.iter().sum::<f32>() / 1600.0;
        (v.iter().map(|x| (x - mean).powi(2)).sum::<f32>() / 1600.0).sqrt()
    };
    let (loud, calm) = (wavelets(0.0), wavelets(4.0));
    let star = |p: &Planes| p.data[0][50 * 160 + 40];
    assert!(spread(&loud) > spread(&img) * 4.0, "{} {}", spread(&loud), spread(&img));
    assert!(spread(&calm) < spread(&img) * 1.5, "{} {}", spread(&calm), spread(&img));
    assert!(star(&calm) > star(&img) * 1.5, "{} {}", star(&calm), star(&img));
}

/// Runs a node on a painted image. Nodes that take stars get a Star Detect node in between.
fn run_on(e: &Engine, f: &File, kind: Kind, params: &[(&str, Value)]) -> Planes {
    let (mut d, id) = only(f, kind, params);
    if d.nodes[&id].sockets().first() == Some(&Ty::Points) {
        let stars = d.add(Kind::Stars, Default::default());
        d.node_mut(stars).unwrap().inputs[0] = d.node_mut(id).unwrap().inputs[0];
        d.node_mut(id).unwrap().inputs[0] = Some(stars);
    }
    render(e, &d, id).unwrap()
}

#[test]
fn the_newer_nodes_do_their_job() {
    let e = engine(1 << 30);
    let (w, h) = (120u32, 90u32);
    let at = |x: u32, y: u32| (y * w + x) as usize;
    // A dim gradient, a bright block, and a star.
    let paint = |c: usize, x: u32, y: u32| {
        let star = 0.8 * (-((x as f32 - 30.0).powi(2) + (y as f32 - 30.0).powi(2)) / 4.5).exp();
        0.1 + 0.002 * x as f32
            + if (70..100).contains(&x) && (40..70).contains(&y) { 0.6 } else { 0.0 }
            + star
            + 0.01 * c as f32
    };
    let (f, img) = painted("newer", [w, h], 3, paint);
    let p = |planes: &Planes, x, y| planes.data[0][at(x, y)];

    // A kernel that reads the pixel to the left.
    let left = run_on(&e, &f, Kind::Convolve, &[("kernel", Value::Expr("0 0 0; 1 0 0; 0 0 0".into()))]);
    assert_eq!(p(&left, 71, 50), p(&img, 70, 50));

    // Switch takes the image of the input it is set to.
    let mut d = Doc::default();
    let read = d.add(Kind::Read, Default::default());
    d.node_mut(read).unwrap().params[0] = Value::Path(f.0.clone());
    let inv = d.add(Kind::Invert, Default::default());
    d.node_mut(inv).unwrap().inputs[0] = Some(read);
    let sw = d.add(Kind::Switch, Default::default());
    d.node_mut(sw).unwrap().inputs = vec![Some(read), Some(inv), None, None];
    assert_eq!(render(&e, &d, sw).unwrap().data, img.data);
    d.node_mut(sw).unwrap().params[0] = Value::Choice(1);
    assert_eq!(render(&e, &d, sw).unwrap().data, render(&e, &d, inv).unwrap().data);
    d.node_mut(sw).unwrap().params[0] = Value::Choice(2);
    assert!(render(&e, &d, sw).is_err(), "nothing is wired there");

    // HDR brings the bright block down and leaves the dark sky.
    let hdr = run_on(&e, &f, Kind::Hdr, &[("compress", F(0.8)), ("radius", F(10.0)), ("pivot", F(0.3))]);
    assert!(p(&hdr, 85, 55) < p(&img, 85, 55) * 0.9 && p(&hdr, 10, 80) == p(&img, 10, 80));

    // Dehaze takes off the floor of 0.1.
    let clear = run_on(&e, &f, Kind::Dehaze, &[("amount", F(1.0)), ("radius", F(8.0))]);
    assert!(p(&clear, 10, 80) < 0.05 && p(&clear, 85, 55) > 0.55, "{} {}", p(&clear, 10, 80), p(&clear, 85, 55));

    // CLAHE spreads out the brightness inside a part of the sky.
    let spread = |q: &Planes| p(q, 52, 10) - p(q, 48, 10);
    let eq = run_on(&e, &f, Kind::Clahe, &[("amount", F(1.0)), ("limit", F(8.0))]);
    assert!(spread(&eq) > spread(&img) * 1.5, "{} {}", spread(&eq), spread(&img));

    // A gradient map keeps the brightness.
    let map = run_on(&e, &f, Kind::GradientMap, &[]);
    let lum = |q: &Planes, i| 0.2126 * q.data[0][i] + 0.7152 * q.data[1][i] + 0.0722 * q.data[2][i];
    assert!((lum(&map, at(40, 60)) - lum(&img, at(40, 60))).abs() < 1e-4);
    assert!(map.data[0][at(40, 60)] != map.data[2][at(40, 60)], "it has color");

    // Lens profile and chromatic aberration leave the middle where it is, and move the corners.
    let bent = run_on(&e, &f, Kind::LensProfile, &[("k1", F(0.2))]);
    assert!((p(&bent, 60, 45) - p(&img, 60, 45)).abs() < 1e-3 && p(&bent, 99, 70) != p(&img, 99, 70));
    let fringe = run_on(&e, &f, Kind::Chromatic, &[("red", F(3.0))]);
    assert_eq!(fringe.data[1], img.data[1], "green stays");
    assert!(fringe.data[0] != img.data[0]);

    // Clone puts the pixels from there here.
    let spot = [("mode", C(1)), ("radius", F(6.0)), ("feather", F(0.0)), ("spots", F(1.0))];
    let spot = [
        &spot[..],
        &[("x1", F(85.5 / 120.0)), ("y1", F(55.5 / 90.0)), ("from_x1", F(10.5 / 120.0)), ("from_y1", F(80.5 / 90.0))],
    ]
    .concat();
    let fixed = run_on(&e, &f, Kind::Retouch, &spot);
    assert_eq!(p(&fixed, 85, 55), p(&img, 10, 80));
    assert_eq!(p(&fixed, 40, 10), p(&img, 40, 10), "elsewhere nothing changes");
    let heal = [&[("mode", C(0))], &spot[1..]].concat();
    let healed = run_on(&e, &f, Kind::Retouch, &heal);
    assert!(p(&healed, 85, 55) > 0.4, "heal keeps the brightness around: {}", p(&healed, 85, 55));

    // Blurs: a flat sky stays flat, and the star spreads.
    for (kind, params) in [
        (Kind::RadialBlur, vec![("x", F(0.0)), ("y", F(0.0)), ("amount", F(20.0))]),
        (Kind::LensBlur, vec![("radius", F(5.0))]),
    ] {
        let b = run_on(&e, &f, kind, &params);
        assert!(p(&b, 30, 30) < p(&img, 30, 30) * 0.8, "{}", kind.name());
        assert!((p(&b, 5, 85) - p(&img, 5, 85)).abs() < 0.01, "{}", kind.name());
    }

    // New stars have the light of the old ones; spikes go out along the angle.
    let stars = run_on(&e, &f, Kind::SyntheticStars, &[("fwhm", F(2.0))]);
    assert_eq!(stars.data.len(), 1);
    let near_star: f32 = (20..41).flat_map(|y| (20..41).map(move |x| (x, y))).map(|(x, y)| p(&stars, x, y)).sum();
    let original: f32 =
        (20..41).flat_map(|y| (20..41).map(move |x| (x, y))).map(|(x, y)| p(&img, x, y) - p(&img, x, 5)).sum();
    assert!((near_star / original - 1.0).abs() < 0.35, "{near_star} {original}");
    assert!(p(&stars, 30, 30) > p(&stars, 33, 30) * 2.0, "round and tight");
    let rays = run_on(&e, &f, Kind::Spikes, &[("angle", F(0.0)), ("length", F(30.0)), ("count", F(1.0))]);
    assert!(p(&rays, 40, 30) > 0.0 && p(&rays, 30, 40) > 0.0 && p(&rays, 38, 38) < p(&rays, 40, 30) * 0.01);

    // A table that inverts.
    let path = std::env::temp_dir().join(format!("node-editor-{}-invert.cube", std::process::id()));
    let mut text = "LUT_3D_SIZE 2\n".to_string();
    for i in 0..8 {
        text += &format!("{} {} {}\n", 1 - (i & 1), 1 - (i >> 1 & 1), 1 - (i >> 2 & 1));
    }
    std::fs::write(&path, text).unwrap();
    let inverted = run_on(&e, &f, Kind::Lut, &[("file", Value::Path(path.clone()))]);
    let i = at(50, 20);
    assert!((inverted.data[1][i] - (1.0 - img.data[1][i])).abs() < 1e-5);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn a_bypass_above_levels_gives_the_pixels_of_a_graph_without_that_node() {
    let (f, _) = image("bypass-levels", [160, 90], 3);
    let e = engine(1 << 30);
    let (mut d, exposure) = only(&f, Kind::Exposure, &[("exposure", F(2.0))]);
    let levels = d.add(Kind::Levels, Default::default());
    let n = d.node_mut(levels).unwrap();
    n.inputs[0] = Some(exposure);
    (n.params[0], n.params[1], n.params[2]) = (F(0.1), F(1.4), F(0.8));
    let (plain, alone) = only(&f, Kind::Levels, &[("black", F(0.1)), ("gamma", F(1.4)), ("white", F(0.8))]);
    let want = render(&e, &plain, alone).unwrap().data;
    let lit = render(&e, &d, levels).unwrap().data;
    assert!(lit != want);
    // The same engine, so what it keeps from before is there.
    d.node_mut(exposure).unwrap().bypass = true;
    assert_eq!(render(&e, &d, levels).unwrap().data, want);
    d.node_mut(exposure).unwrap().bypass = false;
    assert_eq!(render(&e, &d, levels).unwrap().data, lit);
}

#[test]
fn gradients_need_no_input() {
    let ((f, _), (small, _)) = (image("free", [160, 90], 3), image("free-small", [60, 50], 3));
    let e = engine(1 << 30);
    for kind in [Kind::RadialGradient, Kind::LinearGradient] {
        // The first file is another one, of another size.
        let mut d = Doc::default();
        let other = d.add(Kind::Read, Default::default());
        let read = d.add(Kind::Read, Default::default());
        let mask = d.add(kind, Default::default());
        assert!(!d.has_image(mask) && render(&e, &d.flat().0, mask).unwrap_err().contains("no image yet"));
        d.node_mut(other).unwrap().params[0] = Value::Path(small.0.clone());
        d.node_mut(read).unwrap().params[0] = Value::Path(f.0.clone());
        assert!(d.has_image(mask));
        assert_eq!(render(&e, &d.flat().0, mask).unwrap().size, [60, 50], "it masks nothing yet");
        // Through another mask node into the mask input.
        let refine = d.add(Kind::MaskRefine, Default::default());
        d.node_mut(refine).unwrap().inputs[0] = Some(mask);
        let exposure = d.add(Kind::Exposure, Default::default());
        let n = d.node_mut(exposure).unwrap();
        (n.inputs[0], n.inputs[1], n.params[0]) = (Some(read), Some(refine), F(1.0));
        let mut wired = d.clone();
        wired.node_mut(mask).unwrap().inputs[0] = Some(read);
        for id in [mask, exposure] {
            let [a, b] = [&d, &wired].map(|d| render(&e, &d.flat().0, id).unwrap());
            assert_eq!((a.size, &a.data), ([160, 90], &b.data), "{kind:?}");
        }
        assert_eq!(d.nodes[&mask].inputs, [None], "the graph of the user has no new wire");
        // Where the image is made with the mask, it cannot give the size.
        let mut round = d.clone();
        round.node_mut(exposure).unwrap().inputs[0] = Some(mask);
        assert_eq!(render(&e, &round.flat().0, exposure).unwrap().size, [60, 50]);
    }
}

#[test]
fn a_reel_shows_every_step() {
    use crate::nodes::io::reel as at;
    let e = engine(1 << 30);
    let (f, _) = image("reel", [600, 300], 3);
    let folder = std::env::temp_dir().join(format!("astrographics-{}-reel", std::process::id()));
    let (mut d, exposure) = only(&f, Kind::Exposure, &[("exposure", F(-8.0))]);
    let read = d.nodes[&exposure].inputs[0].unwrap();
    let id = d.add(Kind::Reel, Default::default());
    let n = d.node_mut(id).unwrap();
    n.params[0] = Value::Path(folder.clone());
    n.params[at::SIZE] = F(150.0);
    n.params[at::FORMAT] = Value::Choice(1);
    n.params[at::REEL] = Value::Choice(1);
    n.inputs = vec![Some(read), None, Some(exposure), None]; // with a gap
    let go = |d: &Doc| {
        let steps =
            crate::application::reel::steps(d, &d.nodes[&id], &|i| Some((d.nodes[&id].inputs[i]?, Some(false))));
        e.reel(Arc::new(d.clone()), id, steps, 7);
        next(&e, LONG)
    };
    let Msg::Reeled { key: 7, count: 3, .. } = go(&d) else { panic!("expected a reel") };
    let stem = |i: NodeId| d.nodes[&i].kind.id();
    let files = [format!("01_{}.png", stem(read)), format!("02_{}.png", stem(exposure)), "reel.png".into()];
    let get = |name: &str| image_io::read(&folder.join(name), &|_| Ok(())).unwrap();
    let all = files.each_ref().map(|n| get(n));
    assert_eq!(all.each_ref().map(|p| p.size), [[150, 75], [150, 75], [312, 83]]);
    let mean = |p: &Planes| p.data[0].iter().sum::<f32>() / p.data[0].len() as f32;
    assert!(mean(&all[0]) > 10.0 * mean(&all[1]), "each file has the image of its own step");

    // The next ones take no place of others, and have text.
    d.node_mut(id).unwrap().params[at::TEXT_ON] = Value::Choice(1);
    let Msg::Reeled { .. } = go(&d) else { panic!("expected a reel") };
    let second = get(&files[1].replace(".png", "_2.png"));
    assert!(get(&files[1]) == all[1] && second.data[0].iter().any(|v| *v > 0.9), "white letters");

    d.node_mut(id).unwrap().inputs = vec![None];
    let Msg::Failed { text, export: true, .. } = go(&d) else { panic!("expected a refusal") };
    assert!(text.contains("connect"), "{text}");
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn a_constant_needs_no_input() {
    let e = engine(1 << 30);
    for channels in [1, 3] {
        let (f, img) = image(&format!("plate-{channels}"), [160, 90], channels);
        let (mut d, exposure) = only(&f, Kind::Exposure, &[("exposure", F(1.0))]);
        let read = d.nodes[&exposure].inputs[0];
        let plate = d.add(Kind::Constant, Default::default());
        let n = d.node_mut(plate).unwrap();
        (n.params[0], n.params[1], n.params[2]) = (F(0.1), F(0.2), F(0.3));
        let get = |d: &Doc, id| render(&e, &d.flat().0, id).unwrap();
        let is = |got: Planes, want: &[f32]| {
            assert_eq!((got.size, got.data.len()), ([160, 90], want.len()));
            close(&got, |c, _| want[c], 1e-6);
        };
        is(get(&d, plate), &[0.1, 0.2, 0.3]); // a color, also beside a mono image

        // The image that gives the size does not show through.
        d.node_mut(plate).unwrap().mix = 0.5;
        is(get(&d, plate), &[0.05, 0.1, 0.15]);
        d.node_mut(plate).unwrap().bypass = true;
        is(get(&d, plate), &[0.0; 3]);
        d.node_mut(plate).unwrap().bypass = false;
        let round = d.add(Kind::RadialGradient, Default::default());
        d.node_mut(plate).unwrap().inputs[1] = Some(round);
        assert_eq!(get(&d, plate).data[2][0], 0.0, "black outside of the mask");
        let n = d.node_mut(plate).unwrap();
        (n.mix, n.inputs[1]) = (1.0, None);

        // Below another layer, which gives the size.
        let merge = d.add(Kind::Blend, Default::default());
        let n = d.node_mut(merge).unwrap();
        (n.inputs[0], n.inputs[1]) = (Some(plate), read);
        assert_eq!(get(&d, merge).size, [160, 90]);

        // For masks alone it is mono.
        let mut mask = d.clone();
        mask.node_mut(merge).unwrap().inputs[0] = None;
        mask.node_mut(exposure).unwrap().inputs[1] = Some(plate);
        is(get(&mask, plate), &[0.1]);
        let got = get(&mask, exposure);
        close(&got, |c, i| img.data[c][i] * 1.1, 1e-5);

        // With a wire it is as it was.
        d.node_mut(plate).unwrap().inputs[0] = read;
        is(get(&d, plate), &[0.1, 0.2, 0.3][..channels]);
    }
}

#[test]
fn a_bypassed_layer_is_empty() {
    let (f, img) = painted("layer-off", [200, 150], 3, |_, x, y| {
        let r = (x as f32 - 100.0).powi(2) + (y as f32 - 75.0).powi(2);
        0.1 + 0.7 * (-r / 8.0).exp()
    });
    let e = engine(1 << 30);
    for kind in [Kind::Spikes, Kind::SyntheticStars] {
        let (mut d, find) = only(&f, Kind::Stars, &[]);
        let read = d.nodes[&find].inputs[0];
        let layer = d.add(kind, Default::default());
        d.node_mut(layer).unwrap().inputs[0] = Some(find);
        let merge = d.add(Kind::Blend, Default::default());
        let n = d.node_mut(merge).unwrap();
        (n.inputs[0], n.inputs[1]) = (read, Some(layer));
        assert_eq!(n.param(0).name, "mode");
        n.params[0] = Value::Choice(4); // screen
        let lit = render(&e, &d, merge).unwrap().data;
        assert!(lit != img.data, "{kind:?} draws something");
        d = with(&d, &[Edit::Bypass(layer)]);
        assert!(render(&e, &d, layer).unwrap().data.iter().flatten().all(|v| *v == 0.0), "{kind:?}");
        close(&render(&e, &d, merge).unwrap(), |c, i| img.data[c][i], 1e-6);
        d = with(&d, &[Edit::Bypass(layer)]);
        assert_eq!(render(&e, &d, merge).unwrap().data, lit);
    }
}

#[test]
fn bypass_and_back_makes_nothing_again() {
    let (f, _) = image("bypass-hdr", [1500, 1000], 3);
    let (mut d, hdr) = only(&f, Kind::Hdr, &[]);
    let read = d.nodes[&hdr].inputs[0].unwrap();
    let after = d.add(Kind::Exposure, Default::default());
    d.node_mut(after).unwrap().inputs[0] = Some(hdr);
    d.node_mut(after).unwrap().params[0] = F(0.5);
    let off = with(&d, &[Edit::Bypass(hdr)]);
    let whole = |e: &Engine, d: &Doc, id| {
        e.view(Arc::new(d.clone()), id, None, None, None, false);
        loop {
            match next(e, LONG) {
                Msg::Summary { .. } => return,
                Msg::Failed { text, .. } => panic!("{text}"),
                _ => {}
            }
        }
    };
    let work = |e: &Engine, id| {
        let mut k = Cooker::new(&e.shared, Stop { cook: &|| false, load: &|_| false }, &|_, _, _| ());
        k.cook_part(&d, id, Area::ALL).unwrap();
        k.flush(0).unwrap();
        k.work
    };
    // Room for five images of this size.
    let e = engine(5 * 1500 * 1000 * 16);
    whole(&e, &d, hdr);
    let key = Keys::new(&stat).key(&d, hdr);
    let cost = e.shared.cache.lock().unwrap().map[&key].cost;
    assert!(cost >= DEAR, "{cost} ms");
    // Much else happens while it is off.
    whole(&e, &off, read);
    for i in 0..12 {
        whole(&e, &with(&off, &[set(after, 0, F(i as f32 * 0.1))]), after);
    }
    assert!(e.shared.cache.lock().unwrap().pinned.contains(&key));
    assert_eq!(work(&e, hdr), 0.0, "the result is still there");
    whole(&e, &d, after);
    assert_eq!(work(&e, after), 0.0);
}

#[test]
fn the_color_mode_keeps_the_brightness_below_it() {
    let (f, below) = image("color-below", [64, 40], 3);
    let (g, _) = image("color-above", [64, 40], 3);
    let mut d = Doc::default();
    let mut read = |f: &File| {
        let id = d.add(Kind::Read, Default::default());
        d.node_mut(id).unwrap().params[0] = Value::Path(f.0.clone());
        id
    };
    let (a, above) = (read(&f), read(&g));
    // Other colors than in the base.
    let b = d.add(Kind::Hsl, Default::default());
    d.node_mut(b).unwrap().inputs[0] = Some(above);
    d.node_mut(b).unwrap().params[0] = Value::Float(90.0);
    let id = d.add(Kind::Blend, Default::default());
    let n = d.node_mut(id).unwrap();
    n.params[0] = Value::Choice(MODES.iter().position(|m| *m == "Color").unwrap());
    (n.inputs[0], n.inputs[1]) = (Some(a), Some(b));
    let out = render(&engine(1 << 30), &d, id).unwrap();
    let light = |data: &[Vec<f32>], i: usize| 0.2126 * data[0][i] + 0.7152 * data[1][i] + 0.0722 * data[2][i];
    let mut other = 0.0f32;
    for i in 0..64 * 40 {
        assert!((light(&out.data, i) - light(&below.data, i)).abs() < 1e-4, "pixel {i}");
        let below_zero = light(&below.data, i) > 0.0 && (0..3).any(|c| out.data[c][i] < -1e-4);
        assert!(!below_zero, "pixel {i}");
        other = other.max((out.data[0][i] - below.data[0][i]).abs());
    }
    assert!(other > 0.01, "the color is another one");
}

#[test]
fn a_mask_comes_along_with_the_image_it_lies_over() {
    let (f, _) = image("cover", [300, 200], 3);
    let mut d = Doc::default();
    let read = d.add(Kind::Read, egui::pos2(0.0, 0.0));
    let mask = d.add(Kind::Luma, egui::pos2(300.0, 0.0));
    let small = d.add(Kind::Crop, egui::pos2(300.0, 300.0));
    let empty = d.add(Kind::Read, egui::pos2(0.0, 300.0));
    d.node_mut(read).unwrap().params[0] = Value::Path(f.0.clone());
    d.node_mut(mask).unwrap().inputs[0] = Some(read);
    d.node_mut(small).unwrap().inputs[0] = Some(read);
    let left = d.nodes[&small].kind.spec().params.iter().position(|p| p.name == "left").unwrap();
    d.node_mut(small).unwrap().params[left] = Value::Float(0.2);
    let (d, e) = (Arc::new(d), engine(1 << 30));
    let seen = |over| {
        e.view(d.clone(), read, None, Some(over), None, true);
        let Msg::Image { img, mask, summary: Some(s), .. } = next(&e, LONG) else { panic!("expected an image") };
        assert_eq!((img.full, s.small.size, s.small.channels.len()), ([300, 200], [300, 200], 3));
        mask.map(|m| (m.full, m.channels))
    };
    assert_eq!(seen(mask), Some(([300, 200], 1)));
    // One of another size, or none because of an error. The image shows all the same.
    assert_eq!(seen(small), None);
    assert_eq!(seen(empty), None);
}

/// Normal Map makes normals from brightness, and Relight lights the image by them.
#[test]
fn normals_and_light_go_together() {
    let e = engine(1 << 30);
    let (w, h) = (40u32, 30u32);
    let mid = (15 * w + 20) as usize;
    // Rises to the right in the middle, level elsewhere.
    let (f, img) = painted("relief", [w, h], 3, |_, x, _| 0.3 + 0.01 * (x.clamp(10, 30) as f32 - 10.0));
    let normals = |d: &mut Doc, from: NodeId| {
        let n = d.add(Kind::NormalMap, Default::default());
        let node = d.node_mut(n).unwrap();
        (node.inputs[0], node.params[1]) = (Some(from), F(0.0));
        n
    };
    let (mut d, map) = only(&f, Kind::NormalMap, &[("scale", F(0.0))]);
    let got = render(&e, &d, map).unwrap();
    assert_eq!(got.data.len(), 3);
    // A level place faces straight out; the slope faces away from its high side, to the left.
    assert_eq!([got.data[0][0], got.data[1][0], got.data[2][0]], [0.5, 0.5, 1.0]);
    assert!(got.data[0][mid] < 0.5 && (got.data[1][mid] - 0.5).abs() < 1e-6, "{}", got.data[0][mid]);

    let light = |d: &mut Doc, azimuth: f32, elevation: f32| {
        let r = d.add(Kind::Relight, Default::default());
        let n = normals(d, 0);
        let node = d.node_mut(r).unwrap();
        (node.inputs[0], node.inputs[2]) = (Some(0), Some(n));
        (node.params[0], node.params[1]) = (F(azimuth), F(elevation));
        r
    };
    // From straight above, the level parts keep their brightness and the slope gets a little darker.
    let above = light(&mut d, 0.0, 90.0);
    let out = render(&e, &d, above).unwrap();
    let level = [0, (w - 1) as usize, mid + 15];
    assert!(level.iter().all(|i| (0..3).all(|c| (out.data[c][*i] - img.data[c][*i]).abs() < 1e-5)));
    assert!(out.data[0][mid] < img.data[0][mid] && out.data[0][mid] > img.data[0][mid] * 0.95);
    let left = light(&mut d, 270.0, 30.0);
    let out = render(&e, &d, left).unwrap();
    assert!((out.data[0][0] - img.data[0][0]).abs() < 1e-5, "level stays");
    assert!(out.data[0][mid] > img.data[0][mid] * 1.05, "the slope faces the light: {}", out.data[0][mid]);
    let right = light(&mut d, 90.0, 30.0);
    assert!(render(&e, &d, right).unwrap().data[0][mid] < img.data[0][mid] * 0.95, "and turns from this one");
}

/// Gradient Map changes smoothly as a hue moves, also where the hues come to face each other.
#[test]
fn the_gradient_map_never_jumps() {
    let e = engine(1 << 30);
    let (f, _) = painted("duotone", [4, 4], 3, |_, _, _| 0.3);
    let color = |light: f32| {
        let (d, id) = only(&f, Kind::GradientMap, &[("shadow_hue", F(235.0)), ("light_hue", F(light))]);
        let out = render(&e, &d, id).unwrap();
        [0, 1, 2].map(|c| out.data[c][5])
    };
    let mut last = color(30.0);
    for step in 31..=80 {
        let now = color(step as f32);
        let moved = (0..3).map(|c| (now[c] - last[c]).abs()).fold(0.0, f32::max);
        assert!(moved < 0.01, "{moved} at {step}");
        last = now;
    }
}

/// Resample comes down to one pixel, Area makes means, and Pixelate makes flat blocks.
#[test]
fn blocks_are_means_and_flat() {
    let e = engine(1 << 30);
    let (f, img) = painted("blocks", [32, 24], 3, |c, x, y| ((x * 7 + y * 13 + c as u32 * 5) % 17) as f32 / 17.0);
    let (d, id) = only(&f, Kind::Resample, &[("scale", F(0.001))]);
    assert_eq!(render(&e, &d, id).unwrap().size, [1, 1]);
    let (d, id) = only(&f, Kind::Resample, &[("scale", F(0.25)), ("sampling", C(4))]);
    let small = render(&e, &d, id).unwrap();
    assert_eq!(small.size, [8, 6]);
    let mean = |c: usize, x0: u32, y0: u32| {
        let all: f32 = (0..4)
            .flat_map(|y| (0..4).map(move |x| (x0 + x, y0 + y)))
            .map(|(x, y)| img.data[c][(y * 32 + x) as usize])
            .sum();
        all / 16.0
    };
    assert!((small.data[1][8 + 3] - mean(1, 12, 4)).abs() < 1e-5, "{} {}", small.data[1][11], mean(1, 12, 4));
    let (d, id) = only(&f, Kind::Pixelate, &[("size", F(8.0))]);
    let out = render(&e, &d, id).unwrap();
    for plane in &out.data {
        for y in 0..24u32 {
            for x in 0..32u32 {
                let corner = plane[((y / 8 * 8) * 32 + x / 8 * 8) as usize];
                assert!((plane[(y * 32 + x) as usize] - corner).abs() < 1e-6, "flat at {x} {y}");
            }
        }
    }
}

/// Selective Color changes only its group; Unpurple only the fringe around a bright spot.
#[test]
fn selective_color_and_unpurple_stay_in_their_place() {
    let e = engine(1 << 30);
    // Left half red, right half grey.
    let (f, _) = painted("groups", [16, 8], 3, |c, x, _| if x < 8 { [0.8, 0.1, 0.1][c] } else { 0.5 });
    let (d, id) = only(&f, Kind::SelectiveColor, &[("reds_cyan", F(0.5))]);
    let out = render(&e, &d, id).unwrap();
    assert!(out.data[0][2] < 0.6, "red loses red: {}", out.data[0][2]);
    assert!((out.data[0][12] - 0.5).abs() < 0.03, "grey keeps it: {}", out.data[0][12]);
    // A bright spot with a purple ring, and a purple area far away.
    let (f, _) = painted("fringe", [64, 32], 3, |c, x, y| {
        let r = ((x as f32 - 12.0).powi(2) + (y as f32 - 16.0).powi(2)).sqrt();
        if r < 1.5 {
            1.0
        } else if r < 4.0 || x > 48 {
            [0.3, 0.1, 0.4][c]
        } else {
            0.05
        }
    });
    let (d, id) = only(&f, Kind::Unpurple, &[]);
    let out = render(&e, &d, id).unwrap();
    let at = |x: u32, y: u32, c: usize| out.data[c][(y * 64 + x) as usize];
    assert!(at(15, 16, 2) < 0.25, "the fringe loses blue: {}", at(15, 16, 2));
    assert!((at(56, 16, 2) - 0.4).abs() < 1e-4, "far away stays: {}", at(56, 16, 2));
}

/// Cosmetic Correction fixes the hot pixel only, Transform moves, Constant fills, Star Reduction leaves large
/// shapes, and Banding Reduction smooths steps.
#[test]
fn the_new_single_image_nodes_do_their_work() {
    let e = engine(1 << 30);
    let base = |x: u32, y: u32| 0.2 + 0.01 * ((x * 3 + y * 5) % 7) as f32;
    let (f, img) = painted("hot", [32, 32], 3, |_, x, y| if (x, y) == (10, 12) { 1.0 } else { base(x, y) });
    let (d, id) = only(&f, Kind::Cosmetic, &[]);
    let out = render(&e, &d, id).unwrap();
    assert!(out.data[0][12 * 32 + 10] < 0.3, "hot pixel: {}", out.data[0][12 * 32 + 10]);
    let changed = (0..32 * 32).filter(|i| (out.data[1][*i] - img.data[1][*i]).abs() > 1e-6).count();
    assert_eq!(changed, 1, "only the hot pixel changes");

    let (d, id) = only(&f, Kind::Transform, &[("x", F(0.25))]);
    let out = render(&e, &d, id).unwrap();
    assert_eq!(out.size, [32, 32]);
    assert_eq!(out.data[0][12 * 32 + 18], 1.0, "moved by a quarter of the width");

    let (d, id) = only(&f, Kind::Constant, &[("red", F(0.1)), ("green", F(0.2)), ("blue", F(0.3))]);
    let out = render(&e, &d, id).unwrap();
    assert!(out.data[2].iter().all(|v| (v - 0.3).abs() < 1e-6));

    // A star on the left and a large bright square on the right.
    let (f, _) = painted("stars", [64, 32], 3, |_, x, y| {
        let r = ((x as f32 - 12.0).powi(2) + (y as f32 - 16.0).powi(2)).sqrt();
        if r < 2.5 {
            0.9
        } else if (40..60).contains(&x) && (6..26).contains(&y) {
            0.6
        } else {
            0.1
        }
    });
    let (d, id) = only(&f, Kind::StarReduction, &[("amount", F(1.0))]);
    let out = render(&e, &d, id).unwrap();
    assert!(out.data[0][16 * 64 + 14] < 0.5, "the star's edge goes: {}", out.data[0][16 * 64 + 14]);
    assert!((out.data[0][16 * 64 + 50] - 0.6).abs() < 1e-5, "the square stays");

    // Steps of 1/255 across.
    let (f, img) = painted("steps", [64, 16], 3, |_, x, _| 0.3 + (x / 8) as f32 / 255.0);
    let (d, id) = only(&f, Kind::Banding, &[("dither", F(0.0))]);
    let out = render(&e, &d, id).unwrap();
    let jump = |p: &Vec<f32>| (1..64).map(|x| (p[8 * 64 + x] - p[8 * 64 + x - 1]).abs()).fold(0.0f32, f32::max);
    assert!(jump(&out.data[0]) < jump(&img.data[0]) * 0.5, "{} {}", jump(&out.data[0]), jump(&img.data[0]));
}

/// Calibrate takes the dark off and divides by the flat at its level; open inputs change nothing.
#[test]
fn calibrate_takes_dark_and_flat() {
    let e = engine(1 << 30);
    let (f, _) = painted("light", [16, 8], 3, |_, x, _| 0.3 + 0.01 * x as f32);
    let (mut d, cal) = only(&f, Kind::Calibrate, &[]);
    assert!((render(&e, &d, cal).unwrap().data[0][5] - 0.35).abs() < 1e-6, "nothing connected");
    let add = |d: &mut Doc, kind: Kind, params: &[(usize, Value)]| {
        let n = d.add(kind, Default::default());
        let node = d.node_mut(n).unwrap();
        node.inputs[0] = Some(0);
        params.iter().for_each(|(i, v)| node.params[*i] = v.clone());
        n
    };
    let dark = add(&mut d, Kind::Constant, &[(0, F(0.05)), (1, F(0.05)), (2, F(0.05))]);
    let flat = add(&mut d, Kind::Constant, &[(0, F(0.25)), (1, F(0.25)), (2, F(0.25))]);
    let node = d.node_mut(cal).unwrap();
    (node.inputs[2], node.inputs[3]) = (Some(dark), Some(flat));
    let out = render(&e, &d, cal).unwrap();
    // (0.35 - 0.05) / 0.25 * 0.5
    assert!((out.data[1][5] - 0.6).abs() < 1e-5, "{}", out.data[1][5]);
}

#[test]
fn a_view_stretch_applied_as_a_node_looks_the_same() {
    use crate::application::ui::viewer::{Mode, Stretch};
    let (f, img) = image("apply-view", [64, 48], 3);
    let e = engine(1 << 30);
    for (mode, lo, mid, hi) in
        [(Mode::Linear, 0.0, 0.5, 0.2), (Mode::Linear, 0.1, 0.3, 0.35), (Mode::Autostretch, 0.02, 0.05, 0.95)]
    {
        let stats = img.data.iter().map(|p| image_io::stats(p)).collect();
        let mut view = Stretch { mode, lo, mid, hi, stats, ..Stretch::start() };
        let before = view.curve().unwrap();
        let d = with(&open(&f), &[Edit::Stretch { after: 0, mtf: view.as_node() }]);
        let kind = d.nodes[&d.last_added().unwrap()].kind;
        assert_eq!(kind, Kind::Mtf);
        let got = render(&e, &d, d.last_added().unwrap()).unwrap();
        view.mode = Mode::Linear;
        view.reset(&got.data.iter().map(|p| image_io::stats(p)).collect::<Vec<_>>());
        let after = view.curve().unwrap();
        for (old, new) in img.data.iter().flatten().zip(got.data.iter().flatten()) {
            let (old, new) = (Stretch::shade(before, *old), Stretch::shade(after, *new));
            assert!((old - new).abs() < 2e-3, "{lo} to {hi}: {old} became {new}");
        }
    }
}

#[test]
fn both_outputs_of_a_node_come_from_the_same_run() {
    let e = engine(1 << 30);
    let (f, img) = image("outputs", [90, 70], 3);
    let mut d = with(
        &open(&f),
        &[
            Edit::Insert { kind: Kind::Background, after: 0 },
            Edit::Add { kind: Kind::Dot, pos: egui::pos2(0.0, 900.0) },
            Edit::Add { kind: Kind::Dot, pos: egui::pos2(0.0, 1100.0) },
            Edit::Connect { from: 6, to: 7, input: 0, out: 0 },
            Edit::Connect { from: 6, to: 8, input: 0, out: 1 },
        ],
    );
    let get = |d: &Doc, id| render(&e, &d.flat().0, id).unwrap();
    let (corrected, sky) = (get(&d, 7), get(&d, 8));
    // What was taken off, and the mean of the sky put back.
    for c in 0..3 {
        let left: Vec<f32> =
            (0..img.data[c].len()).map(|i| corrected.data[c][i] + sky.data[c][i] - img.data[c][i]).collect();
        assert!(left.iter().all(|v| (v - left[0]).abs() < 1e-4), "channel {c}");
    }
    assert_ne!(corrected.data, sky.data);
    // The view shows what the node says; the wires stay as they are.
    assert_eq!(get(&d, 6).data, corrected.data);
    d = with(&d, &[set(6, 6, Value::Choice(1))]);
    assert_eq!((get(&d, 6).data, get(&d, 7).data, get(&d, 8).data), (sky.data.clone(), corrected.data, sky.data));
}

fn file_of(name: &str, size: [u32; 2], data: Vec<Vec<f32>>) -> File {
    let path = std::env::temp_dir().join(format!("node-editor-{}-{name}.tif", std::process::id()));
    image_io::write(&path, &Planes { size, data, depth: "32F" }, "32F", &|_| Ok(())).unwrap();
    File(path)
}

#[test]
fn mastering_is_gentle_and_cuts_nothing_off() {
    let e = engine(1 << 30);
    // Greys from -0.2 to 1.4, 1000 to a step of 1.
    let ramp: Vec<f32> = (0..1601).map(|i| (i as f32 - 200.0) / 1000.0).collect();
    let f = file_of("master", [1601, 1], vec![ramp.clone(); 3]);
    let (c, colors) = image("master-color", [64, 64], 3);
    let names: Vec<&str> = Kind::Mastering.params().iter().map(|p| p.name).collect();
    let mut all: Vec<(&str, Vec<f32>)> = Kind::Mastering.spec().looks.iter().map(|l| (l.0, l.1.to_vec())).collect();
    for contrast in [-0.4, 0.35] {
        for (pivot, tint, low) in [(0.0, 1.0, 200.0), (0.05, -1.0, 0.0), (0.5, 1.0, 40.0), (0.9, -1.0, 300.0)] {
            all.push(("", vec![0.08, contrast, pivot, 0.85, 0.3, tint, 1.0, low, 40.0]));
            all.push(("", vec![0.0, contrast, pivot, 1.0, 0.3, tint, 1.0, low, 240.0]));
        }
    }
    let light = |p: [f32; 3]| 0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2];
    for (name, values) in all {
        let params: Vec<_> = names.iter().copied().zip(values.iter().map(|v| F(*v))).collect();
        let (d, id) = only(&f, Kind::Mastering, &params);
        let got = render(&e, &d, id).unwrap();
        let y: Vec<f32> = (0..1601).map(|i| light([0, 1, 2].map(|c| got.data[c][i]))).collect();
        // Far above white the steps get smaller than the numbers can tell.
        assert!(y[..=1200].windows(2).all(|w| w[1] > w[0]), "{name} {values:?} turns tones around");
        let back = y[1200..].windows(2).map(|w| w[0] - w[1]).fold(0.0, f32::max);
        assert!(back < 1e-6 && y[1600] >= y[1200], "{name} {values:?} goes back by {back} above white");
        let most = y[..=1200].iter().zip(&ramp).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
        assert!(most < 0.151, "{name} {values:?} moves a grey by {most}");
        println!("{name} moves a grey by {most:.3} at most");
        for p in &got.data {
            assert!((p[200] - values[0]).abs() < 1e-5 && (p[1200] - values[3]).abs() < 1e-5, "{name}: black, white");
        }
        if name == "Neutral" {
            assert_eq!(got.data, vec![ramp.clone(); 3]);
        }
        // What was between black and white stays there, whatever its color.
        let (d, id) = only(&c, Kind::Mastering, &params);
        let got = render(&e, &d, id).unwrap();
        for i in 0..64 * 64 {
            let [was, now] = [&colors, &got].map(|p| [0, 1, 2].map(|c| p.data[c][i]));
            if was.iter().all(|v| (0.0..=1.0).contains(v)) {
                assert!(now.iter().all(|v| (-1e-5..=1.00001).contains(v)), "{name} {values:?}: {was:?} became {now:?}");
            }
            if values[4] == -1.0 && values[5] == 0.0 && values[6] == 0.0 {
                assert!((now[0] - now[1]).abs() < 1e-5 && (now[1] - now[2]).abs() < 1e-5, "{name} has a color");
            }
            if values[4..7] == [0.0; 3] {
                assert!((now[0] - now[1] - was[0] + was[1]).abs() < 1e-5, "the tone sliders keep the colors");
            }
        }
    }
    // Split tone colors the shadows and the highlights with the hues that were chosen, and nothing without strength.
    for (strength, low, high) in [(1.0, 120.0, 240.0), (1.0, 240.0, 0.0), (0.0, 120.0, 240.0)] {
        let params = names.iter().copied().zip([0.0, 0.0, 0.0, 1.0, 0.0, 0.0, strength, low, high].map(F));
        let (d, id) = only(&f, Kind::Mastering, &params.collect::<Vec<_>>());
        let got = render(&e, &d, id).unwrap();
        for (i, hue) in [(300, low), (780, high)] {
            let v = [0, 1, 2].map(|c| got.data[c][i]);
            let most = (0..3).max_by(|a, b| v[*a].total_cmp(&v[*b])).unwrap();
            assert!(if strength > 0.0 { most as f32 * 120.0 == hue } else { v == [ramp[i]; 3] }, "{hue}: {v:?}");
        }
    }
    // White alone: the highlights come down visibly, the midtones hardly, and nothing brighter than white is left.
    let params: Vec<_> = names.iter().copied().zip([0.0, 0.0, 0.0, 0.85, 0.0, 0.0, 0.0, 200.0, 40.0].map(F)).collect();
    let (d, id) = only(&f, Kind::Mastering, &params);
    let got = render(&e, &d, id).unwrap().data.remove(0);
    let down = |i: usize| ramp[i] - got[i];
    assert!((ramp[1000] - 0.8).abs() < 1e-3 && down(1000) > 0.05 && down(700) < 0.012, "{} {}", down(1000), down(700));
    assert!((0..1601).all(|i| down(i) > -1e-6) && got[1600] < 0.89, "{}", got[1600]);
    // The pivot is the median of the image, and stays where it is.
    let params: Vec<_> = names.iter().copied().zip([0.0, 0.2, 0.0, 1.0, 0.0, 0.0, 0.0, 200.0, 40.0].map(F)).collect();
    let (d, id) = only(&f, Kind::Mastering, &params);
    let got = render(&e, &d, id).unwrap().data.remove(0);
    assert!((got[800] - 0.6).abs() < 1e-3 && got[900] > ramp[900] + 0.01 && got[700] < ramp[700] - 0.01);
}

#[test]
fn film_grain_is_even_repeats_and_spares_black_and_white() {
    let e = engine(1 << 30);
    let flat = |name: &str, v: f32| file_of(name, [256, 256], vec![vec![v; 65536]; 3]);
    let spread = |p: &[f32]| {
        let mean = p.iter().sum::<f32>() / p.len() as f32;
        (mean, (p.iter().map(|v| (v - mean).powi(2)).sum::<f32>() / p.len() as f32).sqrt())
    };
    let grey = flat("grain", 0.5);
    let make = |f: &File, size: f32, rough: f32, color: usize, seed: f32| {
        let all = [
            ("amount", F(0.05)),
            ("shape", C(2)),
            ("size", F(size)),
            ("roughness", F(rough)),
            ("color", C(color)),
            ("seed", F(seed)),
        ];
        only(f, Kind::AddNoise, &all)
    };
    for (size, rough, color) in [(1.0, 0.0, 0), (2.0, 0.4, 0), (2.0, 1.0, 1), (4.0, 0.5, 1)] {
        let (d, id) = make(&grey, size, rough, color, 1.0);
        let got = render(&e, &d, id).unwrap();
        for p in &got.data {
            let (mean, s) = spread(p);
            // As much as asked for, whatever the grain is like.
            assert!((mean - 0.5).abs() < 0.004 && (s - 0.05).abs() < 0.006, "{size} {rough} {color}: {mean} {s}");
        }
        assert_eq!(got.data[0] == got.data[1], color == 0);
        assert_eq!(render(&e, &d, id).unwrap().data, got.data);
        let (d, id) = make(&grey, size, rough, color, 2.0);
        assert_ne!(render(&e, &d, id).unwrap().data, got.data);
    }
    // Larger grain: neighbors are more alike.
    let alike = |size: f32| {
        let (d, id) = make(&grey, size, 0.0, 0, 1.0);
        let p = render(&e, &d, id).unwrap().data.remove(0);
        (0..65535).map(|i| (p[i] - 0.5) * (p[i + 1] - 0.5)).sum::<f32>() / 65535.0 / 0.0025
    };
    let (small, large) = (alike(1.0), alike(4.0));
    assert!(small < 0.5 && large > 0.8, "{small} {large}");
    // A preview at half size is about as grainy as the full image made half as large.
    let (d, id) = make(&grey, 3.0, 0.3, 0, 1.0);
    let full = render(&e, &d, id).unwrap().data.remove(0);
    let half: Vec<f32> = (0..128 * 128)
        .map(|i| [0, 1, 256, 257].map(|k| full[i / 128 * 512 + i % 128 * 2 + k]).iter().sum::<f32>() / 4.0)
        .collect();
    let mut k = Cooker::new(&e.shared, Stop { cook: &|| false, load: &|_| false }, &|_, _, _| ());
    k.level = 1;
    let quick = k.render(&d, id).map_err(|f| format!("{f:?}")).unwrap().data.remove(0);
    let (a, b) = (spread(&half).1, spread(&quick).1);
    assert!((a / b - 1.0).abs() < 0.25, "half size {a}, preview {b}");
    for (name, v) in [("grain-black", 0.0), ("grain-white", 1.0)] {
        let f = flat(name, v);
        let (d, id) = make(&f, 2.0, 0.5, 1, 1.0);
        assert!(render(&e, &d, id).unwrap().data.iter().flatten().all(|x| *x == v), "{name}");
    }
}
