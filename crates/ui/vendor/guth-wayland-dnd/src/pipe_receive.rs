//! Bounded incoming file lists, independent of the Wayland protocol queue.

use std::io::{self, Read};
use std::os::fd::AsFd;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

const TRANSFER_LIMIT: usize = 8;
const PAYLOAD_LIMIT: usize = 16 * 1024 * 1024;
const ACTIVE_BYTES_LIMIT: usize = 32 * 1024 * 1024;
const POLL_INTERVAL: rustix::event::Timespec = rustix::event::Timespec {
    tv_sec: 0,
    tv_nsec: 25_000_000,
};

#[derive(Default)]
struct Shared {
    active: AtomicUsize,
    bytes: AtomicUsize,
    cancelled: AtomicBool,
}

#[derive(Default)]
pub(super) struct ReceivePool {
    shared: Arc<Shared>,
}

/// Dropping a request cancels its read without waiting on the sender.
pub(super) struct ReadTransfer {
    cancelled: Arc<AtomicBool>,
}

impl Drop for ReadTransfer {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Release);
    }
}

struct Permit {
    shared: Arc<Shared>,
    bytes: usize,
}

impl Drop for Permit {
    fn drop(&mut self) {
        self.shared.bytes.fetch_sub(self.bytes, Ordering::AcqRel);
        self.shared.active.fetch_sub(1, Ordering::AcqRel);
    }
}

impl ReceivePool {
    pub(super) fn receive(
        &self,
        mut pipe: impl Read + AsFd + Send + 'static,
        limit: usize,
        timeout: Duration,
        complete: impl FnOnce(io::Result<Vec<u8>>) + Send + 'static,
    ) -> io::Result<ReadTransfer> {
        if limit == 0 || limit > PAYLOAD_LIMIT || self.shared.cancelled.load(Ordering::Acquire) {
            return Err(io::Error::other(
                "Wayland file read is unavailable or exceeds the supported size",
            ));
        }
        self.shared
            .active
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |active| {
                (active < TRANSFER_LIMIT).then_some(active + 1)
            })
            .map_err(|_| {
                io::Error::new(io::ErrorKind::WouldBlock, "Too many incoming file reads")
            })?;
        // Reserve each read's full allowance before creating its thread. A
        // collection of individually bounded senders must also stay bounded.
        if self
            .shared
            .bytes
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |bytes| {
                bytes
                    .checked_add(limit)
                    .filter(|total| *total <= ACTIVE_BYTES_LIMIT)
            })
            .is_err()
        {
            self.shared.active.fetch_sub(1, Ordering::AcqRel);
            return Err(io::Error::new(
                io::ErrorKind::WouldBlock,
                "Incoming file read data limit reached",
            ));
        }
        let permit = Permit {
            shared: self.shared.clone(),
            bytes: limit,
        };
        let cancelled = Arc::new(AtomicBool::new(false));
        let stop = cancelled.clone();
        let deadline = Instant::now() + timeout;
        thread::Builder::new()
            .name("guth-wayland-data-read".into())
            .spawn(move || {
                let result =
                    read_payload(&mut pipe, limit, deadline, &stop, &permit.shared.cancelled);
                // Close the descriptor before reporting success or failure.
                drop(pipe);
                complete(result);
                drop(permit);
            })?;
        Ok(ReadTransfer { cancelled })
    }
}

impl Drop for ReceivePool {
    fn drop(&mut self) {
        self.shared.cancelled.store(true, Ordering::Release);
    }
}

