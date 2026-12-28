// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Best-effort process-heap maintenance. This is deliberately callable only from a
//! non-real-time maintenance path; it may enter the OS allocator.

/// Return unused allocator pages to the OS where the platform allocator supports it.
pub fn trim_process_allocator() {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::System::Memory::{GetProcessHeap, HeapCompact, HEAP_NO_SERIALIZE};
        use windows_sys::Win32::System::Threading::{GetCurrentProcess, SetProcessWorkingSetSize};

        let heap = GetProcessHeap();
        if !heap.is_null() {
            let _ = HeapCompact(heap, HEAP_NO_SERIALIZE);
        }
        let process = GetCurrentProcess();
        let _ = SetProcessWorkingSetSize(process, usize::MAX, usize::MAX);
    }

    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    unsafe {
        let _ = libc::malloc_trim(0);
    }
}
