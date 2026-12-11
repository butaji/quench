//! Synchronous child pipes have one OS owner and one bounded poll loop.
use std::{
    fs::File,
    io::{self, Read, Write},
    os::fd::{AsRawFd, OwnedFd},
    process::{Child, ChildStdin, ExitStatus, Output},
    time::{Duration, Instant},
};

// libuv's synchronous read allocation: retain the observed block on overflow.
const PIPE_READ_BYTES: usize = 64 * 1024;
// A child without parent pipe endpoints still needs deadline-aware reaping.
const EXIT_POLL_MILLIS: i32 = 1;
const NANOS_PER_MILLI: u32 = Duration::from_millis(1).subsec_nanos();
use crate::modules::child_process_class_shared_vm::STDERR;
use crate::modules::child_process_class_shared_vm::STDIN;
use crate::modules::child_process_class_shared_vm::STDOUT;
const CHANNELS: usize = super::child_process_stdio_shared_vm::STANDARD_CHANNELS;

pub(crate) struct CollectedOutput {
    pub(crate) output: Output,
    pub(crate) error: Option<i32>,
}

pub(crate) fn collect(
    child: Child,
    max_buffer: f64,
    timeout: Option<Duration>,
    kill_signal: i32,
    input: &[u8],
) -> io::Result<CollectedOutput> {
    let session = Session::new(child, max_buffer, timeout, kill_signal, input);
    if let Err(error) = session.set_nonblocking() {
        session.abort();
        return Err(error);
    }
    session.run()
}

/// The three parent endpoints and the bookkeeping of one blocking collection.
struct Session<'a> {
    child: Child,
    stdin: Option<ChildStdin>,
    stdout_pipe: Option<File>,
    stderr_pipe: Option<File>,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
    input: &'a [u8],
    input_offset: usize,
    max_buffer: f64,
    kill_signal: i32,
    deadline: Option<Instant>,
    // Node's runner errors take precedence over a pipe's first error.
    error: Option<i32>,
    pipe_error: Option<i32>,
}

impl<'a> Session<'a> {
    fn new(
        mut child: Child,
        max_buffer: f64,
        timeout: Option<Duration>,
        kill_signal: i32,
        input: &'a [u8],
    ) -> Self {
        let stdin = child.stdin.take().filter(|_| !input.is_empty());
        let stdout_pipe = child
            .stdout
            .take()
            .map(|pipe| File::from(OwnedFd::from(pipe)));
        let stderr_pipe = child
            .stderr
            .take()
            .map(|pipe| File::from(OwnedFd::from(pipe)));
        Self {
            child,
            stdin,
            stdout_pipe,
            stderr_pipe,
            stdout: Vec::new(),
            stderr: Vec::new(),
            input,
            input_offset: 0,
            max_buffer,
            kill_signal,
            deadline: timeout.and_then(|duration| Instant::now().checked_add(duration)),
            error: None,
            pipe_error: None,
        }
    }

    fn set_nonblocking(&self) -> io::Result<()> {
        if let Some(pipe) = &self.stdin {
            nonblocking(pipe.as_raw_fd())?;
        }
        if let Some(pipe) = &self.stdout_pipe {
            nonblocking(pipe.as_raw_fd())?;
        }
        if let Some(pipe) = &self.stderr_pipe {
            nonblocking(pipe.as_raw_fd())?;
        }
        Ok(())
    }

    /// Reap a child whose pipes could not be prepared.
    fn abort(mut self) {
        let mut ignored = None;
        terminate(&self.child, self.kill_signal, &mut ignored);
        self.close_pipes();
        let _ = self.child.wait();
    }

    fn close_pipes(&mut self) {
        self.stdin = None;
        self.stdout_pipe = None;
        self.stderr_pipe = None;
    }

    fn run(mut self) -> io::Result<CollectedOutput> {
        loop {
            let status = match self.child.try_wait() {
                Ok(status) => status,
                Err(failure) => {
                    self.error = Some(errno_of(&failure));
                    break;
                }
            };
            if let Some(status) = status.filter(|_| self.all_pipes_closed()) {
                return Ok(self.finish(status));
            }
            if self
                .deadline
                .is_some_and(|deadline| Instant::now() >= deadline)
            {
                self.error = Some(libc::ETIMEDOUT);
                break;
            }
            let mut poll = self.poll_set();
            let no_pipes = poll.iter().all(|pipe| pipe.fd < 0);
            if no_pipes && self.deadline.is_none() {
                let status = self.child.wait()?;
                return Ok(self.finish(status));
            }
            match poll_channels(&mut poll, self.poll_timeout(no_pipes)) {
                Ok(()) => self.service(&poll),
                Err(failure) if failure.kind() == io::ErrorKind::Interrupted => {}
                Err(failure) => {
                    self.error = Some(errno_of(&failure));
                    break;
                }
            }
            if self.error.is_some() {
                break;
            }
        }
        self.finish_after_loop()
    }

    fn all_pipes_closed(&self) -> bool {
        self.stdin.is_none() && self.stdout_pipe.is_none() && self.stderr_pipe.is_none()
    }