fn read_payload(
    pipe: &mut (impl Read + AsFd),
    limit: usize,
    deadline: Instant,
    cancelled: &AtomicBool,
    shutdown: &AtomicBool,
) -> io::Result<Vec<u8>> {
    let flags = rustix::fs::fcntl_getfl(&*pipe)?;
    rustix::fs::fcntl_setfl(&*pipe, flags | rustix::fs::OFlags::NONBLOCK)?;
    let mut data = Vec::new();
    let mut buffer = [0; 8 * 1024];
    loop {
        if cancelled.load(Ordering::Acquire) || shutdown.load(Ordering::Acquire) {
            return Err(io::Error::new(
                io::ErrorKind::ConnectionAborted,
                "Wayland file read cancelled",
            ));
        }
        if Instant::now() >= deadline {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "File sender stopped responding",
            ));
        }
        // One extra byte distinguishes an exact-size payload followed by EOF
        // from an oversized one. Never accept a truncated URI list as complete.
        let count = buffer.len().min(limit + 1 - data.len());
        match pipe.read(&mut buffer[..count]) {
            Ok(0) => return Ok(data),
            Ok(count) => {
                if data.len() + count > limit {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "File list exceeds the supported size",
                    ));
                }
                data.extend_from_slice(&buffer[..count]);
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                let mut descriptors = [rustix::event::PollFd::new(
                    &*pipe,
                    rustix::event::PollFlags::IN,
                )];
                match rustix::event::poll(&mut descriptors, Some(&POLL_INTERVAL)) {
                    Ok(_) | Err(rustix::io::Errno::INTR) => {}
                    Err(error) => return Err(error.into()),
                }
            }
            Err(error) => return Err(error),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;
    use std::io::Write;
    use std::sync::mpsc;

    fn pipe() -> (File, File) {
        let (reader, writer) = rustix::pipe::pipe().unwrap();
        (reader.into(), writer.into())
    }

    fn await_idle(shared: &Shared) {
        let deadline = Instant::now() + Duration::from_secs(2);
        while shared.active.load(Ordering::Acquire) != 0 {
            assert!(Instant::now() < deadline, "incoming readers did not stop");
            thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(shared.bytes.load(Ordering::Acquire), 0);
    }

    #[test]
    fn slow_sender_delivers_exact_bytes_without_blocking_dispatch() {
        let pool = ReceivePool::default();
        let (reader, mut writer) = pipe();
        let (send, result) = mpsc::channel();
        let data: Vec<u8> = (0..512 * 1024).map(|i| (i % 251) as u8).collect();
        let transfer = pool
            .receive(reader, data.len(), Duration::from_secs(2), move |r| {
                send.send(r).unwrap();
            })
            .unwrap();
        assert!(matches!(result.try_recv(), Err(mpsc::TryRecvError::Empty)));
        let source = data.clone();
        let sender = thread::spawn(move || {
            for chunk in source.chunks(8 * 1024) {
                writer.write_all(chunk).unwrap();
                thread::sleep(Duration::from_millis(1));
            }
        });
        assert_eq!(
            result
                .recv_timeout(Duration::from_secs(3))
                .unwrap()
                .unwrap(),
            data
        );
        sender.join().unwrap();
        await_idle(&pool.shared);
        drop(transfer);
    }

    #[test]
    fn empty_and_partial_stalled_senders_time_out_without_returning_a_prefix() {
        for prefix in [b"".as_slice(), b"file:///tmp/first\r\n".as_slice()] {
            let pool = ReceivePool::default();
            let (reader, mut writer) = pipe();
            writer.write_all(prefix).unwrap();
            let (send, result) = mpsc::channel();
            let started = Instant::now();
            let _transfer = pool
                .receive(reader, 1024, Duration::from_millis(60), move |r| {
                    send.send(r).unwrap();
                })
                .unwrap();
            let error = result
                .recv_timeout(Duration::from_secs(1))
                .unwrap()
                .unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::TimedOut);
            assert!(started.elapsed() < Duration::from_secs(1));
            assert_eq!(
                writer.write(b"more").unwrap_err().kind(),
                io::ErrorKind::BrokenPipe
            );
            await_idle(&pool.shared);
        }
    }

    #[test]
    fn trickling_bytes_do_not_extend_the_deadline() {
        let pool = ReceivePool::default();
        let (reader, mut writer) = pipe();
        let (send, result) = mpsc::channel();
        let _transfer = pool
            .receive(reader, 4096, Duration::from_millis(60), move |r| {
                send.send(r).unwrap();
            })
            .unwrap();
        let sender = thread::spawn(move || {
            while writer.write(b"a").is_ok() {
                thread::sleep(Duration::from_millis(5));
            }
        });
        assert_eq!(
            result
                .recv_timeout(Duration::from_secs(1))
                .unwrap()
                .unwrap_err()
                .kind(),
            io::ErrorKind::TimedOut
        );
        sender.join().unwrap();
        await_idle(&pool.shared);
    }

    #[test]
    fn exact_size_is_accepted_and_one_extra_byte_is_rejected() {
        for extra in [0, 1] {
            let pool = ReceivePool::default();
            let (reader, mut writer) = pipe();
            let data = vec![b'x'; 64 + extra];
            writer.write_all(&data).unwrap();
            drop(writer);
            let (send, result) = mpsc::channel();
            let _transfer = pool
                .receive(reader, 64, Duration::from_secs(1), move |r| {
                    send.send(r).unwrap();
                })
                .unwrap();
            let received = result.recv_timeout(Duration::from_secs(1)).unwrap();
            if extra == 0 {
                assert_eq!(received.unwrap(), data);
            } else {
                assert_eq!(received.unwrap_err().kind(), io::ErrorKind::InvalidData);
            }
            await_idle(&pool.shared);
        }
    }

    #[test]
    fn superseding_a_read_cancels_it_and_releases_its_pipe() {
        let pool = ReceivePool::default();
        let (reader, mut writer) = pipe();
        let (send, result) = mpsc::channel();
        let transfer = pool
            .receive(reader, 1024, Duration::from_secs(5), move |r| {
                send.send(r).unwrap();
            })
            .unwrap();
        drop(transfer);
        assert_eq!(
            result
                .recv_timeout(Duration::from_secs(1))
                .unwrap()
                .unwrap_err()
                .kind(),
            io::ErrorKind::ConnectionAborted
        );
        assert_eq!(
            writer.write(b"late").unwrap_err().kind(),
            io::ErrorKind::BrokenPipe
        );
        await_idle(&pool.shared);
    }

    #[test]
    fn concurrent_reads_are_limited_and_shutdown_cancels_stalled_senders() {
        let pool = ReceivePool::default();
        let shared = pool.shared.clone();
        let mut transfers = Vec::new();
        let mut writers = Vec::new();
        let mut results = Vec::new();
        for _ in 0..TRANSFER_LIMIT {
            let (reader, writer) = pipe();
            let (send, result) = mpsc::channel();
            transfers.push(
                pool.receive(reader, 1024, Duration::from_secs(5), move |r| {
                    send.send(r).unwrap();
                })
                .unwrap(),
            );
            writers.push(writer);
            results.push(result);
        }
        let (reader, _writer) = pipe();
        let error = pool
            .receive(reader, 1024, Duration::from_secs(5), |_| {})
            .err()
            .unwrap();
        assert_eq!(error.kind(), io::ErrorKind::WouldBlock);
        assert_eq!(shared.active.load(Ordering::Acquire), TRANSFER_LIMIT);
        drop(pool);
        for result in results {
            assert_eq!(
                result
                    .recv_timeout(Duration::from_secs(1))
                    .unwrap()
                    .unwrap_err()
                    .kind(),
                io::ErrorKind::ConnectionAborted
            );
        }
        await_idle(&shared);
        drop((transfers, writers));
    }

    #[test]
    fn aggregate_read_budget_is_reserved_before_spawning() {
        let pool = ReceivePool::default();
        let shared = pool.shared.clone();
        let mut transfers = Vec::new();
        let mut writers = Vec::new();
        let mut results = Vec::new();
        for _ in 0..2 {
            let (reader, writer) = pipe();
            let (send, result) = mpsc::channel();
            transfers.push(
                pool.receive(reader, PAYLOAD_LIMIT, Duration::from_secs(5), move |r| {
                    send.send(r).unwrap();
                })
                .unwrap(),
            );
            writers.push(writer);
            results.push(result);
        }
        let (reader, _writer) = pipe();
        let error = pool
            .receive(reader, 1, Duration::from_secs(5), |_| {})
            .err()
            .unwrap();
        assert_eq!(error.kind(), io::ErrorKind::WouldBlock);
        assert_eq!(shared.active.load(Ordering::Acquire), 2);
        assert_eq!(shared.bytes.load(Ordering::Acquire), ACTIVE_BYTES_LIMIT);
        drop(transfers);
        for result in results {
            assert_eq!(
                result
                    .recv_timeout(Duration::from_secs(1))
                    .unwrap()
                    .unwrap_err()
                    .kind(),
                io::ErrorKind::ConnectionAborted
            );
        }
        await_idle(&shared);
        // Cancellation frees the reservation for a later successful read.
        let (reader, writer) = pipe();
        drop(writer);
        let (send, result) = mpsc::channel();
        let _transfer = pool
            .receive(reader, PAYLOAD_LIMIT, Duration::from_secs(1), move |r| {
                send.send(r).unwrap();
            })
            .unwrap();
        assert!(result
            .recv_timeout(Duration::from_secs(1))
            .unwrap()
            .unwrap()
            .is_empty());
        await_idle(&shared);
    }

    #[test]
    fn invalid_read_sizes_do_not_spawn_or_reserve_resources() {
        let pool = ReceivePool::default();
        for limit in [0, PAYLOAD_LIMIT + 1] {
            let (reader, _writer) = pipe();
            assert!(pool
                .receive(reader, limit, Duration::from_secs(1), |_| {
                    panic!("invalid read was started");
                })
                .is_err());
        }
        assert_eq!(pool.shared.active.load(Ordering::Acquire), 0);
        assert_eq!(pool.shared.bytes.load(Ordering::Acquire), 0);
    }
}
