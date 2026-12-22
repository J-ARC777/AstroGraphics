//! Resample: another size.
use crate::nodes::prelude::*;

pub const NODE: Spec = Spec {
    name: "RESAMPLE",
    group: "GEOMETRY",
    about: "Makes the image larger or smaller, down to a few pixels. Area averages what each new pixel covers, \
            for clean blocks; Nearest keeps them sharp on the way up again.",
    words: "geometry resize scale bin",
    inputs: &[Ty::Image],
    params: &[dark("scale", 0.001, 4.0, 0.5, 3), choice("sampling", SAMPLING)],
    work: Work::Geometry(warp),
    ..OP
};

/// The scale that this node uses for an image of a size: its own, or the largest that the GPU can hold.
pub fn scale(n: &Node, from: [u32; 2]) -> f32 {
    n.float(0).min(largest(from))
}

/// The largest scale whose result the GPU can hold, to 3 decimals.
pub fn largest(from: [u32; 2]) -> f32 {
    let long = from[0].max(from[1]).max(1) as f32;
    ((gpu_limit() as f32 / long * 1000.0).floor() / 1000.0).min(4.0)
}

/// What the node says when its scale is too large for the image.
pub fn note(n: &Node, from: [u32; 2]) -> Option<String> {
    let most = largest(from);
    (n.float(0) > most)
        .then(|| format!("Largest {most} for this image (GPU limit {} px). It cooks at that.", gpu_limit()))
}

fn warp(n: &Node, from: [u32; 2]) -> Warp {
    let s = scale(n, from);
    let size = from.map(|v| ((v as f32 * s).round() as u32).clamp(1, gpu_limit()));
    let step = [0, 1].map(|i| from[i] as f32 / size[i] as f32);
    Warp { size, m: [[step[0], 0.0], [0.0, step[1]]], t: [0.0; 2], sampling: n.choice(1) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_result_never_passes_the_gpu_limit() {
        let mut n = Node::new(Kind::Resample, String::new(), Default::default());
        n.params[0] = Value::Float(4.0);
        let limit = gpu_limit();
        let from = [limit / 2 + 1000, limit / 3];
        let w = warp(&n, from);
        assert!(w.size[0] <= limit && w.size[0] > limit - 20, "{:?} of {limit}", w.size);
        assert!(note(&n, from).is_some_and(|t| t.contains(&limit.to_string())));
        // A small image keeps its scale and says nothing.
        assert_eq!((warp(&n, [100, 50]).size, note(&n, [100, 50])), ([400, 200], None));
    }
}
