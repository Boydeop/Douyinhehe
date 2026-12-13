use crate::{CancelToken, RuntimeError, logging::redact};
use crossbeam_channel::{Receiver, Sender, bounded, unbounded};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{HashMap, VecDeque},
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum JobState {
    Queued,
    Running,
    Succeeded,
    Failed,
    Cancelled,
}

impl JobState {
    pub fn active(self) -> bool {
        matches!(self, Self::Queued | Self::Running)
    }
}

#[derive(Debug, Clone, Copy)]
pub enum Resource {
    General,
    Render,
    Asr,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JobRecord {
    pub id: String,
    pub title: String,
    pub state: JobState,
    pub progress: String,
    pub partial_result: Option<Value>,
    #[serde(skip)]
    pub cancel: CancelToken,
}

#[derive(Debug, Clone)]
pub enum JobEvent {
    Submitted(JobRecord),
    Started {
        id: String,
    },
    Progress {
        id: String,
        message: String,
    },
    Completed {
        record: JobRecord,
        result: Result<Value, String>,
    },
}

#[derive(Clone)]
pub struct TaskContext {
    pub id: String,
    pub cancel: CancelToken,
    events: Sender<JobEvent>,
    progress: Arc<Mutex<(Instant, String)>>,
    records: Arc<Mutex<VecDeque<JobRecord>>>,
}

impl TaskContext {
    pub fn report(&self, message: impl AsRef<str>) {
        if let Ok(mut state) = self.progress.lock() {
            state.1 = redact(message.as_ref(), &[]);
            if let Ok(mut records) = self.records.lock()
                && let Some(record) = records.iter_mut().find(|record| record.id == self.id)
            {
                record.progress = state.1.clone();
            }
            if state.0.elapsed() >= Duration::from_millis(150) {
                let _ = self.events.send(JobEvent::Progress {
                    id: self.id.clone(),
                    message: state.1.clone(),
                });
                state.0 = Instant::now();
                state.1.clear();
            }
        }
    }
    pub fn check(&self) -> Result<(), RuntimeError> {
        self.cancel.check()
    }
    fn flush(&self) {
        if let Ok(mut state) = self.progress.lock()
            && !state.1.is_empty()
        {
            let _ = self.events.send(JobEvent::Progress {
                id: self.id.clone(),
                message: std::mem::take(&mut state.1),
            });
        }
    }
}

type Task = Box<dyn FnOnce(TaskContext) -> Result<Value, RuntimeError> + Send + 'static>;
struct Work {
    record: JobRecord,
    task: Task,
}

pub struct Runtime {
    queues: Vec<Sender<Work>>,
    events_tx: Sender<JobEvent>,
    events: Receiver<JobEvent>,
    records: Arc<Mutex<VecDeque<JobRecord>>>,
    pending: PendingProgress,
    workers: Vec<thread::JoinHandle<()>>,
}

type ProgressSlot = Arc<Mutex<(Instant, String)>>;
type PendingProgress = Arc<Mutex<HashMap<String, ProgressSlot>>>;

impl Default for Runtime {
    fn default() -> Self {
        Self::new()
    }
}

fn retain_history(records: &mut VecDeque<JobRecord>) {
    let mut finished = records
        .iter()
        .filter(|record| !record.state.active())
        .count();
    records.retain(|record| {
        if !record.state.active() && finished > 200 {
            finished -= 1;
            false
        } else {
            true
        }
    });
}

impl Runtime {
    pub fn new() -> Self {
        let (events_tx, events) = unbounded();
        let records = Arc::new(Mutex::new(VecDeque::<JobRecord>::new()));
        let pending = PendingProgress::default();
        let mut queues = Vec::new();
        let mut workers = Vec::new();
        for count in [2, 1, 1] {
            let (sender, receiver) = bounded::<Work>(128);
            queues.push(sender);
            for _ in 0..count {
                let receiver = receiver.clone();
                let events = events_tx.clone();
                let history = records.clone();
                let pending_work = pending.clone();
                workers.push(thread::spawn(move || {
                    for mut work in receiver {
                        let context = TaskContext {
                            id: work.record.id.clone(),
                            cancel: work.record.cancel.clone(),
                            events: events.clone(),
                            progress: Arc::new(Mutex::new((Instant::now(), String::new()))),
                            records: history.clone(),
                        };
                        if let Ok(mut pending) = pending_work.lock() {
                            pending.insert(context.id.clone(), context.progress.clone());
                        }
                        work.record.state = JobState::Running;
                        if let Ok(mut rows) = history.lock()
                            && let Some(row) = rows.iter_mut().find(|row| row.id == work.record.id)
                        {
                            row.state = JobState::Running;
                        }
                        let _ = events.send(JobEvent::Started {
                            id: work.record.id.clone(),
                        });
                        let result = if context.cancel.is_cancelled() {
                            Err(RuntimeError::Cancelled { partial: None })
                        } else {
                            match catch_unwind(AssertUnwindSafe(|| (work.task)(context.clone()))) {
                                Ok(result) => result,
                                Err(panic) => {
                                    let message = panic
                                        .downcast_ref::<String>()
                                        .map(String::as_str)
                                        .or_else(|| panic.downcast_ref::<&str>().copied())
                                        .unwrap_or("Lỗi nội bộ trong tác vụ.");
                                    Err(RuntimeError::Failed(redact(message, &[])))
                                }
                            }
                        };
                        context.flush();
                        if let Ok(mut pending) = pending_work.lock() {
                            pending.remove(&context.id);
                        }
                        let result = match result {
                            Ok(value) => {
                                work.record.state = JobState::Succeeded;
                                Ok(value)
                            }
                            Err(RuntimeError::Cancelled { partial }) => {
                                work.record.state = JobState::Cancelled;
                                work.record.partial_result = partial;
                                Err("Đã hủy tác vụ.".into())
                            }
                            Err(RuntimeError::FailedPartial { message, partial }) => {
                                work.record.state = JobState::Failed;
                                work.record.partial_result = Some(partial);
                                Err(redact(&message, &[]))
                            }
                            Err(error) => {
                                work.record.state = JobState::Failed;
                                Err(redact(&error.to_string(), &[]))
                            }
                        };
                        if let Ok(mut rows) = history.lock() {
                            if let Some(row) = rows.iter_mut().find(|row| row.id == work.record.id)
                            {
                                work.record.progress = row.progress.clone();
                                *row = work.record.clone();
                            }
                            retain_history(&mut rows);
                        }
                        let _ = events.send(JobEvent::Completed {
                            record: work.record,
                            result,
                        });
                    }
                }));
            }
        }
        Self {
            queues,
            events_tx,
            events,
            records,
            pending,
            workers,
        }
    }
    pub fn submit(
        &self,
        title: impl Into<String>,
        resource: Resource,
        task: impl FnOnce(TaskContext) -> Result<Value, RuntimeError> + Send + 'static,
    ) -> Result<String, RuntimeError> {
        let record = JobRecord {
            id: uuid::Uuid::new_v4().simple().to_string(),
            title: title.into(),
            state: JobState::Queued,
            progress: String::new(),
            partial_result: None,
            cancel: CancelToken::new(),
        };
        let index = match resource {
            Resource::General => 0,
            Resource::Render => 1,
            Resource::Asr => 2,
        };
        let id = record.id.clone();
        // Store before enqueueing, so an immediately completing worker cannot race its registration.
        self.records
            .lock()
            .map_err(|_| RuntimeError::Failed("Task mutex poisoned".into()))?
            .push_back(record.clone());
        let _ = self.events_tx.send(JobEvent::Submitted(record.clone()));
        if self.queues[index]
            .try_send(Work {
                record,
                task: Box::new(task),
            })
            .is_err()
        {
            if let Ok(mut rows) = self.records.lock() {
                rows.retain(|row| row.id != id);
            }
            return Err(RuntimeError::Failed(
                "Hàng đợi tác vụ đã đầy; chờ tác vụ hiện tại hoàn tất.".into(),
            ));
        }
        Ok(id)
    }
    pub fn cancel(&self, id: &str) {
        if let Ok(rows) = self.records.lock()
            && let Some(row) = rows.iter().find(|row| row.id == id)
        {
            row.cancel.cancel();
        }
    }
    pub fn cancel_all(&self) {
        if let Ok(rows) = self.records.lock() {
            for row in rows.iter().filter(|row| row.state.active()) {
                row.cancel.cancel();
            }
        }
    }
    pub fn records(&self) -> Result<Vec<JobRecord>, RuntimeError> {
        Ok(self
            .records
            .lock()
            .map_err(|_| RuntimeError::Failed("Task mutex poisoned".into()))?
            .iter()
            .cloned()
            .collect())
    }
    pub fn drain_events(&self) -> Vec<JobEvent> {
        // The UI calls this on its repaint timer. A single early progress report
        // must be delivered even if its worker is subsequently blocked on I/O.
        if let Ok(pending) = self.pending.lock() {
            for (id, progress) in pending.iter() {
                if let Ok(mut state) = progress.lock()
                    && !state.1.is_empty()
                    && state.0.elapsed() >= Duration::from_millis(150)
                {
                    let _ = self.events_tx.send(JobEvent::Progress {
                        id: id.clone(),
                        message: std::mem::take(&mut state.1),
                    });
                    state.0 = Instant::now();
                }
            }
        }
        self.events.try_iter().collect()
    }
    pub fn callback_failed(&self, id: &str, message: &str) {
        if let Ok(mut records) = self.records.lock()
            && let Some(record) = records.iter_mut().find(|record| record.id == id)
        {
            record.state = JobState::Failed;
            record.progress = redact(message, &[]);
        }
    }
    pub fn active(&self) -> bool {
        self.records
            .lock()
            .is_ok_and(|rows| rows.iter().any(|row| row.state.active()))
    }
}

impl Drop for Runtime {
    fn drop(&mut self) {
        self.cancel_all();
        self.queues.clear();
        for worker in self.workers.drain(..) {
            let _ = worker.join();
        }
    }
}