    fn poll_set(&self) -> [libc::pollfd; CHANNELS] {
        let mut poll = [libc::pollfd {
            fd: -1,
            events: 0,
            revents: 0,
        }; CHANNELS];
        if let Some(pipe) = &self.stdin {
            poll[STDIN] = poll_entry(pipe.as_raw_fd(), libc::POLLOUT);
        }
        if let Some(pipe) = &self.stdout_pipe {
            poll[STDOUT] = poll_entry(pipe.as_raw_fd(), libc::POLLIN);
        }
        if let Some(pipe) = &self.stderr_pipe {
            poll[STDERR] = poll_entry(pipe.as_raw_fd(), libc::POLLIN);
        }
        poll
    }

    /// Milliseconds to block in `poll`: a short exit poll without pipes, else the remaining deadline.
    fn poll_timeout(&self, no_pipes: bool) -> i32 {
        if no_pipes {
            return EXIT_POLL_MILLIS;
        }
        self.deadline.map_or(-1, |deadline| {
            let remaining = deadline.saturating_duration_since(Instant::now());
            remaining
                .as_millis()
                .saturating_add(u128::from(remaining.subsec_nanos() % NANOS_PER_MILLI != 0))
                .min(i32::MAX as u128) as i32
        })
    }

    fn service(&mut self, poll: &[libc::pollfd; CHANNELS]) {
        if poll[STDIN].revents != 0 {
            self.write_stdin();
        }
        for index in [STDOUT, STDERR] {
            if poll[index].revents == 0 {
                continue;
            }
            self.read_channel(index);
            if self.exceeds_max_buffer() {
                self.error = Some(libc::ENOBUFS);
                break;
            }
        }
    }

    fn write_stdin(&mut self) {
        let Some(pipe) = &mut self.stdin else {
            return;
        };
        match pipe.write(&self.input[self.input_offset..]) {
            Ok(length) => {
                self.input_offset += length;
                if self.input_offset == self.input.len() {
                    self.stdin = None;
                }
            }
            Err(error) if crate::io_transient::is_transient(error.kind()) => {}
            Err(failure) => {
                self.pipe_error.get_or_insert_with(|| errno_of(&failure));
                self.stdin = None;
            }
        }
    }

    fn read_channel(&mut self, index: usize) {
        let (pipe, bytes) = if index == STDOUT {
            (&mut self.stdout_pipe, &mut self.stdout)
        } else {
            (&mut self.stderr_pipe, &mut self.stderr)
        };
        let Some(reader) = pipe.as_mut() else {
            return;
        };
        let mut buffer = [0; PIPE_READ_BYTES];
        match reader.read(&mut buffer) {
            Ok(0) => *pipe = None,
            Ok(length) => bytes.extend_from_slice(&buffer[..length]),
            Err(error) if crate::io_transient::is_transient(error.kind()) => {}
            Err(failure) => {
                self.pipe_error.get_or_insert_with(|| errno_of(&failure));
                *pipe = None;
            }
        }
    }

    fn exceeds_max_buffer(&self) -> bool {
        self.max_buffer > 0.0
            && self.stdout.len().saturating_add(self.stderr.len()) as f64 > self.max_buffer
    }

    fn finish_after_loop(mut self) -> io::Result<CollectedOutput> {
        // Node closes every parent endpoint on timeout/overflow, including when a
        // grandchild holds a pipe after the direct child exits. Reap before return.
        if self.child.try_wait().unwrap_or(None).is_none() {
            terminate(&self.child, self.kill_signal, &mut self.error);
        }
        self.close_pipes();
        let status = self.child.wait()?;
        Ok(self.finish(status))
    }

    fn finish(self, status: ExitStatus) -> CollectedOutput {
        CollectedOutput {
            output: Output {
                status,
                stdout: self.stdout,
                stderr: self.stderr,
            },
            error: self.error.or(self.pipe_error),
        }
    }
}

fn poll_entry(fd: i32, events: i16) -> libc::pollfd {
    libc::pollfd {
        fd,
        events,
        revents: 0,
    }
}

fn poll_channels(poll: &mut [libc::pollfd; CHANNELS], timeout: i32) -> io::Result<()> {
    if unsafe { libc::poll(poll.as_mut_ptr(), poll.len() as libc::nfds_t, timeout) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

fn errno_of(failure: &io::Error) -> i32 {
    failure.raw_os_error().unwrap_or(libc::EIO)
}

fn nonblocking(fd: i32) -> io::Result<()> {
    let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
    if flags < 0 || unsafe { libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) } < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}
fn terminate(child: &Child, signal: i32, error: &mut Option<i32>) {
    if unsafe { libc::kill(child.id() as libc::pid_t, signal) } < 0 {
        let errno = io::Error::last_os_error()
            .raw_os_error()
            .unwrap_or(libc::EIO);
        if errno != libc::ESRCH {
            error.get_or_insert(errno);
            // Match Node's Kill fallback only when the requested signal fails.
            unsafe {
                libc::kill(child.id() as libc::pid_t, libc::SIGKILL);
            }
        }
    }
}
