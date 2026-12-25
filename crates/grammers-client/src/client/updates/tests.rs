use core::future::Future;

use super::*;

fn get_update_stream() -> UpdateStream {
    panic!()
}

#[test]
fn ensure_next_update_future_impls_send() {
    if false {
        // We just want it to type-check, not actually run.
        fn typeck(_: impl Future + Send) {}
        typeck(get_update_stream().next());
    }
}
