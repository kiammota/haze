//! Bounded outgoing data writes that never wait on the Wayland event queue.

use std::fs::File;
use std::io::{self, Write};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

const TRANSFER_LIMIT: usize = 8;
const PAYLOAD_LIMIT: usize = 16 * 1024 * 1024;
const ACTIVE_BYTES_LIMIT: usize = 32 * 1024 * 1024;
const WRITE_TIMEOUT: Duration = Duration::from_secs(5);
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
pub(super) struct TransferPool {
    shared: Arc<Shared>,
}

#[derive(Clone, Debug, Default)]
pub(super) struct TransferReceipt {
    written: Arc<AtomicBool>,
}

#[derive(Default)]
pub(super) struct DragTransfers {
    accepted_mime: Option<&'static str>,
    uri: Option<TransferReceipt>,
    portal: Option<TransferReceipt>,
}

impl DragTransfers {
    pub(super) fn accept(&mut self, mime: Option<&str>) {
        if mime.is_none() {
            self.uri = None;
            self.portal = None;
        }
        self.accepted_mime = match mime {
            Some("text/uri-list") => Some("text/uri-list"),
            Some("application/vnd.portal.filetransfer") => {
                Some("application/vnd.portal.filetransfer")
            }
            _ => None,
        };
    }

    pub(super) fn record(&mut self, mime: &str, receipt: Option<TransferReceipt>) {
        match mime {
            "text/uri-list" => self.uri = receipt,
            "application/vnd.portal.filetransfer" => self.portal = receipt,
            _ => {}
        }
    }

    pub(super) fn can_move(&self) -> bool {
        let receipt = match self.accepted_mime {
            Some("text/uri-list") => self.uri.as_ref(),
            Some("application/vnd.portal.filetransfer") => self.portal.as_ref(),
            _ => None,
        };
        receipt.is_some_and(|receipt| receipt.written.load(Ordering::Acquire))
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

impl TransferPool {
    pub(super) fn send(&self, mut pipe: File, data: Arc<Vec<u8>>) -> io::Result<TransferReceipt> {
        if data.len() > PAYLOAD_LIMIT || self.shared.cancelled.load(Ordering::Acquire) {
            return Err(io::Error::other(
                "Wayland data transfer is unavailable or too large",
            ));
        }
        self.shared
            .active
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |active| {
                (active < TRANSFER_LIMIT).then_some(active + 1)
            })
            .map_err(|_| {
                io::Error::new(
                    io::ErrorKind::WouldBlock,
                    "Too many outgoing Wayland transfers",
                )
            })?;
        if self
            .shared
            .bytes
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |bytes| {
                bytes
                    .checked_add(data.len())
                    .filter(|total| *total <= ACTIVE_BYTES_LIMIT)
            })
            .is_err()
        {
            self.shared.active.fetch_sub(1, Ordering::AcqRel);
            return Err(io::Error::new(
                io::ErrorKind::WouldBlock,
                "Outgoing Wayland transfer data limit reached",
            ));
        }
        let permit = Permit {
            shared: self.shared.clone(),
            bytes: data.len(),
        };
        let receipt = TransferReceipt::default();
        let completion = receipt.clone();
        thread::Builder::new()
            .name("guth-wayland-data-send".into())
            .spawn(move || {
                let result =
                    write_payload(&mut pipe, &data, WRITE_TIMEOUT, &permit.shared.cancelled);
                // Publish success before closing the pipe. A target that reads
                // EOF then finishes Move must already see this acknowledgment.
                completion.written.store(result.is_ok(), Ordering::Release);
                drop(pipe);
                drop(permit);
            })?;
        Ok(receipt)
    }
}

impl Drop for TransferPool {
    fn drop(&mut self) {
        self.shared.cancelled.store(true, Ordering::Release);
    }
}

