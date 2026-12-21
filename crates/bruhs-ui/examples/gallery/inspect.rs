use peel::*;
use std::{cell::RefCell, time::Instant};

#[derive(Default)]
pub(crate) struct Inspector {
    index: usize,
    last: RefCell<Vec<(Key, Rect)>>,
}

struct Layout<A>(RefCell<Option<View<A>>>);

impl<A: Clone + Send + 'static> App for Layout<A> {
    type Action = A;
    fn view(&self) -> View<A> {
        self.0.take().expect("single layout")
    }
    fn update(&mut self, _: A, _: &mut Context<A>) {}
}

impl Inspector {
    pub fn step(&mut self, next: bool) {
        let len = self.last.borrow().len().max(1);
        self.index = (self.index + if next { 1 } else { len - 1 }) % len;
    }

    pub fn show<A: Clone + Send + 'static>(
        &self,
        bounds: Rect,
        build: impl Fn() -> View<A>,
        previous: A,
        next: A,
    ) -> View<A> {
        let started = Instant::now();
        let ui = Session::new(
            Layout(RefCell::new(Some(build()))),
            bounds.width,
            bounds.height,
        );
        let elapsed = started.elapsed().as_secs_f64() * 1000.;
        let nodes = ui.nodes();
        let index = self.index % nodes.len().max(1);
        let mut last = self.last.borrow_mut();
        let moved = nodes
            .iter()
            .filter(|n| !last.contains(&(n.key, n.bounds)))
            .count();
        last.clear();
        last.extend(nodes.iter().map(|n| (n.key, n.bounds)));
        let info = nodes.get(index).map_or_else(|| "No controls".into(), |n| {
            let r = n.bounds;
            format!("{}/{}   {}   {:?}   x {:.0}  y {:.0}   {:.0} × {:.0}    {} moved/new    {:.2} ms layout",
                index+1,nodes.len(),n.key,n.control.role(),r.x,r.y,r.width,r.height,moved,elapsed)
        });
        column([
            build(),
            row([
                button("inspect-prev", "‹", previous)
                    .width(38)
                    .accessibility("Previous control"),
                label("inspect-info", info),
                button("inspect-next", "›", next)
                    .width(38)
                    .accessibility("Next control"),
            ])
            .gap(6)
            .padding(6)
            .height(44),
        ])
        .gap(0)
    }
}
