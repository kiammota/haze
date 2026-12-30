// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Watchdog stack capture runs in a separate process so debugging APIs cannot
//! block the host or its audio thread.

#[cfg(any(target_os = "linux", all(windows, target_arch = "x86_64")))]
use std::path::PathBuf;
#[cfg(any(target_os = "linux", all(windows, target_arch = "x86_64")))]
use std::process::{Command, Stdio};
#[cfg(any(target_os = "linux", all(windows, target_arch = "x86_64")))]
use std::time::{Duration, Instant};

#[cfg(target_os = "linux")]
mod linux;

pub(super) const ARG: &str = "--haze-plugin-stacks";

/// CPU time in 100 ns units. A changing value indicates work is still running.
pub(super) fn thread_cpu_time(id: u32) -> Option<u64> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::{CloseHandle, FILETIME};
        use windows_sys::Win32::System::Threading::{
            GetThreadTimes, OpenThread, THREAD_QUERY_INFORMATION,
        };
        if id == 0 {
            return None;
        }
        let thread = unsafe { OpenThread(THREAD_QUERY_INFORMATION, 0, id) };
        if thread.is_null() {
            return None;
        }
        let (mut created, mut exited, mut kernel, mut user) = (
            FILETIME::default(),
            FILETIME::default(),
            FILETIME::default(),
            FILETIME::default(),
        );
        let ok =
            unsafe { GetThreadTimes(thread, &mut created, &mut exited, &mut kernel, &mut user) };
        unsafe { CloseHandle(thread) };
        let ticks =
            |time: FILETIME| (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime);
        (ok != 0).then(|| ticks(kernel).saturating_add(ticks(user)))
    }
    #[cfg(target_os = "linux")]
    {
        linux::thread_cpu_time(id)
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        let _ = id;
        None
    }
}

/// Permit only the host and its descendants to inspect this worker under Yama.
#[cfg(target_os = "linux")]
pub(super) fn allow_watchdog_debugger() {
    unsafe {
        libc::prctl(
            libc::PR_SET_PTRACER,
            libc::getppid() as libc::c_ulong,
            0,
            0,
            0,
        )
    };
}

pub(super) fn capture(pid: u32, instance: u64, reason: &str) {
    #[cfg(any(target_os = "linux", all(windows, target_arch = "x86_64")))]
    {
        #[cfg(windows)]
        use std::os::windows::process::CommandExt;
        #[cfg(windows)]
        use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

        let directory = std::env::var_os("HAZE_LOG_FILE")
            .map(PathBuf::from)
            .and_then(|p| p.parent().map(ToOwned::to_owned))
            .or_else(|| paths::user_dir().map(|p| p.join("Logs")))
            .unwrap_or_else(std::env::temp_dir);
        let path = directory.join(format!(
            "plugin-stacks-{}-{instance}-{pid}.log",
            super::now_ms()
        ));
        let result = (|| -> Result<(), String> {
            std::fs::create_dir_all(&directory).map_err(|e| e.to_string())?;
            let exe = super::worker_executable()?;
            let mut command = Command::new(exe);
            command
                .arg(ARG)
                .arg(pid.to_string())
                .arg(&path)
                .arg(reason)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            #[cfg(windows)]
            command.creation_flags(CREATE_NO_WINDOW);
            let mut helper = command.spawn().map_err(|e| e.to_string())?;
            let deadline = Instant::now() + Duration::from_secs(3);
            loop {
                match helper.try_wait() {
                    Ok(Some(status)) if status.success() => return Ok(()),
                    Ok(Some(status)) => {
                        return Err(format!("diagnostic helper exited with {status}"));
                    }
                    Ok(None) if Instant::now() < deadline => {
                        std::thread::sleep(Duration::from_millis(20))
                    }
                    _ => {
                        let _ = helper.kill();
                        let _ = helper.wait();
                        return Err("diagnostic helper timed out".into());
                    }
                }
            }
        })();
        match result {
            Ok(()) => hazelog::event!(
                hazelog::Level::Error,
                "plugin.watchdog",
                Some(instance),
                None,
                "worker {pid} stacks saved to {}",
                path.display()
            ),
            Err(error) => hazelog::event!(
                hazelog::Level::Error,
                "plugin.watchdog",
                Some(instance),
                None,
                "could not finish stack capture for worker {pid}: {error}; partial log {}",
                path.display()
            ),
        }
    }
    #[cfg(not(any(target_os = "linux", all(windows, target_arch = "x86_64"))))]
    {
        let _ = (pid, reason);
        hazelog::event!(
            hazelog::Level::Error,
            "plugin.watchdog",
            Some(instance),
            None,
            "stack capture is unavailable on this platform"
        );
    }
}

