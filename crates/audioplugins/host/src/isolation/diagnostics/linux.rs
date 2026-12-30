// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Linux watchdog diagnostics. The helper may be killed at any point without
//! leaving the tracee attached. GDB is optional.

use std::fs::File;
use std::io::{self, Write};
use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub(super) fn thread_cpu_time(id: u32) -> Option<u64> {
    if id == 0 {
        return None;
    }
    let stat = std::fs::read_to_string(format!("/proc/{id}/stat")).ok()?;
    let ticks = cpu_ticks(&stat)?;
    let hz = unsafe { libc::sysconf(libc::_SC_CLK_TCK) };
    (hz > 0).then(|| ticks.saturating_mul(10_000_000) / hz as u64)
}

fn cpu_ticks(stat: &str) -> Option<u64> {
    // The command name is parenthesized and may itself contain spaces or ')'.
    let fields = stat
        .get(stat.rfind(')')? + 1..)?
        .split_whitespace()
        .collect::<Vec<_>>();
    let user = fields.get(11)?.parse::<u64>().ok()?;
    let system = fields.get(12)?.parse::<u64>().ok()?;
    Some(user.saturating_add(system))
}

fn thread_ids(pid: u32) -> io::Result<Vec<u32>> {
    let mut ids = std::fs::read_dir(format!("/proc/{pid}/task"))?
        .filter_map(Result::ok)
        .filter_map(|entry| entry.file_name().to_str()?.parse().ok())
        .collect::<Vec<_>>();
    ids.sort_unstable();
    Ok(ids)
}

fn bridge_children(pid: u32) -> Vec<u32> {
    let mut children = Vec::new();
    for tid in thread_ids(pid).unwrap_or_default() {
        let Ok(list) = std::fs::read_to_string(format!("/proc/{pid}/task/{tid}/children")) else {
            continue;
        };
        for child in list
            .split_whitespace()
            .filter_map(|s| s.parse::<u32>().ok())
        {
            let command = std::fs::read(format!("/proc/{child}/cmdline")).unwrap_or_default();
            let executable = command.split(|&byte| byte == 0).next().unwrap_or_default();
            let name = Path::new(OsStr::from_bytes(executable)).file_name();
            if name.is_some_and(|name| name.as_bytes().starts_with(b"yabridge-host"))
                && !children.contains(&child)
            {
                children.push(child);
            }
        }
    }
    children
}

fn kernel_stacks(out: &mut File, pid: u32) -> io::Result<()> {
    for tid in thread_ids(pid)? {
        let base = PathBuf::from(format!("/proc/{pid}/task/{tid}"));
        let wait = std::fs::read_to_string(base.join("wchan")).unwrap_or_else(|e| e.to_string());
        writeln!(out, "  thread {tid} wait={}", wait.trim())?;
        match std::fs::read_to_string(base.join("stack")) {
            Ok(stack) => writeln!(out, "  kernel stack:\n{stack}")?,
            Err(error) => writeln!(out, "  kernel stack unavailable: {error}")?,
        }
    }
    Ok(())
}

/// Run GDB only when installed. Keep the debugger bounded and prevent it from
/// surviving a killed helper. Disable automatic downloads and scripts.
fn gdb_stacks(out: &mut File, pid: u32, deadline: Instant) -> io::Result<bool> {
    use std::os::unix::process::CommandExt;
    let stdout = out.try_clone()?;
    let stderr = out.try_clone()?;
    let mut command = Command::new("gdb");
    command
        .args([
            "--batch",
            "--nx",
            "--quiet",
            "-iex",
            "set auto-load off",
            "-iex",
            "set debuginfod enabled off",
            "-ex",
            "set pagination off",
            "-ex",
            "thread apply all bt",
            "-ex",
            "detach",
            "-p",
        ])
        .arg(pid.to_string())
        .env("DEBUGINFOD_URLS", "")
        .stdin(Stdio::null())
        .stdout(stdout)
        .stderr(stderr);
    // SAFETY: prctl is async-signal-safe and no allocation occurs after fork.
    unsafe {
        command.pre_exec(|| {
            if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL) != 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let mut debugger = match command.spawn() {
        Ok(child) => child,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            writeln!(out, "  GDB unavailable")?;
            return Ok(false);
        }
        Err(error) => {
            writeln!(out, "  GDB could not start: {error}")?;
            return Ok(false);
        }
    };
    loop {
        match debugger.try_wait()? {
            Some(status) => return Ok(status.success()),
            None if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(10)),
            None => {
                let _ = debugger.kill();
                let _ = debugger.wait();
                writeln!(out, "  GDB timed out")?;
                return Ok(false);
            }
        }
    }
}

