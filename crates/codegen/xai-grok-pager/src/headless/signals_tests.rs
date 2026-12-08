use std::pin::pin;
use std::sync::Arc;
use std::task::{Context, Poll, Waker};
use std::time::Duration;

use pretty_assertions::assert_eq;
use tokio::sync::mpsc;

use super::{
    HeadlessSignals, SignalRoute, SignalSource, forced_exit_code, route_signal, spawn_watcher,
};

impl SignalSource for mpsc::UnboundedReceiver<i32> {
    async fn next_code(&mut self) -> i32 {
        self.recv().await.expect("the test holds the sender")
    }
}

fn uninstalled_signals() -> HeadlessSignals {
    HeadlessSignals {
        handoff: Arc::default(),
    }
}

#[test]
fn signal_parked_while_deferred_is_claimed_on_release() {
    let signals = uninstalled_signals();
    let deferred_exit = signals.defer_exit();

    assert_eq!(SignalRoute::Pending, route_signal(&signals.handoff, 143));
    assert_eq!(Some(143), deferred_exit.release());
}

#[test]
fn deferred_turn_wakes_only_once_a_signal_is_parked() {
    let signals = uninstalled_signals();
    let deferred_exit = signals.defer_exit();
    let mut signalled = pin!(deferred_exit.signalled());
    let mut context = Context::from_waker(Waker::noop());

    assert_eq!(Poll::Pending, signalled.as_mut().poll(&mut context));
    assert_eq!(SignalRoute::Pending, route_signal(&signals.handoff, 130));
    assert_eq!(Poll::Ready(()), signalled.as_mut().poll(&mut context));
}

#[tokio::test(start_paused = true)]
async fn parked_signal_exits_with_its_code_once_the_grace_expires() {
    let signals = uninstalled_signals();
    let _deferred_exit = signals.defer_exit();
    let (sender, mut received) = mpsc::unbounded_channel();
    let forced = pin!(forced_exit_code(&mut received, &signals.handoff));

    sender.send(143).expect("the receiver is alive");
    // Paused time auto-advances to the grace timer, so the wait ends with
    // the parked code instead of hanging until a second signal or SIGKILL.
    let after_grace = tokio::time::timeout(Duration::from_secs(24 * 60 * 60), forced).await;
    assert_eq!(Some(143), after_grace.ok());
}

#[tokio::test(start_paused = true)]
async fn second_signal_during_the_grace_exits_at_once() {
    let signals = uninstalled_signals();
    let _deferred_exit = signals.defer_exit();
    let (sender, mut received) = mpsc::unbounded_channel();
    let forced = pin!(forced_exit_code(&mut received, &signals.handoff));

    sender.send(143).expect("the receiver is alive");
    sender.send(130).expect("the receiver is alive");
    let after_second_signal = tokio::time::timeout(Duration::from_secs(1), forced).await;
    assert_eq!(Some(130), after_second_signal.ok());
}

#[tokio::test(flavor = "current_thread")]
async fn signal_exits_while_the_run_blocks_its_only_worker() {
    let (sender, received) = mpsc::unbounded_channel();
    let (exited, exit_code) = std::sync::mpsc::channel();
    spawn_watcher(
        move || received,
        Arc::default(),
        move |code| {
            exited.send(code).expect("the test waits for the exit");
        },
    )
    .await
    .expect("the watcher starts");

    sender.send(143).expect("the watcher is listening");

    assert_eq!(Ok(143), exit_code.recv_timeout(Duration::from_secs(5)));
}

#[tokio::test(flavor = "current_thread")]
async fn parked_signal_exits_through_the_real_watcher_after_the_grace() {
    let signals = uninstalled_signals();
    let _deferred_exit = signals.defer_exit();
    let (sender, received) = mpsc::unbounded_channel();
    let (exited, exit_code) = std::sync::mpsc::channel();
    spawn_watcher(
        move || received,
        Arc::clone(&signals.handoff),
        move |code| {
            exited.send(code).expect("the test waits for the exit");
        },
    )
    .await
    .expect("the watcher starts");

    sender.send(143).expect("the watcher is listening");

    // Real thread, real timers, the production 10s grace: a watcher
    // runtime built without timers panics on the grace sleep instead
    // (that is how 0.11.1 failed its first live stop signal).
    assert_eq!(Ok(143), exit_code.recv_timeout(Duration::from_secs(20)));
}

#[cfg(unix)]
#[tokio::test(flavor = "current_thread")]
async fn install_claims_every_mapped_signal() {
    let _signals = HeadlessSignals::install()
        .await
        .expect("the watcher starts");

    let unclaimed: Vec<libc::c_int> = [libc::SIGINT, libc::SIGTERM, libc::SIGHUP]
        .into_iter()
        .filter(|signal| {
            let mut action: libc::sigaction = unsafe { std::mem::zeroed() };
            assert_eq!(0, unsafe {
                libc::sigaction(*signal, std::ptr::null(), &mut action)
            });
            action.sa_sigaction == libc::SIG_DFL
        })
        .collect();

    assert_eq!(Vec::<libc::c_int>::new(), unclaimed);
}
