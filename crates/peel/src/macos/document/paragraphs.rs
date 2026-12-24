use super::{snippets, TextSnapshot};
use objc2_app_kit::NSTextStorage;

pub(in crate::macos) fn fit_paragraphs(storage: &NSTextStorage, next: &TextSnapshot, from: usize) {
    if from >= storage.length() {
        return;
    }
    let Some(container) = storage
        .layoutManagers()
        .firstObject()
        .and_then(|manager| manager.textContainers().firstObject())
    else {
        return;
    };
    let width = container.size().width - 2. * container.lineFragmentPadding();
    crate::macos::decoration::fit(storage, from, width);
    crate::macos::decoration::trailing::fit(storage, from, width);
    if next.has_snippets() {
        snippets::fit_snippets(storage, next, from, width);
    }
}
