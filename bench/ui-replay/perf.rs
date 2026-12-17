use peel::edit::{EditCore, EditKind};
use peel::{column, document, input, App, Context, Heights, Input, Session, TextBuffer, View};
use std::alloc::{GlobalAlloc, Layout, System};
use std::hint::black_box;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::time::{Duration, Instant};

struct Counting;
static CALLS: AtomicUsize = AtomicUsize::new(0);

#[global_allocator]
static ALLOCATOR: Counting = Counting;

// SAFETY: Every request is forwarded unchanged to System. Atomic increments cannot allocate.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        CALLS.fetch_add(1, Relaxed);
        // SAFETY: The caller supplied a valid nonempty layout.
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        CALLS.fetch_add(1, Relaxed);
        // SAFETY: The caller supplied a valid nonempty layout.
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        CALLS.fetch_add(1, Relaxed);
        // SAFETY: System owns the original allocation and receives its layout and requested size.
        unsafe { System.realloc(ptr, layout, size) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: System owns this allocation with the supplied layout.
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[derive(Default)]
struct Chat {
    draft: String,
    reply: TextBuffer,
}

#[derive(Clone)]
enum Action {
    Draft(String),
    Chunk(&'static str),
}

impl App for Chat {
    type Action = Action;

    fn view(&self) -> View<Action> {
        column([
            document("reply", "Reply", self.reply.snapshot()),
            input("draft", "Message", &self.draft, Action::Draft),
        ])
    }

    fn update(&mut self, action: Action, _: &mut Context<Action>) {
        match action {
            Action::Draft(text) => self.draft = text,
            Action::Chunk(text) => self.reply.push(text),
        }
    }
}

fn launch() -> Session<Chat> {
    let mut chat = Chat::default();
    chat.reply
        .push(&"Earlier reply with a link and code.\n".repeat(128));
    Session::new(chat, 980., 720.)
}

fn measure(name: &str, mut workload: impl FnMut()) {
    workload();
    let before = CALLS.load(Relaxed);
    let start = Instant::now();
    workload();
    let elapsed = start.elapsed();
    let calls = CALLS.load(Relaxed) - before;
    println!("{name} {} {calls}", elapsed.as_nanos());
}

fn main() {
    let seed = std::env::args().nth(1).as_deref() == Some("--seed-slowdown");
    measure("launch", || {
        for _ in 0..512 {
            let ui = black_box(launch());
            assert!(ui.node("draft").is_some() && ui.node("reply").is_some());
        }
    });

    let mut ui = launch();
    measure("editing", || {
        let mut editor = EditCore::new("Review the draft");
        for i in 0..1024 {
            let text = if i % 2 == 0 { "🦀" } else { "é" };
            assert!(editor.replace(7..7, text, EditKind::Other).is_some());
            assert!(ui.input("draft", Input::Edit(editor.text.clone())));
        }
        assert_eq!(ui.model().draft.len(), 16 + 3072);
        if seed {
            std::thread::sleep(Duration::from_millis(50));
        }
    });

    let heights = Heights::new((0..10_000).map(|i| 28 + i % 97));
    measure("scrolling", || {
        for row in (0..10_000).cycle().take(65_536) {
            let visible = heights.visible(black_box(heights.top(row)), 720);
            assert_eq!(visible.start, row);
            black_box(visible);
        }
    });

    measure("streaming", || {
        let mut thread = launch();
        let before = thread.model().reply.snapshot().byte_len();
        let chunk = "Next reply token… ";
        for _ in 0..1024 {
            thread.dispatch(Action::Chunk(black_box(chunk)));
        }
        assert_eq!(
            thread.model().reply.snapshot().byte_len(),
            before + 1024 * chunk.len()
        );
    });
}
