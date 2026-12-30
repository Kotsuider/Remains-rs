//! ByteArray.writeObject subset used by World.saveToObj. Arrays have both
//! named and dense entries. Bound all allocations, including reference expansion.
use std::{
    collections::BTreeMap,
    ops::{Index, IndexMut},
};
type Fields = BTreeMap<String, Val>;
#[derive(Clone, Debug, Default)]
pub enum Val {
    #[default]
    Null,
    Undefined,
    Bool(bool),
    Num(f64),
    Text(String),
    Object(Fields),
    Array(Fields, Vec<Val>),
}
use Val::*;
pub fn array() -> Val {
    Array(Fields::new(), vec![])
}
pub fn list(values: impl IntoIterator<Item = Val>) -> Val {
    Array(Fields::new(), values.into_iter().collect())
}
pub fn obj() -> Val {
    Object(Fields::new())
}
impl Index<&str> for Val {
    type Output = Val;
    fn index(&self, k: &str) -> &Val {
        match self {
            Object(m) | Array(m, _) => m.get(k),
            _ => None,
        }
        .unwrap_or(&Null)
    }
}
impl IndexMut<&str> for Val {
    fn index_mut(&mut self, k: &str) -> &mut Val {
        if !matches!(self, Object(_) | Array(..)) {
            *self = obj()
        }
        match self {
            Object(m) | Array(m, _) => m.entry(k.into()).or_default(),
            _ => unreachable!(),
        }
    }
}
impl Val {
    pub fn fields(&self) -> impl Iterator<Item = (&String, &Val)> {
        match self {
            Object(m) | Array(m, _) => Some(m),
            _ => None,
        }
        .into_iter()
        .flatten()
    }
    pub fn rows(&self) -> &[Val] {
        if let Array(_, a) = self { a } else { &[] }
    }
    pub fn text(&self) -> &str {
        if let Text(s) = self { s } else { "" }
    }
    pub fn num(&self) -> f64 {
        match self {
            Num(n) if n.is_finite() => *n,
            Bool(true) => 1.,
            _ => 0.,
        }
    }
    pub fn flag(&self) -> bool {
        self.num() != 0.
    }
    pub fn ensure_array(&mut self) {
        if !matches!(self, Array(..)) {
            *self = array()
        }
    }
    fn write(&self, b: &mut Vec<u8>) {
        fn uint(n: usize, b: &mut Vec<u8>) {
            if n >= 1 << 21 {
                b.extend([
                    (n >> 22) as u8 | 128,
                    (n >> 15) as u8 | 128,
                    (n >> 8) as u8 | 128,
                    n as u8,
                ]);
                return;
            }
            if n >= 1 << 14 {
                b.push((n >> 14) as u8 | 128)
            }
            if n >= 128 {
                b.push((n >> 7) as u8 | 128)
            }
            b.push(n as u8 & 127);
        }
        fn string(s: &str, b: &mut Vec<u8>) {
            uint(2 * s.len() + 1, b);
            b.extend(s.as_bytes())
        }
        match self {
            Undefined => b.push(0),
            Null => b.push(1),
            Bool(v) => b.push(2 + *v as u8),
            Num(n) if n.fract() == 0. && (-268435456.0..268435456.0).contains(n) => {
                b.push(4);
                uint((*n as i32 as usize) & 0x1fffffff, b)
            }
            Num(n) => {
                b.push(5);
                b.extend(n.to_be_bytes())
            }
            Text(s) => {
                b.push(6);
                string(s, b)
            }
            Object(m) | Array(m, _) => {
                if let Array(_, a) = self {
                    b.push(9);
                    uint(2 * a.len() + 1, b)
                } else {
                    b.extend([10, 11, 1])
                }
                for (k, v) in m {
                    string(k, b);
                    v.write(b)
                }
                b.push(1);
                for v in self.rows() {
                    v.write(b)
                }
            }
        }
    }
    pub fn bytes(&self) -> Vec<u8> {
        let mut b = vec![];
        self.write(&mut b);
        b
    }
}
struct Reader<'a> {
    data: &'a [u8],
    strings: Vec<String>,
    traits: Vec<bool>,
    objects: Vec<Option<(Val, usize)>>,
    budget: usize,
}
impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let (a, b) = self.data.split_at_checked(n)?;
        self.data = b;
        Some(a)
    }
    fn uint(&mut self) -> Option<usize> {
        let mut n = 0;
        for _ in 0..3 {
            let x = self.take(1)?[0] as usize;
            n = n * 128 + (x & 127);
            if x < 128 {
                return Some(n);
            }
        }
        Some(n * 256 + self.take(1)?[0] as usize)
    }
    fn string(&mut self) -> Option<String> {
        let h = self.uint()?;
        if h == 1 {
            return Some(String::new());
        }
        if h & 1 == 0 {
            let s = self.strings.get(h >> 1)?;
            self.budget = self.budget.checked_sub(s.len())?;
            return Some(s.clone());
        }
        self.budget = self.budget.checked_sub(h >> 1)?;
        let s = std::str::from_utf8(self.take(h >> 1)?).ok()?.to_owned();
        self.strings.push(s.clone());
        Some(s)
    }
    fn value(&mut self, depth: usize) -> Option<Val> {
        if depth > 20 {
            return None;
        }
        let before = self.budget;
        self.budget = self.budget.checked_sub(128)?;
        let tag = self.take(1)?[0];
        Some(match tag {
            0 => Undefined,
            1 => Null,
            2 | 3 => Bool(tag == 3),
            4 => Num(((self.uint()? as i32) << 3 >> 3) as f64),
            5 => Num(f64::from_be_bytes(self.take(8)?.try_into().ok()?)),
            6 => Text(self.string()?),
            9 | 10 => {
                let h = self.uint()?;
                if h & 1 == 0 {
                    let (v, size) = self.objects.get(h >> 1)?.as_ref()?;
                    self.budget = self.budget.checked_sub(*size)?;
                    return Some(v.clone());
                }
                let index = self.objects.len();
                self.objects.push(None);
                let named = if tag == 9 {
                    true
                } else if h & 2 == 0 {
                    *self.traits.get(h >> 2)?
                } else {
                    // Only anonymous objects, no externalizable classes or sealed fields.
                    if !matches!(h, 3 | 11) || !self.string()?.is_empty() {
                        return None;
                    }
                    self.traits.push(h == 11);
                    h == 11
                };
                let mut m = Fields::new();
                if named {
                    loop {
                        let k = self.string()?;
                        if k.is_empty() {
                            break;
                        }
                        m.insert(k, self.value(depth + 1)?);
                    }
                }
                let v = if tag == 9 {
                    let mut a = vec![];
                    for _ in 0..h >> 1 {
                        a.push(self.value(depth + 1)?)
                    }
                    Array(m, a)
                } else {
                    Object(m)
                };
                self.objects[index] = Some((v.clone(), before - self.budget));
                v
            }
            _ => return None,
        })
    }
}
pub fn decode(data: &[u8]) -> Option<Val> {
    let mut r = Reader {
        data,
        strings: vec![],
        objects: vec![],
        traits: vec![],
        budget: 8 * 1024 * 1024,
    };
    let v = r.value(0)?;
    r.data.is_empty().then_some(v)
}
