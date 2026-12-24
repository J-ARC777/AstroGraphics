//! Looks: named sets of a node's numbers. Some come with a node, in its [`Spec`](crate::application::spec::Spec),
//! and the user saves others, which are then there in every project. A project holds only the numbers, so it looks
//! the same on a computer that does not have the look.
use std::path::{Path, PathBuf};

use crate::application::graph::doc::{Kind, Node, Value};
use crate::application::params::ParamKind;

/// One that comes with a node: its name, and all numbers of the node in their order.
pub type Look = (&'static str, &'static [f32]);

/// The name when the numbers belong to no look.
pub const CUSTOM: &str = "Custom";

/// One of the user.
#[derive(Clone, PartialEq, Debug)]
pub struct Saved {
    pub name: String,
    values: Vec<(String, f32)>,
}

/// Those of the user, in a text file for each kind of node.
pub struct Looks {
    folder: PathBuf,
    all: Vec<(Kind, Vec<Saved>)>,
}

fn same(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

/// The places of the numbers of a node.
fn numbers(n: &Node) -> impl Iterator<Item = usize> + '_ {
    (0..n.params.len()).filter(|i| matches!(n.params[*i], Value::Float(_)))
}

/// The name as it can be saved, or what is wrong with it.
pub fn checked(kind: Kind, name: &str) -> Result<&str, String> {
    let name = name.trim();
    if name.is_empty() {
        Err("a look needs a name".into())
    } else if name.contains([':', '"']) || name.chars().any(char::is_control) || name.chars().count() > 40 {
        Err("the name of a look has up to 40 characters, without : and \"".into())
    } else if same(name, CUSTOM) || kind.spec().looks.iter().any(|l| same(l.0, name)) {
        Err(format!("{name} comes with the node; choose another name"))
    } else {
        Ok(name)
    }
}

impl Looks {
    pub fn new(folder: PathBuf) -> Self {
        let mut s = Self { folder, all: vec![] };
        for kind in crate::nodes::KINDS.into_iter().filter(|k| !k.spec().looks.is_empty()) {
            let mut saved = read(&s.file(kind)).unwrap_or_default();
            saved.iter_mut().for_each(|l| renew(kind, &mut l.values));
            s.all.push((kind, saved));
        }
        s
    }

    fn file(&self, kind: Kind) -> PathBuf {
        self.folder.join(format!("{}.txt", kind.id()))
    }

    pub fn saved(&self, kind: Kind) -> &[Saved] {
        self.all.iter().find(|a| a.0 == kind).map_or(&[], |a| &a.1)
    }

    /// The names for a node: those that come with it, then the user's.
    pub fn names(&self, kind: Kind) -> Vec<&str> {
        let own = kind.spec().looks.iter().map(|l| l.0);
        own.chain(self.saved(kind).iter().map(|s| s.name.as_str())).collect()
    }

    /// What a look sets on a node. Numbers that a data node drives stay.
    pub fn values(&self, n: &Node, name: &str) -> Option<Vec<(usize, f32)>> {
        let fit = |i: usize, v: f32| match n.param(i).kind {
            ParamKind::Float { min, max, .. } => (i, v.clamp(min, max)),
            _ => (i, v),
        };
        let all: Vec<_> = if let Some(l) = n.kind.spec().looks.iter().find(|l| same(l.0, name)) {
            numbers(n).zip(l.1).map(|(i, v)| fit(i, *v)).collect()
        } else {
            let s = self.saved(n.kind).iter().find(|s| same(&s.name, name))?;
            let of = |i: usize| match (s.values.iter().find(|v| v.0 == n.param(i).name), n.param(i).default()) {
                (Some(v), _) => fit(i, v.1),
                (None, Value::Float(v)) => (i, v), // newer than the look
                _ => (i, 0.0),
            };
            numbers(n).map(of).collect()
        };
        Some(all.into_iter().filter(|(i, _)| n.bound(*i).is_none()).collect())
    }

    /// The look that a node has now.
    pub fn of(&self, n: &Node) -> Option<&str> {
        let fits = |name: &&str| {
            let values = self.values(n, name).unwrap_or_default();
            values.iter().all(|(i, v)| (n.float(*i) - v).abs() < 1e-5)
        };
        self.names(n.kind).into_iter().find(fits)
    }

    /// Keeps the numbers of a node under a name. What had this name before is replaced.
    pub fn save(&mut self, n: &Node, name: &str) -> Result<(), String> {
        let name = checked(n.kind, name)?.to_owned();
        let values = numbers(n).map(|i| (n.param(i).name.to_owned(), n.float(i))).collect();
        self.change(n.kind, |all| {
            all.retain(|s| !same(&s.name, &name));
            all.push(Saved { name, values });
            all.sort_by_key(|s| s.name.to_lowercase());
        })
    }

    pub fn remove(&mut self, kind: Kind, name: &str) -> Result<(), String> {
        self.change(kind, |all| all.retain(|s| !same(&s.name, name)))
    }

