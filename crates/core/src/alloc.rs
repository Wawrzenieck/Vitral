//! Alocador que conta a memória de heap usada pelo próprio código Rust.
//!
//! O executável declara:
//! ```ignore
//! #[global_allocator]
//! static ALLOC: vitral_core::alloc::CountingAlloc = vitral_core::alloc::CountingAlloc;
//! ```
//! O custo é um contador atômico por alocação. A divisão por módulo vem numa fase
//! posterior (cada módulo com o seu próprio heap), quando houver módulos de verdade.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

static CURRENT: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);
static LIVE_ALLOCS: AtomicUsize = AtomicUsize::new(0);

pub struct CountingAlloc;

#[inline]
fn add(size: usize) {
    let now = CURRENT.fetch_add(size, Relaxed) + size;
    LIVE_ALLOCS.fetch_add(1, Relaxed);
    let mut peak = PEAK.load(Relaxed);
    while now > peak {
        match PEAK.compare_exchange_weak(peak, now, Relaxed, Relaxed) {
            Ok(_) => break,
            Err(p) => peak = p,
        }
    }
}

#[inline]
fn sub(size: usize) {
    CURRENT.fetch_sub(size, Relaxed);
    LIVE_ALLOCS.fetch_sub(1, Relaxed);
}

unsafe impl GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let p = unsafe { System.alloc(layout) };
        if !p.is_null() {
            add(layout.size());
        }
        p
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let p = unsafe { System.alloc_zeroed(layout) };
        if !p.is_null() {
            add(layout.size());
        }
        p
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) };
        sub(layout.size());
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let p = unsafe { System.realloc(ptr, layout, new_size) };
        if !p.is_null() {
            CURRENT.fetch_sub(layout.size(), Relaxed);
            LIVE_ALLOCS.fetch_sub(1, Relaxed);
            add(new_size);
        }
        p
    }
}

/// Bytes de heap Rust em uso agora.
pub fn heap_current() -> usize {
    CURRENT.load(Relaxed)
}

/// Maior valor de heap Rust já visto.
pub fn heap_peak() -> usize {
    PEAK.load(Relaxed)
}

/// Quantidade de alocações vivas.
pub fn live_allocations() -> usize {
    LIVE_ALLOCS.load(Relaxed)
}
