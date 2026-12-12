use crate::{CancelToken, RuntimeError};
use crossbeam_channel::{Receiver, bounded};
use std::{
    ffi::OsString,
    io::{Read, Write},
    path::PathBuf,
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

#[derive(Debug, Clone)]
pub struct ProcessSpec {
    pub program: PathBuf,
    pub args: Vec<OsString>,
    pub stdin: Option<Vec<u8>>,
    pub timeout: Duration,
    pub max_capture: usize,
}

impl ProcessSpec {
    pub fn new(program: impl Into<PathBuf>) -> Self {
        Self {
            program: program.into(),
            args: Vec::new(),
            stdin: None,
            timeout: Duration::from_secs(120),
            max_capture: 1024 * 1024,
        }
    }
}

#[derive(Debug)]
pub struct ProcessOutput {
    pub status: i32,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    pub truncated: bool,
}

enum Chunk {
    Stdout(Vec<u8>),
    Stderr(Vec<u8>),
    InputError(std::io::Error),
}

struct OwnedChild {
    child: Child,
    finished: bool,
}

impl std::ops::Deref for OwnedChild {
    type Target = Child;
    fn deref(&self) -> &Self::Target {
        &self.child
    }
}

impl std::ops::DerefMut for OwnedChild {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.child
    }
}

impl Drop for OwnedChild {
    fn drop(&mut self) {
        if !self.finished {
            signal_tree(&mut self.child, true);
            let _ = self.child.wait();
        }
    }
}

fn reader(
    mut stream: impl Read + Send + 'static,
    output: crossbeam_channel::Sender<Chunk>,
    stdout: bool,
) -> thread::JoinHandle<()> {
    thread::spawn(move || {
        let mut buffer = [0; 8192];
        loop {
            match stream.read(&mut buffer) {
                Ok(0) => break,
                Ok(count) => {
                    let bytes = buffer[..count].to_vec();
                    if output
                        .send(if stdout {
                            Chunk::Stdout(bytes)
                        } else {
                            Chunk::Stderr(bytes)
                        })
                        .is_err()
                    {
                        break;
                    }
                }
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => break,
            }
        }
    })
}

fn signal_tree(child: &mut Child, force: bool) {
    #[cfg(unix)]
    {
        use nix::{
            sys::signal::{Signal, killpg},
            unistd::Pid,
        };
        if let Ok(pid) = i32::try_from(child.id()) {
            let _ = killpg(
                Pid::from_raw(pid),
                if force {
                    Signal::SIGKILL
                } else {
                    Signal::SIGTERM
                },
            );
        }
    }
    #[cfg(windows)]
    {
        // taskkill is an OS utility; /T owns the descendants, not only the parent.
        let mut command = Command::new("taskkill");
        command.args(["/PID", &child.id().to_string(), "/T"]);
        if force {
            command.arg("/F");
        }
        command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        if let Ok(mut killer) = command.spawn() {
            let deadline = Instant::now() + Duration::from_secs(5);
            while killer.try_wait().ok().flatten().is_none() && Instant::now() < deadline {
                thread::sleep(Duration::from_millis(10));
            }
            let _ = killer.kill();
            let _ = killer.wait();
        }
    }
    if force {
        let _ = child.kill();
    }
}

fn append_tail(target: &mut Vec<u8>, bytes: &[u8], limit: usize) -> bool {
    let excess = target
        .len()
        .saturating_add(bytes.len())
        .saturating_sub(limit);
    if excess == 0 {
        target.extend_from_slice(bytes);
        return false;
    }
    if bytes.len() >= limit {
        target.clear();
        target.extend_from_slice(&bytes[bytes.len() - limit..]);
    } else {
        target.drain(..excess);
        target.extend_from_slice(bytes);
    }
    true
}

fn consume(
    chunk: Chunk,
    result: &mut ProcessOutput,
    spec: &ProcessSpec,
    pending: &mut Vec<u8>,
    progress: &mut Option<&mut dyn FnMut(&str)>,
) {
    match chunk {
        Chunk::Stdout(bytes) => {
            result.truncated |= append_tail(&mut result.stdout, &bytes, spec.max_capture);
            if progress.is_some() {
                result.truncated |= append_tail(pending, &bytes, spec.max_capture);
            }
        }
        Chunk::Stderr(bytes) => {
            result.truncated |= append_tail(&mut result.stderr, &bytes, spec.max_capture)
        }
        Chunk::InputError(error) => {
            if error.kind() != std::io::ErrorKind::BrokenPipe {
                result.truncated |= append_tail(
                    &mut result.stderr,
                    error.to_string().as_bytes(),
                    spec.max_capture,
                );
            }
        }
    }
}

fn flush_output(
    pending: &mut Vec<u8>,
    progress: &mut Option<&mut dyn FnMut(&str)>,
    final_chunk: bool,
) -> Result<(), RuntimeError> {
    if pending.is_empty() {
        return Ok(());
    }
    if let Some(callback) = progress {
        let mut decoded = String::new();
        let mut count = 0;
        while count < pending.len() {
            match std::str::from_utf8(&pending[count..]) {
                Ok(text) => {
                    decoded.push_str(text);
                    count = pending.len();
                }
                Err(error) => {
                    let valid = error.valid_up_to();
                    decoded.push_str(&String::from_utf8_lossy(&pending[count..count + valid]));
                    count += valid;
                    if let Some(length) = error.error_len() {
                        decoded.push('�');
                        count += length;
                    } else if final_chunk {
                        decoded.push('�');
                        count = pending.len();
                    } else {
                        break;
                    }
                }
            }
        }
        if !decoded.is_empty() {
            callback(&decoded);
        }
        pending.drain(..count);
    }
    Ok(())
}

