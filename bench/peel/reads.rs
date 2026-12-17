use peel::{Item, Rows};
use std::{
    cell::Cell,
    hint::black_box,
    rc::{Rc, Weak},
    time::Instant,
};

struct Source<T> {
    data: T,
    epoch: Rc<Cell<u64>>,
}
impl<T> Source<T> {
    fn new(data: T) -> Self {
        Self {
            data,
            epoch: Rc::new(Cell::new(0)),
        }
    }
    fn edit(&mut self) -> &mut T {
        self.epoch.set(self.epoch.get() + 1);
        &mut self.data
    }
}
#[derive(Default)]
struct Reads(Vec<(Weak<Cell<u64>>, u64)>);
impl Reads {
    fn read<'a, T>(&mut self, source: &'a Source<T>) -> &'a T {
        self.0
            .push((Rc::downgrade(&source.epoch), source.epoch.get()));
        &source.data
    }
    fn current(&self) -> bool {
        self.0
            .iter()
            .all(|(weak, at)| weak.upgrade().is_some_and(|v| v.get() == *at))
    }
}
struct Model {
    shelf: Source<usize>,
    lists: [Source<Vec<String>>; 2],
    filter: Source<&'static str>,
    draft: Source<u32>,
}
fn rows(items: &[String], filter: &str) -> Rows {
    Rows::new(
        items
            .iter()
            .enumerate()
            .filter(|(_, s)| s.contains(filter))
            .map(|(i, s)| {
                Item::new(i as u64, s.as_str())
                    .detail("Project")
                    .trailing("1h")
            }),
    )
    .expect("enumerated row IDs are unique")
}
impl Model {
    fn tracked(&self, r: &mut Reads) -> Rows {
        r.0.clear();
        let i = *r.read(&self.shelf);
        rows(r.read(&self.lists[i]), r.read(&self.filter))
    }
    fn compute(&self) -> Rows {
        rows(&self.lists[self.shelf.data].data, self.filter.data)
    }
    fn change(&mut self, i: usize) -> bool {
        match i % 16 {
            0 => {
                *self.shelf.edit() ^= 1;
                true
            }
            1 => {
                self.lists[1 - self.shelf.data].edit().rotate_left(1);
                false
            }
            2 => {
                let q = if self.filter.data.is_empty() {
                    "quartz"
                } else {
                    ""
                };
                *self.filter.edit() = q;
                true
            }
            3 => {
                self.lists[self.shelf.data].edit().rotate_left(1);
                true
            }
            _ => {
                *self.draft.edit() += 1;
                false
            }
        }
    }
}
const EAGER: u8 = 0;
const MANUAL_INVALIDATION: u8 = 1;
const TRACKED_READS: u8 = 2;

fn trial<const MODE: u8>(titles: &[String]) {
    let mut model = Model {
        shelf: Source::new(0),
        lists: [
            Source::new(titles.to_vec()),
            Source::new(titles.iter().cloned().rev().collect()),
        ],
        filter: Source::new(""),
        draft: Source::new(0),
    };
    let mut deps = Reads::default();
    let mut snapshot = model.tracked(&mut deps);
    let mut samples = [Vec::with_capacity(832), Vec::with_capacity(192)];
    let mut rebuilds = 0;
    for i in 0..1040 {
        let dirty = black_box(model.change(i));
        let start = Instant::now();
        if MODE == EAGER
            || (MODE == MANUAL_INVALIDATION && dirty)
            || (MODE == TRACKED_READS && !deps.current())
        {
            snapshot = if MODE == TRACKED_READS {
                model.tracked(&mut deps)
            } else {
                model.compute()
            };
            if i >= 16 {
                rebuilds += 1;
            }
        }
        let visible = black_box(snapshot.clone());
        let elapsed = start.elapsed().as_nanos();
        let expected = model.lists[model.shelf.data]
            .data
            .iter()
            .enumerate()
            .filter(|(_, s)| s.contains(model.filter.data))
            .map(|(i, s)| (i as u64, s.as_str()));
        assert!(visible
            .items()
            .iter()
            .map(|v| (v.id, v.label.as_ref()))
            .eq(expected));
        if i >= 16 {
            samples[dirty as usize].push(elapsed);
        }
    }
    assert_eq!(rebuilds, if MODE == EAGER { 1024 } else { 192 });
    for sample in &mut samples {
        sample.sort_unstable()
    }
    let p95 = |v: &[u128]| v[(v.len() * 95).div_ceil(100) - 1];
    println!(
        "{},{MODE},{rebuilds},{},{}",
        titles.len(),
        p95(&samples[0]),
        p95(&samples[1])
    );
}

fn main() {
    let inputs: Vec<_> = std::env::args().skip(1).collect();
    assert!(
        !inputs.is_empty(),
        "pass one file per scale with one title per line"
    );
    println!("rows,mode,rebuilds,unrelated_ns_p95,related_ns_p95");
    for file in inputs {
        let input = std::fs::read_to_string(file).expect("read synthetic titles");
        let titles: Vec<String> = input.lines().map(String::from).collect();
        assert_eq!(titles.iter().filter(|s| s.contains("quartz")).count(), 1);
        for i in 0..3 {
            for j in 0..3 {
                match (i + j) % 3 {
                    0 => trial::<EAGER>(&titles),
                    1 => trial::<MANUAL_INVALIDATION>(&titles),
                    _ => trial::<TRACKED_READS>(&titles),
                }
            }
        }
    }
}
