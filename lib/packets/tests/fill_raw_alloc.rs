mod common;

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

struct CountingAlloc;

static ALLOCATIONS: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCATIONS.fetch_add(1, Ordering::SeqCst);
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static GLOBAL: CountingAlloc = CountingAlloc;

#[test]
fn fill_raw_allocates_once() {
    let mut packet = (common::find("PacketZcNotifyMove").new)();
    let before = ALLOCATIONS.load(Ordering::SeqCst);
    packet.fill_raw();
    let allocations = ALLOCATIONS.load(Ordering::SeqCst) - before;
    assert_eq!(packet.raw().len(), 16);
    assert_eq!(allocations, 1);
}
