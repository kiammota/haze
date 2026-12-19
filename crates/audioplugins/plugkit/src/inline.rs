//! Shared state exported by a linked plugin while the host constructs its instance.

use std::any::Any;
use std::cell::RefCell;
use std::sync::Arc;

pub type InlineState = Arc<dyn Any + Send + Sync>;

thread_local! {
    static CAPTURES: RefCell<Vec<Option<InlineState>>> = const { RefCell::new(Vec::new()) };
}

/// Runs a linked plugin constructor and returns the state it explicitly registered.
/// Nested constructors have their own capture slot.
pub fn capture<R>(create: impl FnOnce() -> R) -> (R, Option<InlineState>) {
    struct Guard;
    impl Drop for Guard {
        fn drop(&mut self) {
            CAPTURES.with(|slots| { slots.borrow_mut().pop(); });
        }
    }
    CAPTURES.with(|slots| slots.borrow_mut().push(None));
    let guard = Guard;
    let result = create();
    let state = CAPTURES.with(|slots| slots.borrow_mut().last_mut().and_then(Option::take));
    drop(guard);
    (result, state)
}

/// Registers shared editor state only when the host is constructing a linked instance.
pub fn register<T: Any + Send + Sync>(state: impl FnOnce() -> T) {
    CAPTURES.with(|slots| {
        if let Some(slot) = slots.borrow_mut().last_mut() {
            *slot = Some(Arc::new(state()));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nested_captures_keep_their_own_state() {
        let (_, outer) = capture(|| {
            register(|| 42u32);
            let (_, inner) = capture(|| register(|| "inner"));
            assert_eq!(inner.unwrap().downcast_ref::<&str>(), Some(&"inner"));
        });
        assert_eq!(outer.unwrap().downcast_ref::<u32>(), Some(&42));
    }

    #[test]
    fn captures_are_released_after_a_panicking_constructor() {
        let _ = std::panic::catch_unwind(|| capture(|| panic!("construction failed")));
        let (_, state) = capture(|| ());
        assert!(state.is_none());
        register(|| -> u32 { panic!("no active capture must not construct state") });
    }
}