pub(super) fn run() -> i32 {
    #[cfg(all(windows, target_arch = "x86_64"))]
    {
        let mut args = std::env::args_os().skip(2);
        let Some(worker) = args.next().and_then(|s| s.to_str()?.parse::<u32>().ok()) else {
            return 2;
        };
        let Some(path) = args.next() else { return 2 };
        let reason = args.next().unwrap_or_default();
        match windows::write_stacks(PathBuf::from(path), worker, &reason.to_string_lossy()) {
            Ok(()) => 0,
            Err(_) => 2,
        }
    }
    #[cfg(target_os = "linux")]
    {
        let mut args = std::env::args_os().skip(2);
        let Some(worker) = args.next().and_then(|s| s.to_str()?.parse::<u32>().ok()) else {
            return 2;
        };
        let Some(path) = args.next() else { return 2 };
        let reason = args.next().unwrap_or_default();
        match linux::write_stacks(PathBuf::from(path), worker, &reason.to_string_lossy()) {
            Ok(()) => 0,
            Err(_) => 2,
        }
    }
    #[cfg(not(any(target_os = "linux", all(windows, target_arch = "x86_64"))))]
    2
}

#[cfg(all(windows, target_arch = "x86_64"))]
mod windows {
    use std::fs::File;
    use std::io::{self, Write};
    use std::path::PathBuf;
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::Debug::*;
    use windows_sys::Win32::System::Diagnostics::ToolHelp::*;
    use windows_sys::Win32::System::Threading::*;

    struct Handle(HANDLE);
    impl Drop for Handle {
        fn drop(&mut self) {
            unsafe { CloseHandle(self.0) };
        }
    }

    struct Suspended(HANDLE);
    impl Drop for Suspended {
        fn drop(&mut self) {
            unsafe { ResumeThread(self.0) };
        }
    }

    #[repr(align(16))]
    struct AlignedContext(CONTEXT);

    fn frames(process: HANDLE, thread: HANDLE) -> Vec<u64> {
        // Resume every successfully suspended thread, including on early return.
        if unsafe { SuspendThread(thread) } == u32::MAX {
            return Vec::new();
        }
        let _resume = Suspended(thread);
        let mut context = AlignedContext(CONTEXT::default());
        context.0.ContextFlags = CONTEXT_FULL_AMD64;
        if unsafe { GetThreadContext(thread, &mut context.0) } == 0 {
            return Vec::new();
        }
        let mut frame = STACKFRAME64 {
            AddrPC: ADDRESS64 {
                Offset: context.0.Rip,
                Mode: AddrModeFlat,
                Segment: 0,
            },
            AddrFrame: ADDRESS64 {
                Offset: context.0.Rbp,
                Mode: AddrModeFlat,
                Segment: 0,
            },
            AddrStack: ADDRESS64 {
                Offset: context.0.Rsp,
                Mode: AddrModeFlat,
                Segment: 0,
            },
            ..STACKFRAME64::default()
        };
        let mut addresses = Vec::with_capacity(48);
        addresses.push(context.0.Rip);
        for _ in 0..47 {
            let ok = unsafe {
                StackWalk64(
                    0x8664,
                    process,
                    thread,
                    &mut frame,
                    (&mut context.0 as *mut CONTEXT).cast(),
                    None,
                    Some(SymFunctionTableAccess64),
                    Some(SymGetModuleBase64),
                    None,
                )
            };
            let address = frame.AddrPC.Offset;
            if ok == 0 || address == 0 {
                break;
            }
            // StackWalk64 can return the initial context's PC on its first call.
            if addresses.last() != Some(&address) {
                addresses.push(address);
            }
        }
        addresses
    }

