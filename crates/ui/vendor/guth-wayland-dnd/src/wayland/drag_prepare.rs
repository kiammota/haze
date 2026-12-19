//! One bounded, lazy encoder per window; no large list encoding on the
//! Wayland dispatch thread or while holding the host's worker mutex.

use std::path::PathBuf;
use std::sync::{mpsc, Arc};
use std::thread;

pub(super) struct Data {
    pub(super) uri_list: Arc<Vec<u8>>,
    pub(super) text: Arc<Vec<u8>>,
}

pub(super) struct Worker {
    sender: Option<mpsc::SyncSender<(u64, Arc<Vec<PathBuf>>)>>,
    thread: Option<thread::JoinHandle<()>>,
}

impl Worker {
    pub(super) fn new(
        complete: impl Fn(u64, Result<Data, String>) + Send + 'static,
    ) -> std::io::Result<Self> {
        let (sender, receiver) = mpsc::sync_channel::<(u64, Arc<Vec<PathBuf>>)>(1);
        let thread = thread::Builder::new()
            .name("guth-wayland-drag-encode".into())
            .spawn(move || {
                while let Ok((id, paths)) = receiver.recv() {
                    let result = crate::uri_list::encode_drag(&paths).map(|uri_list| Data {
                        uri_list: Arc::new(uri_list),
                        text: Arc::new(super::encode_plain_text_paths(&paths)),
                    });
                    complete(id, result);
                }
            })?;
        Ok(Self {
            sender: Some(sender),
            thread: Some(thread),
        })
    }

    pub(super) fn prepare(&self, id: u64, paths: Arc<Vec<PathBuf>>) -> Result<(), String> {
        self.sender
            .as_ref()
            .ok_or("Drag preparation stopped")?
            .try_send((id, paths))
            .map_err(|error| match error {
                mpsc::TrySendError::Full(_) => "Drag preparation is busy".into(),
                mpsc::TrySendError::Disconnected(_) => "Drag preparation stopped".into(),
            })
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.sender.take();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn bounded_preparation_retains_complete_data_and_joins_on_shutdown() {
        let (send, receive) = mpsc::channel();
        let (unblock, blocked) = mpsc::channel();
        let worker = Worker::new(move |id, data| {
            send.send((id, data)).unwrap();
            if id == 1 {
                blocked.recv().unwrap();
            }
        })
        .unwrap();
        let paths = Arc::new(vec![PathBuf::from("/tmp/夏 file\nname")]);
        worker.prepare(1, Arc::clone(&paths)).unwrap();
        let (id, result) = receive.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(id, 1);
        let data = result.ok().unwrap();
        assert_eq!(
            crate::uri_list::decode_local_files(&data.uri_list).unwrap(),
            *paths
        );
        assert_eq!(data.text.as_slice(), "/tmp/夏 file\nname".as_bytes());
        worker.prepare(2, Arc::clone(&paths)).unwrap();
        assert!(worker.prepare(3, paths).unwrap_err().contains("busy"));
        unblock.send(()).unwrap();
        drop(worker);
        assert_eq!(receive.recv_timeout(Duration::from_secs(2)).unwrap().0, 2);
        assert!(receive.try_recv().is_err());
    }
}