#[cfg(target_arch = "x86_64")]
mod frame_pointers {
    use super::*;

    struct Attached(libc::pid_t);
    impl Drop for Attached {
        fn drop(&mut self) {
            unsafe { libc::ptrace(libc::PTRACE_DETACH, self.0, 0, 0) };
        }
    }

    fn mappings(pid: u32) -> Vec<(u64, u64, u64, String)> {
        std::fs::read_to_string(format!("/proc/{pid}/maps"))
            .unwrap_or_default()
            .lines()
            .filter_map(|line| {
                let mut fields = line.split_whitespace();
                let (start, end) = fields.next()?.split_once('-')?;
                let _permissions = fields.next()?;
                let offset = u64::from_str_radix(fields.next()?, 16).ok()?;
                let _device = fields.next()?;
                let _inode = fields.next()?;
                let name = fields.collect::<Vec<_>>().join(" ");
                Some((
                    u64::from_str_radix(start, 16).ok()?,
                    u64::from_str_radix(end, 16).ok()?,
                    offset,
                    name,
                ))
            })
            .collect()
    }

    fn write_address(
        out: &mut File,
        maps: &[(u64, u64, u64, String)],
        address: u64,
    ) -> io::Result<()> {
        let location = maps
            .iter()
            .find(|(start, end, _, _)| address >= *start && address < *end)
            .map_or_else(
                || "unknown".into(),
                |(start, _, offset, name)| format!("{name}+{:#x}", address - start + offset),
            );
        writeln!(out, "    {address:#018x} {location}")
    }

    pub(super) fn write(out: &mut File, pid: u32, deadline: Instant) -> io::Result<()> {
        let maps = mappings(pid);
        for tid in thread_ids(pid)? {
            if Instant::now() >= deadline {
                writeln!(out, "  frame-pointer capture timed out")?;
                break;
            }
            writeln!(out, "  thread {tid} frame-pointer stack")?;
            let tid = tid as libc::pid_t;
            if unsafe { libc::ptrace(libc::PTRACE_ATTACH, tid, 0, 0) } == -1 {
                writeln!(out, "    attach failed: {}", io::Error::last_os_error())?;
                continue;
            }
            let _attached = Attached(tid);
            let mut status = 0;
            loop {
                let result =
                    unsafe { libc::waitpid(tid, &mut status, libc::__WALL | libc::WNOHANG) };
                if result == tid || result < 0 || Instant::now() >= deadline {
                    break;
                }
                std::thread::sleep(Duration::from_millis(1));
            }
            if !libc::WIFSTOPPED(status) {
                writeln!(out, "    thread did not stop")?;
                continue;
            }
            let mut regs: libc::user_regs_struct = unsafe { std::mem::zeroed() };
            if unsafe { libc::ptrace(libc::PTRACE_GETREGS, tid, 0, &mut regs) } == -1 {
                writeln!(
                    out,
                    "    register read failed: {}",
                    io::Error::last_os_error()
                )?;
                continue;
            }
            write_address(out, &maps, regs.rip)?;
            let mut frame = regs.rbp;
            for _ in 0..63 {
                if frame < regs.rsp
                    || frame - regs.rsp > 16 * 1024 * 1024
                    || !frame.is_multiple_of(8)
                {
                    break;
                }
                let mut words = [0u64; 2];
                let local = libc::iovec {
                    iov_base: words.as_mut_ptr().cast(),
                    iov_len: 16,
                };
                let remote = libc::iovec {
                    iov_base: frame as *mut libc::c_void,
                    iov_len: 16,
                };
                let read = unsafe { libc::process_vm_readv(tid, &local, 1, &remote, 1, 0) };
                if read != 16 || words[0] <= frame || words[1] == 0 {
                    break;
                }
                write_address(out, &maps, words[1])?;
                frame = words[0];
            }
            out.flush()?;
        }
        Ok(())
    }
}

fn write_process(out: &mut File, pid: u32, label: &str, deadline: Instant) -> io::Result<()> {
    writeln!(out, "{label} pid={pid}")?;
    out.flush()?;
    if let Err(error) = kernel_stacks(out, pid) {
        writeln!(out, "  thread listing failed: {error}")?;
        return Ok(());
    }
    out.flush()?;
    let gdb_deadline = deadline.min(Instant::now() + Duration::from_millis(900));
    if !gdb_stacks(out, pid, gdb_deadline)? {
        #[cfg(target_arch = "x86_64")]
        frame_pointers::write(out, pid, deadline)?;
        #[cfg(not(target_arch = "x86_64"))]
        writeln!(
            out,
            "  user-space stack unavailable without GDB on this architecture"
        )?;
    }
    out.flush()
}

