use peel::*;

#[test]
fn local_futures_stay_on_the_ui_thread_and_ignore_stale_wakes() {
    use std::{
        cell::{Cell, RefCell},
        rc::Rc,
        task::{Poll, Waker},
    };
    #[derive(Default)]
    struct Picker {
        polls: Rc<Cell<u32>>,
        ready: Rc<Cell<bool>>,
        wake: Rc<RefCell<Option<Waker>>>,
        results: usize,
    }
    impl App for Picker {
        type Action = u8;
        fn view(&self) -> View<u8> {
            button("picker", "Pick", 0)
        }
        fn update(&mut self, event: u8, cx: &mut Context<u8>) {
            match event {
                0 => {
                    let polls = self.polls.clone();
                    let wake = self.wake.clone();
                    let ready = self.ready.clone();
                    let ui = std::thread::current().id();
                    cx.local(
                        "picker",
                        std::future::poll_fn(move |cx| {
                            assert_eq!(std::thread::current().id(), ui);
                            polls.set(polls.get() + 1);
                            if ready.get() {
                                Poll::Ready(1)
                            } else {
                                *wake.borrow_mut() = Some(cx.waker().clone());
                                Poll::Pending
                            }
                        }),
                    );
                }
                1 => self.results += 1,
                _ => cx.cancel("picker"),
            }
        }
    }
    let mut ui = Session::new(Picker::default(), 390., 844.);
    ui.dispatch(0);
    ui.poll_local(|| {});
    let waker = ui.model().wake.borrow_mut().take().unwrap();
    ui.poll_local(|| {});
    assert_eq!(ui.model().polls.get(), 1);
    ui.dispatch(2);
    ui.dispatch(0);
    ui.poll_local(|| {});
    ui.model().ready.set(true);
    waker.wake();
    ui.poll_local(|| {});
    assert_eq!(ui.model().results, 0);
    let current = ui.model().wake.borrow_mut().take().unwrap();
    std::thread::spawn(move || current.wake()).join().unwrap();
    ui.poll_local(|| {});
    ui.poll_local(|| {});
    assert_eq!(ui.model().results, 1);
    assert_eq!(ui.model().polls.get(), 3);
}

#[test]
fn local_futures_coalesce_cross_thread_wakes_and_disarm_removed_jobs() {
    use std::{
        cell::RefCell,
        rc::Rc,
        sync::atomic::{AtomicUsize, Ordering::Relaxed},
        task::{Poll, Waker},
    };
    static POSTS: AtomicUsize = AtomicUsize::new(0);
    #[derive(Default)]
    struct Tasks {
        wakes: Rc<RefCell<Vec<Waker>>>,
        finished: u32,
    }
    impl App for Tasks {
        type Action = ();
        fn start(&mut self, cx: &mut Context<()>) {
            for id in 0..32 {
                let wakes = self.wakes.clone();
                let mut first = true;
                cx.local_for(
                    "request",
                    id,
                    std::future::poll_fn(move |cx| {
                        if std::mem::take(&mut first) {
                            wakes.borrow_mut().push(cx.waker().clone());
                            Poll::Pending
                        } else {
                            Poll::Ready(())
                        }
                    }),
                );
            }
        }
        fn update(&mut self, (): (), _: &mut Context<()>) {
            self.finished += 1;
        }
        fn view(&self) -> View<()> {
            button("active", "Next", ())
        }
    }
    let mut ui = Session::new(Tasks::default(), 800., 600.);
    let notify = || {
        POSTS.fetch_add(1, Relaxed);
    };
    ui.poll_local(notify);
    let wakes = ui.model().wakes.take();
    assert_eq!(wakes.len(), 32);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            for w in &wakes {
                w.wake_by_ref();
                w.wake_by_ref();
            }
        });
    });
    assert_eq!(POSTS.load(Relaxed), 1);
    ui.poll_local(notify);
    assert_eq!(ui.model().finished, 32);
    for w in wakes {
        w.wake();
    }
    assert_eq!(POSTS.load(Relaxed), 1);
}

#[test]
fn local_futures_yield_at_deadline_without_starving_siblings_or_polling_replacements() {
    use std::{
        sync::atomic::{AtomicUsize, Ordering::Relaxed},
        time::Instant,
    };
    static POSTS: AtomicUsize = AtomicUsize::new(0);
    struct Burst(Vec<u64>);
    impl App for Burst {
        type Action = u64;
        fn start(&mut self, cx: &mut Context<u64>) {
            for id in 0..4 {
                cx.local_for("request", id, std::future::ready(id));
            }
        }
        fn update(&mut self, id: u64, cx: &mut Context<u64>) {
            self.0.push(id);
            if id == 0 {
                cx.local_for("request", 1, std::future::ready(10));
            }
        }
        fn view(&self) -> View<u64> {
            button("next", "Next", 1)
        }
    }
    let mut ui = Session::new(Burst(vec![]), 800., 600.);
    for n in 1..=4 {
        ui.poll_local_until(Instant::now(), || {
            POSTS.fetch_add(1, Relaxed);
        });
        assert_eq!(ui.model().0.len(), n);
        assert_eq!(POSTS.load(Relaxed), n.min(3));
    }
    assert_eq!(ui.model().0, [0, 2, 3, 10]);
    ui.poll_local(|| panic!("idle"));
}

#[test]
fn local_futures_share_one_layout_per_poll_without_delaying_updates() {
    struct Replies {
        count: u64,
        seen: u64,
    }
    impl App for Replies {
        type Action = u64;
        fn start(&mut self, cx: &mut Context<u64>) {
            for id in 0..self.count {
                cx.local_for("reply", id, std::future::ready(id));
            }
        }
        fn update(&mut self, id: u64, cx: &mut Context<u64>) {
            self.seen |= 1 << id;
            cx.focus("active");
        }
        fn view(&self) -> View<u64> {
            button("active", self.seen.to_string(), 0)
        }
    }
    let mut ui = Session::new(Replies { count: 32, seen: 0 }, 800., 600.);
    let start = ui.revision();
    ui.poll_local(|| panic!("no pending work"));
    assert_eq!(ui.model().seen, u64::from(u32::MAX));
    assert_eq!(
        ui.node("active").unwrap().control.name(),
        u32::MAX.to_string()
    );
    assert_eq!(ui.take_focus(), Some("active"));
    assert_eq!(ui.revision() - start, 1);
    ui.poll_local(|| panic!("idle"));
    assert_eq!(ui.revision() - start, 1);
}

#[test]
fn local_futures_apply_cancellation_before_polling_the_next_sibling() {
    #[derive(Default)]
    struct Race(Vec<u64>);
    impl App for Race {
        type Action = u64;
        fn start(&mut self, cx: &mut Context<u64>) {
            for id in 0..2 {
                cx.local_for("task", id, std::future::ready(id));
            }
        }
        fn update(&mut self, id: u64, cx: &mut Context<u64>) {
            self.0.push(id);
            if id < 2 {
                cx.emit(2);
            } else {
                cx.cancel_local_for("task", 1 - self.0[0]);
            }
        }
        fn view(&self) -> View<u64> {
            button("result", self.0.len().to_string(), 0)
        }
    }
    let mut ui = Session::new(Race::default(), 800., 600.);
    ui.poll_local(|| panic!("losing task should be cancelled"));
    assert!(matches!(ui.model().0.as_slice(), [0 | 1, 2]));
    assert_eq!(ui.node("result").unwrap().control.name(), "2");
}