    fn modules(pid: u32) -> Vec<(u64, u64, String)> {
        let snapshot =
            unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPMODULE | TH32CS_SNAPMODULE32, pid) };
        if snapshot == INVALID_HANDLE_VALUE {
            return Vec::new();
        }
        let snapshot = Handle(snapshot);
        let mut entry = MODULEENTRY32W {
            dwSize: std::mem::size_of::<MODULEENTRY32W>() as u32,
            ..Default::default()
        };
        let mut result = Vec::new();
        let mut found = unsafe { Module32FirstW(snapshot.0, &mut entry) };
        while found != 0 {
            let end = entry
                .szModule
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(entry.szModule.len());
            result.push((
                entry.modBaseAddr as u64,
                u64::from(entry.modBaseSize),
                String::from_utf16_lossy(&entry.szModule[..end]),
            ));
            found = unsafe { Module32NextW(snapshot.0, &mut entry) };
        }
        result
    }

    fn write_process(out: &mut File, pid: u32, label: &str) -> io::Result<()> {
        writeln!(out, "{label} pid={pid}")?;
        let process = unsafe { OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ, 0, pid) };
        if process.is_null() {
            return writeln!(out, "OpenProcess failed: {}", io::Error::last_os_error());
        }
        let process = Handle(process);
        let modules = modules(pid);
        // No symbol-server path is supplied. Module offsets remain useful without PDBs.
        let empty_path = [0u16];
        let symbols = unsafe { SymInitializeW(process.0, empty_path.as_ptr(), 1) } != 0;
        let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) };
        if snapshot != INVALID_HANDLE_VALUE {
            let snapshot = Handle(snapshot);
            let mut entry = THREADENTRY32 {
                dwSize: std::mem::size_of::<THREADENTRY32>() as u32,
                ..Default::default()
            };
            let mut found = unsafe { Thread32First(snapshot.0, &mut entry) };
            while found != 0 {
                if entry.th32OwnerProcessID == pid {
                    writeln!(out, "  thread {}", entry.th32ThreadID)?;
                    let thread = unsafe {
                        OpenThread(
                            THREAD_SUSPEND_RESUME | THREAD_GET_CONTEXT | THREAD_QUERY_INFORMATION,
                            0,
                            entry.th32ThreadID,
                        )
                    };
                    if !thread.is_null() {
                        let thread = Handle(thread);
                        for address in frames(process.0, thread.0) {
                            let module = modules.iter().find(|(base, size, _)| {
                                address >= *base && address < base.saturating_add(*size)
                            });
                            let location = module.map_or_else(
                                || "unknown".into(),
                                |(base, _, name)| format!("{name}+{:#x}", address - base),
                            );
                            let mut symbol = SYMBOL_INFO_PACKAGEW::default();
                            symbol.si.SizeOfStruct = std::mem::size_of::<SYMBOL_INFOW>() as u32;
                            symbol.si.MaxNameLen = symbol.name.len() as u32;
                            let mut displacement = 0;
                            let named = symbols
                                && unsafe {
                                    SymFromAddrW(
                                        process.0,
                                        address,
                                        &mut displacement,
                                        &mut symbol.si,
                                    )
                                } != 0;
                            let name = if named {
                                let len = (symbol.si.NameLen as usize).min(symbol.name.len());
                                // DbgHelp writes the name starting at si.Name, which
                                // occupies the trailing field of the variable-size structure.
                                let offset = std::mem::offset_of!(SYMBOL_INFO_PACKAGEW, si)
                                    + std::mem::offset_of!(SYMBOL_INFOW, Name);
                                let units = unsafe {
                                    let ptr = (&symbol as *const SYMBOL_INFO_PACKAGEW)
                                        .cast::<u8>()
                                        .add(offset)
                                        .cast::<u16>();
                                    std::slice::from_raw_parts(ptr, len)
                                };
                                let name = String::from_utf16_lossy(units);
                                format!(" {}+{displacement:#x}", name.trim_end_matches('\0'))
                            } else {
                                String::new()
                            };
                            writeln!(out, "    {address:#018x} {location}{name}")?;
                        }
                    } else {
                        writeln!(out, "    OpenThread failed: {}", io::Error::last_os_error())?;
                    }
                    out.flush()?;
                }
                found = unsafe { Thread32Next(snapshot.0, &mut entry) };
            }
        }
        if symbols {
            unsafe { SymCleanup(process.0) };
        }
        Ok(())
    }

    pub(super) fn write_stacks(path: PathBuf, worker: u32, reason: &str) -> io::Result<()> {
        let mut out = File::create(path)?;
        writeln!(out, "Plugin watchdog: {reason}")?;
        // Never suspend host threads. The watchdog can terminate this helper
        // if a debugging API hangs.
        write_process(&mut out, worker, "worker")
    }
}
