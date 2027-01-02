//! Gets the terminal environment from a login shell before each launch. Neither startup file output
//! nor environment contents enter the task record.

use std::collections::{BTreeMap, hash_map::RandomState};
use std::env;
use std::ffi::{OsStr, OsString};
use std::hash::BuildHasher;
use std::io::{self, Read};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use rustix::fs::{OFlags, fcntl_getfl, fcntl_setfl};

use super::{Cancel, group::Group};

const STANDARD: [&str; 6] = [
    "/opt/homebrew/bin",
    "/usr/local/bin",
    "/usr/bin",
    "/bin",
    "/usr/sbin",
    "/sbin",
];

/// Unix environment values can contain newlines and non-UTF-8 bytes.
pub(super) type Variables = BTreeMap<OsString, OsString>;

/// The login shell inherits only the variables needed to identify the user and run basic commands.
pub(super) fn minimal() -> Variables {
    let mut variables: Variables = ["USER", "LOGNAME", "TMPDIR", "LANG", "SHELL"]
        .into_iter()
        .filter_map(|k| Some((k.into(), env::var_os(k)?)))
        .collect();
    if let Some(home) = env::home_dir() {
        variables.insert("HOME".into(), home.into());
    }
    #[cfg(target_os = "macos")]
    variables
        .entry("SHELL".into())
        .or_insert_with(|| "/bin/zsh".into());
    variables
}

/// Still starts the tool with a minimal environment if the shell fails, times out, or is missing.
/// Commands installed by npm also need Node from the same installation directory.
pub(super) fn load(
    base: Variables,
    program: &Path,
    cancel: &Cancel,
    limit: Duration,
) -> io::Result<Variables> {
    if !program.is_absolute() {
        return Err(io::Error::other("the program path must be absolute"));
    }
    let mut variables = login(&base, cancel, limit).unwrap_or(base);
    let mut dirs = variables
        .get(OsStr::new("PATH"))
        .map(|path| env::split_paths(path).collect::<Vec<_>>())
        .unwrap_or_default();
    if let Some(parent) = program.parent() {
        dirs.push(parent.to_owned());
    }
    if let Some(modules) = program
        .ancestors()
        .find(|dir| dir.ends_with("lib/node_modules"))
        && let Some(prefix) = modules.parent().and_then(Path::parent)
    {
        dirs.push(prefix.join("bin"));
    }
    dirs.extend(STANDARD.map(PathBuf::from));
    variables.insert(
        "PATH".into(),
        env::join_paths(dirs).map_err(|_| io::Error::other("invalid program search path"))?,
    );
    Ok(variables)
}

/// Starts the shell in the home directory. Two generated markers delimit the environment output.
/// The shell receives no task content.
fn login(base: &Variables, cancel: &Cancel, limit: Duration) -> Option<Variables> {
    let shell = Path::new(base.get(OsStr::new("SHELL"))?);
    if !shell.is_absolute() {
        return None;
    }
    let begin = format!("LG{:016x}", RandomState::new().hash_one(()));
    let end = format!("LG{:016x}", RandomState::new().hash_one(()));
    let mut command = Command::new(shell);
    command
        .env_clear()
        .envs(base)
        .env("PATH", STANDARD.join(":"))
        .current_dir(base.get(OsStr::new("HOME"))?)
        .arg("-ilc")
        .arg(format!(
            "/usr/bin/printf '{begin}'; /usr/bin/env -0; /usr/bin/printf '{end}'"
        ))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut group = Group::spawn(&mut command).ok()?;
    let output = capture(&mut group, cancel, limit).ok()?;
    let start = output
        .windows(begin.len())
        .position(|s| s == begin.as_bytes())?
        + begin.len();
    let body = &output[start..];
    let stop = body.windows(end.len()).position(|s| s == end.as_bytes())?;
    let entries = body[..stop].strip_suffix(&[0])?;
    entries
        .split(|b| *b == 0)
        .map(|pair| {
            let split = pair.iter().position(|b| *b == b'=')?;
            (split > 0).then(|| {
                (
                    OsStr::from_bytes(&pair[..split]).to_owned(),
                    OsStr::from_bytes(&pair[split + 1..]).to_owned(),
                )
            })
        })
        .collect()
}

/// Cleans up child processes that inherit the pipes even after the parent exits. Limits output so
/// startup files that print endlessly can't exhaust memory.
fn capture(group: &mut Group, cancel: &Cancel, limit: Duration) -> io::Result<Vec<u8>> {
    let mut pipe = group.child.stdout.take().ok_or(io::ErrorKind::BrokenPipe)?;
    fcntl_setfl(&pipe, fcntl_getfl(&pipe)? | OFlags::NONBLOCK)?;
    let mut data = Vec::new();
    let mut buf = [0; 16384];
    let start = Instant::now();
    let mut exited = false;
    while start.elapsed() < limit && !cancel.is_cancelled() && data.len() < 4 * 1024 * 1024 {
        if !exited && group.child.try_wait()?.is_some() {
            if !group.stop()?.success() {
                return Err(io::ErrorKind::Interrupted.into());
            }
            exited = true;
        }
        match pipe.read(&mut buf) {
            Ok(0) if exited => return Ok(data),
            Ok(0) => (),
            Ok(n) => {
                data.extend_from_slice(&buf[..n]);
                continue;
            }
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => (),
            Err(error) => return Err(error),
        }
        thread::sleep(Duration::from_millis(10));
    }
    Err(io::ErrorKind::Interrupted.into())
}
