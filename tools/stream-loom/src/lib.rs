//! Compile the production slot against Loom's scheduler-aware mutex.
#[cfg(test)]
use loom::sync::Mutex;
#[cfg(test)]
#[path = "../../../crates/bruhs-stream/src/slot.rs"]
mod slot;

#[test]
fn racing_emitters_and_consumer_preserve_each_item_exactly_once() {
    use loom::{sync::Arc, thread};
    loom::model(|| {
        let slot = Arc::new(slot::Slot(Mutex::new(None)));
        let send = |value| {
            let slot = Arc::clone(&slot);
            thread::spawn(move || slot.put(value))
        };
        let a = send(1);
        let b = send(2);
        let taken = slot.take();
        let rejected = [a.join().unwrap(), b.join().unwrap()];
        let remaining = slot.take();
        let mut items: Vec<_> = [taken, remaining]
            .into_iter()
            .chain(rejected)
            .flatten()
            .collect();
        items.sort_unstable();
        assert_eq!(items, [1, 2]);
        assert!(remaining.is_some() || taken.is_some());
        assert!(slot.take().is_none());
    });
}