pub(super) fn write_stacks(path: PathBuf, worker: u32, reason: &str) -> io::Result<()> {
    let mut out = File::create(path)?;
    writeln!(out, "Plugin watchdog: {reason}")?;
    let deadline = Instant::now() + Duration::from_millis(2300);
    write_process(&mut out, worker, "worker", deadline)?;
    for child in bridge_children(worker) {
        if Instant::now() >= deadline {
            writeln!(out, "yabridge capture timed out")?;
            break;
        }
        write_process(&mut out, child, "yabridge", deadline)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};

    #[test]
    fn parses_cpu_ticks_after_a_complex_thread_name() {
        let stat = "123 (a name) with ) chars) R 1 2 3 4 5 6 7 8 9 10 11 12 13";
        assert_eq!(cpu_ticks(stat), Some(23));
        assert!(thread_cpu_time(std::process::id()).is_some());
        assert!(thread_cpu_time(0).is_none());
    }

    #[cfg(target_arch = "x86_64")]
    #[test]
    fn captures_a_child_stack_without_a_debugger() {
        let mut child = Command::new("sleep").arg("10").spawn().unwrap();
        let path = std::env::temp_dir().join(format!("haze-stack-test-{}.log", std::process::id()));
        let result = (|| -> io::Result<String> {
            let mut out = File::create(&path)?;
            frame_pointers::write(
                &mut out,
                child.id(),
                Instant::now() + Duration::from_secs(2),
            )?;
            drop(out);
            std::fs::read_to_string(&path)
        })();
        let _ = child.kill();
        let _ = child.wait();
        let _ = std::fs::remove_file(path);
        let output = result.unwrap();
        assert!(
            output.contains("thread ") && output.contains("0x"),
            "{output}"
        );
    }

    // Run in separate processes to exercise the same ptrace permissions as the watchdog.
    #[cfg(target_arch = "x86_64")]
    #[test]
    fn stack_capture_fixture() {
        match std::env::var("HAZE_STACK_CAPTURE_TEST_ROLE").as_deref() {
            Ok("worker") => {
                super::super::allow_watchdog_debugger();
                println!("HAZE_STACK_READY");
                io::stdout().flush().unwrap();
                std::thread::sleep(Duration::from_secs(10));
            }
            Ok("helper") => {
                let pid = std::env::var("HAZE_STACK_TEST_PID")
                    .unwrap()
                    .parse()
                    .unwrap();
                let path = std::env::var_os("HAZE_STACK_TEST_PATH").unwrap();
                write_stacks(PathBuf::from(path), pid, "test watchdog").unwrap();
            }
            _ => {}
        }
    }

    #[cfg(target_arch = "x86_64")]
    #[test]
    fn captures_worker_from_a_separate_helper() {
        let executable = std::env::current_exe().unwrap();
        let fixture = "isolation::diagnostics::linux::tests::stack_capture_fixture";
        let path =
            std::env::temp_dir().join(format!("haze-watchdog-test-{}.log", std::process::id()));
        let mut worker = Command::new(&executable)
            .args(["--exact", fixture, "--nocapture"])
            .env("HAZE_STACK_CAPTURE_TEST_ROLE", "worker")
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let result = (|| -> io::Result<String> {
            let mut output = BufReader::new(worker.stdout.take().unwrap());
            let mut line = String::new();
            loop {
                if output.read_line(&mut line)? == 0 {
                    return Err(io::Error::other("worker exited before becoming ready"));
                }
                if line.contains("HAZE_STACK_READY") {
                    break;
                }
            }
            let status = Command::new(&executable)
                .args(["--exact", fixture])
                .env("HAZE_STACK_CAPTURE_TEST_ROLE", "helper")
                .env("HAZE_STACK_TEST_PID", worker.id().to_string())
                .env("HAZE_STACK_TEST_PATH", &path)
                .status()?;
            if !status.success() {
                return Err(io::Error::other(format!("helper exited with {status}")));
            }
            std::fs::read_to_string(&path)
        })();
        let _ = worker.kill();
        let _ = worker.wait();
        let _ = std::fs::remove_file(path);
        let output = result.unwrap();
        assert!(
            output.contains("test watchdog") && output.contains("thread ") && output.contains("0x"),
            "{output}"
        );
    }
}
