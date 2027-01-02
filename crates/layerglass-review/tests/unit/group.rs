#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use super::*;
use std::io::Read;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::process::Stdio;

#[test]
fn stopping_an_exited_group_before_wait_is_not_a_permission_failure() {
    for _ in 0..8 {
        let child = Command::new("/usr/bin/true")
            .process_group(0)
            .spawn()
            .unwrap();
        let mut group = Group {
            child,
            finished: false,
        };
        let pid = Pid::from_child(&group.child);
        let start = Instant::now();
        while test_kill_process_group(pid).is_ok() && start.elapsed() < Duration::from_secs(1) {
            thread::sleep(POLL);
        }
        let stopped = group.stop();
        group.child.wait().unwrap();
        assert!(stopped.unwrap().success());
    }
}

/// After a forced stop, the leader may exit between the exit status check and the process group
/// check. Stopping a batch at once gives this race multiple chances to occur.
#[test]
fn a_leader_that_dies_between_the_two_checks_still_stops_cleanly() {
    thread::scope(|scope| {
        for _ in 0..64 {
            scope.spawn(|| {
                let mut group = Group::spawn(
                    Command::new("/bin/sh")
                        .args(["-c", "trap '' TERM; echo ready; exec sleep 30"])
                        .stdout(Stdio::piped()),
                )
                .unwrap();
                let mut ready = [0; 6];
                let output = group.child.stdout.as_mut().unwrap();
                output.read_exact(&mut ready).unwrap();
                assert_eq!(group.stop().unwrap().signal(), Some(9));
            });
        }
    });
}
