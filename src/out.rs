//! printed text and the ways a command stops.
//!
//! `say` is print(): stdout, or whatever the current thread captures it with (the window's Details box,
//! the tests). `die` prints "error: ..." on stderr and gives the `Stop` to return.

use std::cell::RefCell;
use std::fmt;
use std::io::Write;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Stream {
    Out,
    Err,
}

type Sink = Box<dyn FnMut(Stream, &str)>;

thread_local! {
    static SINK: RefCell<Option<Sink>> = const { RefCell::new(None) };
}

/// send everything this thread prints to `sink` (None: back to stdout / stderr)
pub fn capture(sink: Option<Sink>) -> Option<Sink> {
    SINK.with(|s| std::mem::replace(&mut *s.borrow_mut(), sink))
}

pub fn write(stream: Stream, text: &str) {
    let done = SINK.with(|s| {
        if let Some(f) = s.borrow_mut().as_mut() {
            f(stream, text);
            true
        } else {
            false
        }
    });
    if !done {
        match stream {
            Stream::Out => {
                let mut o = std::io::stdout().lock();
                let _ = o.write_all(text.as_bytes());
                let _ = o.flush();
            }
            Stream::Err => {
                let mut o = std::io::stderr().lock();
                let _ = o.write_all(text.as_bytes());
                let _ = o.flush();
            }
        }
    }
}

pub fn say(text: impl AsRef<str>) {
    let mut s = text.as_ref().to_string();
    s.push('\n');
    write(Stream::Out, &s);
}

#[macro_export]
macro_rules! say {
    ($($arg:tt)*) => { $crate::out::say(format!($($arg)*)) };
}

/// why a command stopped before its end
#[derive(Debug, Clone, PartialEq)]
pub enum Stop {
    /// a refusal that was already explained on stderr ("error: ..."), with the exit code
    Exit(i32),
    /// a refusal with its own text (the sector guard), exit code 1
    Text(String),
    /// the device or a read failed and nobody could recover
    Io(String),
    /// anything else that went wrong
    Fail(String),
}

impl Stop {
    pub fn code(&self) -> i32 {
        match self {
            Stop::Exit(c) => *c,
            _ => 1,
        }
    }
}

impl fmt::Display for Stop {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Stop::Exit(c) => write!(f, "exit {c}"),
            Stop::Text(t) => write!(f, "{t}"),
            Stop::Io(t) => write!(f, "{t}"),
            Stop::Fail(t) => write!(f, "{t}"),
        }
    }
}

impl From<std::io::Error> for Stop {
    fn from(e: std::io::Error) -> Self {
        Stop::Io(e.to_string())
    }
}

pub type R<T> = Result<T, Stop>;

/// print "error: msg" and give the Stop to return
pub fn die(msg: impl AsRef<str>, code: i32) -> Stop {
    write(Stream::Err, &format!("error: {}\n", msg.as_ref()));
    Stop::Exit(code)
}

/// the message of a panic, for the screen
pub fn panic_text(p: Box<dyn std::any::Any + Send>) -> String {
    let msg = if let Some(s) = p.downcast_ref::<&str>() {
        s.to_string()
    } else if let Some(s) = p.downcast_ref::<String>() {
        s.clone()
    } else {
        "unknown error".into()
    };
    format!("internal error: {msg}")
}