pub fn run_process(
    spec: &ProcessSpec,
    cancel: &CancelToken,
    progress: Option<&mut dyn FnMut(&str)>,
) -> Result<ProcessOutput, RuntimeError> {
    run_process_with_environment(spec, cancel, progress, None, &[])
}

pub fn run_process_with_environment(
    spec: &ProcessSpec,
    cancel: &CancelToken,
    mut progress: Option<&mut dyn FnMut(&str)>,
    cwd: Option<&std::path::Path>,
    environment: &[(OsString, OsString)],
) -> Result<ProcessOutput, RuntimeError> {
    cancel.check()?;
    if spec.max_capture < 4096 {
        return Err(RuntimeError::Failed(
            "Output buffer must be at least 4096 bytes".into(),
        ));
    }
    let mut command = Command::new(&spec.program);
    if let Some(directory) = cwd {
        command.current_dir(directory);
    }
    command.envs(environment.iter().cloned());
    command
        .args(&spec.args)
        .stdin(if spec.stdin.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0200);
    }
    let mut child = OwnedChild {
        child: command.spawn()?,
        finished: false,
    };
    let started = Instant::now();
    let (sender, receiver) = bounded(32);
    let mut readers = Vec::new();
    if let Some(stream) = child.stdout.take() {
        readers.push(reader(stream, sender.clone(), true));
    }
    if let Some(stream) = child.stderr.take() {
        readers.push(reader(stream, sender.clone(), false));
    }
    let writer = if let Some(data) = &spec.stdin {
        child.stdin.take().map(|mut input| {
            let data = data.clone();
            let output = sender.clone();
            thread::spawn(move || {
                if let Err(error) = input.write_all(&data) {
                    let _ = output.send(Chunk::InputError(error));
                }
            })
        })
    } else {
        None
    };
    drop(sender);
    let mut output = ProcessOutput {
        status: -1,
        stdout: Vec::new(),
        stderr: Vec::new(),
        truncated: false,
    };
    let mut pending = Vec::new();
    let mut stop: Option<(Instant, RuntimeError)> = None;
    let mut exited = None;
    let mut emitted = Instant::now();
    loop {
        if stop.is_none() && (cancel.is_cancelled() || started.elapsed() > spec.timeout) {
            stop = Some((
                Instant::now(),
                if cancel.is_cancelled() {
                    RuntimeError::Cancelled { partial: None }
                } else {
                    RuntimeError::Timeout
                },
            ));
            signal_tree(&mut child, false);
        }
        if stop
            .as_ref()
            .is_some_and(|(time, _)| time.elapsed() > Duration::from_millis(300))
        {
            signal_tree(&mut child, true);
        }
        match receiver.recv_timeout(Duration::from_millis(20)) {
            Ok(chunk) => consume(chunk, &mut output, spec, &mut pending, &mut progress),
            Err(crossbeam_channel::RecvTimeoutError::Timeout) => {}
            Err(crossbeam_channel::RecvTimeoutError::Disconnected) if exited.is_some() => break,
            Err(crossbeam_channel::RecvTimeoutError::Disconnected) => {
                thread::sleep(Duration::from_millis(10))
            }
        }
        if stop.is_none() && emitted.elapsed() >= Duration::from_millis(100) {
            flush_output(&mut pending, &mut progress, false)?;
            emitted = Instant::now();
        }
        if exited.is_none() {
            if let Some(status) = child.try_wait()? {
                output.status = status.code().unwrap_or(-1);
                exited = Some(Instant::now());
            }
        } else if exited.is_some_and(|time| time.elapsed() > Duration::from_millis(500)) {
            // Descendants holding inherited output handles cannot outlive this owned invocation.
            signal_tree(&mut child, true);
        }
        if exited.is_some_and(|time| time.elapsed() > Duration::from_secs(2)) {
            break;
        }
    }
    let _ = child.wait()?;
    child.finished = true;
    drop(receiver);
    let cleanup = Instant::now() + Duration::from_millis(500);
    for handle in readers {
        while !handle.is_finished() && Instant::now() < cleanup {
            thread::sleep(Duration::from_millis(5));
        }
        if handle.is_finished() {
            handle
                .join()
                .map_err(|_| RuntimeError::Failed("Luồng đọc tiến trình bị lỗi.".into()))?;
        }
    }
    if let Some(handle) = writer {
        while !handle.is_finished() && Instant::now() < cleanup {
            thread::sleep(Duration::from_millis(5));
        }
        if handle.is_finished() {
            handle
                .join()
                .map_err(|_| RuntimeError::Failed("Luồng ghi tiến trình bị lỗi.".into()))?;
        }
    }
    if let Some((_, error)) = stop {
        Err(error)
    } else {
        flush_output(&mut pending, &mut progress, true)?;
        Ok(output)
    }
}

pub fn drain_pending(receiver: &Receiver<Vec<u8>>) -> Vec<Vec<u8>> {
    receiver.try_iter().collect()
}