    fn change(&mut self, kind: Kind, f: impl FnOnce(&mut Vec<Saved>)) -> Result<(), String> {
        let file = self.file(kind);
        let i = self.all.iter().position(|a| a.0 == kind).ok_or_else(|| format!("{} has no looks", kind.name()))?;
        // Another window may have saved some since.
        let mut all = read(&file)?;
        all.iter_mut().for_each(|l| renew(kind, &mut l.values));
        f(&mut all);
        let line = |s: &Saved| {
            let values: String = s.values.iter().map(|(p, v)| format!(" {p} {v}")).collect();
            format!("{}:{values}\n", s.name)
        };
        let text: String = all.iter().map(line).collect();
        (std::fs::create_dir_all(&self.folder).and_then(|_| std::fs::write(&file, text)))
            .map_err(|e| format!("{}: {e}", file.display()))?;
        self.all[i].1 = all;
        Ok(())
    }
}

/// Turns the numbers of an older look into those of today. The split of Image Mastering went both ways.
fn renew(kind: Kind, values: &mut Vec<(String, f32)>) {
    if kind == Kind::Mastering
        && let Some(i) = values.iter().position(|v| v.0 == "split")
    {
        let split = values.remove(i).1;
        let hues = if split < 0.0 { [40.0, 200.0] } else { [200.0, 40.0] };
        let new = [("split_tone", split.abs()), ("shadow_hue", hues[0]), ("light_hue", hues[1])];
        values.extend(new.map(|(n, v)| (n.to_owned(), v)));
    }
}

/// Lines like `My look: contrast 0.1 lift 0.02`. Others are left out.
fn read(file: &Path) -> Result<Vec<Saved>, String> {
    let text = match std::fs::read_to_string(file) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(format!("{}: {e}", file.display())),
    };
    let one = |line: &str| {
        let (name, rest) = line.split_once(':')?;
        let words: Vec<&str> = rest.split_whitespace().collect();
        let value = |w: &[&str]| Some((w[0].to_owned(), w.get(1)?.parse::<f32>().ok().filter(|v| v.is_finite())?));
        let values = words.chunks(2).map(value).collect::<Option<Vec<_>>>()?;
        let name = name.trim().to_owned();
        (!name.is_empty()).then_some(Saved { name, values })
    };
    Ok(text.lines().filter_map(one).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn looks_are_kept_and_found_again() {
        for k in crate::nodes::KINDS {
            let n = Node::new(k, "X".into(), Default::default());
            for l in k.spec().looks {
                assert_eq!(l.1.len(), numbers(&n).count(), "{} {}", k.name(), l.0);
                for (i, v) in numbers(&n).zip(l.1) {
                    assert!(n.param(i).check(&Value::Float(*v)).is_ok(), "{} {} {}", k.name(), l.0, n.param(i).name);
                }
            }
        }
        let dir = std::env::temp_dir().join(format!("astrographics-looks-{}", std::process::id()));
        let mut looks = Looks::new(dir.clone());
        let mut n = Node::new(Kind::Mastering, "M".into(), Default::default());
        let first = looks.names(n.kind).len();
        assert!(looks.of(&n).is_some(), "a new node has a look");
        n.params[0] = Value::Float(0.0123);
        assert_eq!(looks.of(&n), None);
        for bad in ["", "a:b", "custom", looks.names(n.kind)[1].to_uppercase().as_str()] {
            assert!(checked(n.kind, bad).is_err(), "{bad}");
        }
        looks.save(&n, " My sky 2 ").unwrap();
        assert_eq!(looks.of(&n), Some("My sky 2"));
        // Another window has it after a start, and both keep what the other saved.
        let mut other = Looks::new(dir.clone());
        assert_eq!((other.of(&n), other.names(n.kind).len()), (Some("My sky 2"), first + 1));
        let mut m = n.clone();
        m.params[0] = Value::Float(0.05);
        other.save(&m, "B").unwrap();
        looks.save(&m, "my SKY 2").unwrap();
        assert_eq!((looks.names(n.kind).len(), looks.saved(n.kind)[1].name.as_str()), (first + 2, "my SKY 2"));
        assert_eq!(looks.values(&n, "my sky 2").unwrap()[0], (0, 0.05));
        looks.remove(n.kind, "B").unwrap();
        assert!(looks.values(&n, "B").is_none() && looks.save(&Node::new(Kind::Blur, "B".into(), n.pos), "x").is_err());
        // A line by hand, with a number too large and others missing.
        std::fs::write(
            dir.join(format!("{}.txt", n.kind.id())),
            "nonsense\nHand: contrast 9 split -0.4\nBad: contrast x\n",
        )
        .unwrap();
        let looks = Looks::new(dir.clone());
        assert_eq!(looks.saved(n.kind).len(), 1);
        let hand = looks.values(&n, "hand").unwrap();
        assert_eq!((hand[1], &hand[6..]), ((1, 0.35), &[(6, 0.4), (7, 40.0), (8, 200.0)][..]));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
