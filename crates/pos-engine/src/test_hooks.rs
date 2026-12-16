//! Points where an engine test runs its own code between two steps of a
//! command (feature `test-hooks`, turned on by the test harness only; no
//! shipped build has this module). A hook is per thread and runs once.

use std::cell::RefCell;

type Hook = Box<dyn FnOnce()>;

thread_local! {
    static MENU_BEFORE_WRITE: RefCell<Option<Hook>> = const { RefCell::new(None) };
}

/// Run `hook` once, on this thread, when the menu editor's next save has
/// read and merged the entry and is about to write it.
pub fn on_menu_before_write(hook: impl FnOnce() + 'static) {
    MENU_BEFORE_WRITE.with(|h| *h.borrow_mut() = Some(Box::new(hook)));
}

pub(crate) fn menu_before_write() {
    if let Some(hook) = MENU_BEFORE_WRITE.with(|h| h.borrow_mut().take()) {
        hook();
    }
}
