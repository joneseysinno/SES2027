//! Reading in a process of its own, with limits on time and memory.

use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::thread;
use std::time::{Duration, Instant};

use cap::Cap;
use ses_ports::readings::{Bytes, FileReader, Reading};
use ses_ports::{SesError, SesResult};

use crate::read::{self, Part, Sum, VERSION};

/// The first argument that makes `ses-server` a reader.
pub const COMMAND: &str = "read-file";
/// Bytes sent at a time.
const PIECE: u64 = 1 << 20;
/// The most a reader may answer, bytes.
const MOST_ANSWER: usize = 96 << 20;

#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub time: Duration,
    /// Bytes of memory, the file itself among them.
    pub memory: usize,
    /// Larger files are not read.
    pub size: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self { time: Duration::from_secs(180), memory: 1536 << 20, size: 300 << 20 }
    }
}

/// Reads each file in a new process of `program`, which must call [`serve`].
pub struct Apart {
    pub program: PathBuf,
    pub limits: Limits,
}

impl FileReader for Apart {
    fn version(&self) -> u32 {
        VERSION
    }

    fn reads(&self, media: &str) -> bool {
        read::reads(media)
    }

    fn read(&self, media: &str, size: u64, bytes: &mut Bytes<'_>) -> SesResult<(Reading, Vec<u8>)> {
        let mut sum = Sum::default();
        if size > self.limits.size {
            sum.reading.problem = format!("The file is over {} MB, so its words cannot be searched.", self.limits.size >> 20);
            return Ok((sum.reading, sum.picture));
        }
        let failed = |e: io::Error| SesError::Internal(format!("the file reader did not start: {e}"));
        let mut command = Command::new(&self.program);
        command
            .args([COMMAND, media, &self.limits.memory.to_string()])
            // Nothing of the server's settings, passwords among them.
            .env_clear()
            .current_dir(std::env::temp_dir())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        // Windows programs do not start without it.
        if let Some(root) = std::env::var_os("SystemRoot") {
            command.env("SystemRoot", root);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            // No window, and after everybody's work.
            command.creation_flags(0x0800_0000 | 0x0000_4000);
        }
        let mut child = command.spawn().map_err(failed)?;
        let (mut to, mut from) = (child.stdin.take().expect("piped"), child.stdout.take().expect("piped"));
        let end = Instant::now() + self.limits.time;
        let (tell, heard) = channel();
        let (sent, late) = thread::scope(|s| {
            let sending = s.spawn(move || -> SesResult<()> {
                let mut at = 0;
                while at < size {
                    let piece = bytes(at, PIECE.min(size - at))?;
                    if piece.is_empty() {
                        return Err(SesError::Internal("the stored file is shorter than its record".into()));
                    }
                    at += piece.len() as u64;
                    // A reader that is gone has said why, or its end says it.
                    if to.write_all(&piece).is_err() {
                        break;
                    }
                }
                Ok(())
            });
            s.spawn(move || {
                let mut left = MOST_ANSWER;
                while let Some(part) = hear(&mut from, &mut left) {
                    if tell.send(part).is_err() {
                        break;
                    }
                }
            });
            let late = loop {
                match heard.recv_timeout(end.saturating_duration_since(Instant::now())) {
                    Ok(part) => sum.add(part),
                    Err(RecvTimeoutError::Disconnected) => break false,
                    Err(RecvTimeoutError::Timeout) => break true,
                }
            };
            // Ends both threads, should they still wait for it.
            let _ = child.kill();
            let _ = child.wait();
            (sending.join().unwrap_or_else(|_| Err(SesError::Internal("sending a file to its reader failed".into()))), late)
        });
        sent?;
        if !sum.done {
            let why = if late { "It takes too long to read." } else { "It could not be read to the end." };
            let rest = if sum.reading.words.is_empty() { "" } else { " Only its first pages can be searched." };
            sum.reading.problem = format!("{why}{rest}");
        }
        Ok((sum.reading, sum.picture))
    }
}

/// The next part, or nothing when the reader is done, gone or talks nonsense.
fn hear(from: &mut impl Read, left: &mut usize) -> Option<Part> {
    let mut len = [0; 4];
    from.read_exact(&mut len).ok()?;
    let len = u32::from_le_bytes(len) as usize;
    *left = left.checked_sub(len)?;
    let mut bytes = vec![0; len];
    from.read_exact(&mut bytes).ok()?;
    minicbor::decode(&bytes).ok()
}

/// Be the reader when this process was started as one. Answers whether it
/// was. `heap` is the program's allocator: past its limit the process ends.
pub fn serve<A>(heap: &'static Cap<A>) -> bool {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [command, media, memory] = args.as_slice() else { return false };
    if command != COMMAND {
        return false;
    }
    let _ = heap.set_limit(memory.parse().unwrap_or(Limits::default().memory));
    let media = media.clone();
    // Windows gives the first thread little stack, and files nest deep.
    let reading = thread::Builder::new().stack_size(32 << 20).spawn(move || {
        let mut bytes = Vec::new();
        if io::stdin().lock().read_to_end(&mut bytes).is_err() {
            return;
        }
        let mut out = io::stdout().lock();
        read::read(&media, &bytes, &mut |part| {
            let part = minicbor::to_vec(&part).expect("a part has a form");
            let said = out.write_all(&(part.len() as u32).to_le_bytes()).and_then(|()| out.write_all(&part)).and_then(|()| out.flush());
            if said.is_err() {
                // Nobody listens any more.
                std::process::exit(1);
            }
        });
    });
    let whole = reading.is_ok_and(|r| r.join().is_ok());
    std::process::exit(i32::from(!whole));
}