fn write_payload(
    pipe: &mut File,
    data: &[u8],
    timeout: Duration,
    cancelled: &AtomicBool,
) -> io::Result<()> {
    let flags = rustix::fs::fcntl_getfl(&*pipe)?;
    rustix::fs::fcntl_setfl(&*pipe, flags | rustix::fs::OFlags::NONBLOCK)?;
    let deadline = Instant::now() + timeout;
    let mut offset = 0;
    while offset < data.len() {
        if cancelled.load(Ordering::Acquire) {
            return Err(io::Error::new(
                io::ErrorKind::ConnectionAborted,
                "Wayland data transfer cancelled",
            ));
        }
        if Instant::now() >= deadline {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "Wayland data receiver stopped reading",
            ));
        }
        match pipe.write(&data[offset..(offset + 64 * 1024).min(data.len())]) {
            Ok(0) => {
                return Err(io::Error::new(
                    io::ErrorKind::WriteZero,
                    "Wayland data pipe closed",
                ))
            }
            Ok(count) => offset += count,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                let mut descriptors = [rustix::event::PollFd::new(
                    &*pipe,
                    rustix::event::PollFlags::OUT,
                )];
                match rustix::event::poll(&mut descriptors, Some(&POLL_INTERVAL)) {
                    Ok(_) | Err(rustix::io::Errno::INTR) => {}
                    Err(error) => return Err(error.into()),
                }
            }
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    fn pipe() -> (File, File) {
        let (reader, writer) = rustix::pipe::pipe().unwrap();
        (reader.into(), writer.into())
    }

    fn await_idle(shared: &Shared) {
        let deadline = Instant::now() + Duration::from_secs(2);
        while shared.active.load(Ordering::Acquire) != 0 {
            assert!(Instant::now() < deadline, "outgoing writers did not stop");
            thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(shared.bytes.load(Ordering::Acquire), 0);
    }

    #[test]
    fn slow_receiver_gets_an_exact_large_payload_without_blocking_dispatch() {
        let pool = TransferPool::default();
        let (mut reader, writer) = pipe();
        let data = Arc::new(
            (0..512 * 1024)
                .map(|index| (index % 251) as u8)
                .collect::<Vec<_>>(),
        );
        let (sent, result) = std::sync::mpsc::channel();
        let worker = thread::spawn({
            let data = data.clone();
            move || {
                let queued = pool.send(writer, data);
                sent.send(queued).unwrap();
                await_idle(&pool.shared);
            }
        });
        // The pipe is much smaller than the payload; don't read until dispatch
        // has returned, proving a slow client cannot pin the protocol thread.
        let receipt = result
            .recv_timeout(Duration::from_secs(1))
            .unwrap()
            .unwrap();
        let mut received = Vec::new();
        reader.read_to_end(&mut received).unwrap();
        assert!(
            receipt.written.load(Ordering::Acquire),
            "EOF preceded full-transfer acknowledgment"
        );
        assert_eq!(received, *data);
        worker.join().unwrap();
    }

    #[test]
    fn receiver_that_never_reads_times_out() {
        let (_reader, mut writer) = pipe();
        let started = Instant::now();
        let error = write_payload(
            &mut writer,
            &vec![1; 128 * 1024],
            Duration::from_millis(60),
            &AtomicBool::new(false),
        )
        .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
        assert!(started.elapsed() < Duration::from_secs(1));
    }

    #[test]
    fn receiver_closure_finishes_the_writer_with_a_broken_pipe() {
        let (reader, mut writer) = pipe();
        drop(reader);
        let error = write_payload(
            &mut writer,
            b"file:///tmp/item\r\n",
            Duration::from_secs(1),
            &AtomicBool::new(false),
        )
        .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::BrokenPipe);
    }

    #[test]
    fn stalled_clients_are_limited_and_shutdown_cancels_them() {
        let pool = TransferPool::default();
        let shared = pool.shared.clone();
        let data = Arc::new(vec![1; 128 * 1024]);
        let mut readers = Vec::new();
        for _ in 0..TRANSFER_LIMIT {
            let (reader, writer) = pipe();
            pool.send(writer, data.clone()).unwrap();
            readers.push(reader);
        }
        let (reader, writer) = pipe();
        assert_eq!(
            pool.send(writer, data).unwrap_err().kind(),
            io::ErrorKind::WouldBlock
        );
        readers.push(reader);
        assert_eq!(shared.active.load(Ordering::Acquire), TRANSFER_LIMIT);
        drop(pool);
        await_idle(&shared);
    }

    #[test]
    fn payload_and_total_retained_data_are_bounded() {
        let pool = TransferPool::default();
        let shared = pool.shared.clone();
        let (_reader, writer) = pipe();
        assert!(pool
            .send(writer, Arc::new(vec![0; PAYLOAD_LIMIT + 1]))
            .is_err());
        assert_eq!(shared.active.load(Ordering::Acquire), 0);
        let data = Arc::new(vec![0; PAYLOAD_LIMIT]);
        let (first_reader, first_writer) = pipe();
        let (second_reader, second_writer) = pipe();
        pool.send(first_writer, data.clone()).unwrap();
        pool.send(second_writer, data.clone()).unwrap();
        let (_third_reader, third_writer) = pipe();
        assert_eq!(
            pool.send(third_writer, data).unwrap_err().kind(),
            io::ErrorKind::WouldBlock
        );
        assert_eq!(shared.bytes.load(Ordering::Acquire), ACTIVE_BYTES_LIMIT);
        drop(pool);
        await_idle(&shared);
        drop((first_reader, second_reader));
    }

    #[test]
    fn move_cleanup_requires_the_selected_file_format_to_finish_writing() {
        let complete = TransferReceipt {
            written: Arc::new(AtomicBool::new(true)),
        };
        let mut drag = DragTransfers::default();
        drag.accept(Some("text/uri-list"));
        assert!(!drag.can_move());
        drag.record("text/uri-list", Some(TransferReceipt::default()));
        assert!(!drag.can_move());
        drag.record("text/uri-list", Some(complete.clone()));
        assert!(drag.can_move());
        // A failed later request must not inherit success from a hover preview.
        drag.record("text/uri-list", None);
        assert!(!drag.can_move());
        drag.record("text/uri-list", Some(complete));
        drag.accept(Some("text/plain;charset=utf-8"));
        assert!(
            !drag.can_move(),
            "dragging path text must never delete files"
        );
        drag.accept(None);
        assert!(!drag.can_move());
        drag.accept(Some("text/uri-list"));
        assert!(
            !drag.can_move(),
            "another target cannot inherit the previous target's preview"
        );
    }

    #[test]
    fn portal_move_cleanup_uses_its_own_transfer_receipt() {
        let complete = TransferReceipt {
            written: Arc::new(AtomicBool::new(true)),
        };
        let mut drag = DragTransfers::default();
        drag.record("text/uri-list", Some(complete.clone()));
        drag.accept(Some("application/vnd.portal.filetransfer"));
        assert!(!drag.can_move());
        drag.record("application/vnd.portal.filetransfer", Some(complete));
        assert!(drag.can_move());
        drag.record(
            "application/vnd.portal.filetransfer",
            Some(TransferReceipt::default()),
        );
        assert!(!drag.can_move());
    }
}
