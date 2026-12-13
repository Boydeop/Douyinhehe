use anyhow::Result;
use crossbeam_channel::{Sender, unbounded};
use std::{path::PathBuf, thread};

enum Message {
    Write(String),
    Flush(Sender<()>),
}
#[derive(Clone)]
pub struct LogWriter {
    sender: Sender<Message>,
}
impl LogWriter {
    pub fn new(home: PathBuf) -> Self {
        let (sender, receiver) = unbounded();
        thread::spawn(move || {
            let log = douyin_runtime::logging::EventLog::new(&home);
            while let Ok(message) = receiver.recv() {
                match message {
                    Message::Write(text) => {
                        if let Err(error) = log.write("desktop", &text) {
                            eprintln!("Redacted event log write failed: {error}");
                        }
                    }
                    Message::Flush(done) => {
                        let _ = done.send(());
                    }
                }
            }
        });
        Self { sender }
    }
    pub fn write(&self, text: String) {
        let _ = self.sender.send(Message::Write(text));
    }
    /// Called on a background export task, never the UI thread.
    pub fn flush(&self) -> Result<()> {
        let (sender, receiver) = unbounded();
        self.sender.send(Message::Flush(sender))?;
        receiver.recv()?;
        Ok(())
    }
}
