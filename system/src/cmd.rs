//! Running Debian's own programs: always a fixed program with separate arguments, never a shell.

use std::io::Write;
use std::process::{Command, Stdio};

/// What a request is answered with when it did not work: an HTTP status and one plain sentence.
#[derive(Debug)]
pub struct Fail(pub u16, pub String);

pub type Res<T> = Result<T, Fail>;

pub fn bad<T>(message: &str) -> Res<T> {
    Err(Fail(400, message.into()))
}

pub fn refused<T>(message: &str) -> Res<T> {
    Err(Fail(409, message.into()))
}

pub fn broke<T>(message: &str) -> Res<T> {
    Err(Fail(500, message.into()))
}

impl From<std::io::Error> for Fail {
    fn from(error: std::io::Error) -> Self {
        Fail(500, format!("Something on this device went wrong: {error}."))
    }
}

/// Runs a program for at most `seconds` and gives what it printed. What it complained about goes to the
/// journal, so nothing secret may ever be an argument.
pub fn run(args: &[&str], seconds: u32) -> Res<String> {
    run_with(args, "", seconds)
}

pub fn run_with(args: &[&str], input: &str, seconds: u32) -> Res<String> {
    let mut child = Command::new("timeout")
        .args(["-k", "5", &seconds.to_string()])
        .args(args)
        .env("LC_ALL", "C.UTF-8")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    // A program that does not read its input closes it early, which is no failure.
    let _ = child.stdin.take().unwrap().write_all(input.as_bytes());
    let out = child.wait_with_output()?;
    if out.status.success() {
        return Ok(String::from_utf8_lossy(&out.stdout).into_owned());
    }
    let complaint = String::from_utf8_lossy(&out.stderr).trim().to_owned();
    eprintln!("{} failed ({}): {complaint}", args[0], out.status);
    Err(Fail(500, format!("{} did not work: {}", args[0], complaint.lines().last().unwrap_or("no reason given"))))
}
