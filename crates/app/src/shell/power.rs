//! Sleep/resume and network changes. On the desktop they are found by polling (no Windows messages needed); on Android
//! the phone says when its network changes (`on_network`, from `ConnectivityManager`), so nothing wakes up to look.
//! Decisions: `pyxee_shell::power`.

use super::ShellState;
use crate::dto::TransportDto;
#[cfg(desktop)]
use crate::state::now_ms;
use crate::state::publish;
use pyxee_core::Command;
#[cfg(desktop)]
use pyxee_shell::power::ResumeDetector;
use pyxee_shell::power::{Action, NetState, NetworkWatcher, Situation, Trigger, decide};
#[cfg(desktop)]
use std::net::UdpSocket;
#[cfg(desktop)]
use std::time::Duration;
use tauri::{AppHandle, Manager};

#[cfg(desktop)]
const POLL: Duration = Duration::from_secs(2);
/// A gap this much longer than the poll interval means the machine was asleep (or frozen).
#[cfg(desktop)]
const GAP_MS: u64 = 8_000;

/// The network as last reported by the phone.
#[cfg(mobile)]
static WATCHER: std::sync::Mutex<Option<NetworkWatcher>> = std::sync::Mutex::new(None);

/// The phone's default network changed (or was reported for the first time): what the desktop's poll would notice,
/// handled the same way (a song that failed for want of a network is tried again when one comes back).
#[cfg(mobile)]
pub fn on_network(app: &AppHandle, now: NetState) {
    let event = {
        let Ok(mut guard) = WATCHER.lock() else {
            return;
        };
        guard.get_or_insert_with(NetworkWatcher::new).observe(now)
    };
    if let Some(ev) = event {
        log::info!("network: {ev:?}");
        handle(app, Trigger::Net(ev));
    }
}

#[cfg(desktop)]
pub fn spawn(app: AppHandle) {
    std::thread::spawn(move || {
        let mut resume = ResumeDetector::new(GAP_MS);
        let mut net = NetworkWatcher::new();
        let mut ticks: u64 = 0;
        loop {
            std::thread::sleep(POLL);
            ticks += 1;
            // The second clock is "how much time should have passed": a wall clock that ran ahead of it
            // means this thread did not run, which is exactly what sleep and hibernate do.
            let wall = now_ms().max(0) as u64;
            if let Some(slept) = resume.tick(wall, ticks * POLL.as_millis() as u64) {
                log::info!("the PC woke up after about {} s", slept / 1000);
                handle(&app, Trigger::Resumed);
            }
            if let Some(ev) = net.observe(probe()) {
                log::info!("network: {ev:?}");
                handle(&app, Trigger::Net(ev));
            }
        }
    });
}

/// The local address a UDP socket would use to reach `target` (no packet is sent: `connect` only picks a route).
#[cfg(desktop)]
fn route_to(bind: &str, target: &str) -> std::io::Result<std::net::SocketAddr> {
    let socket = UdpSocket::bind(bind)?;
    socket.connect(target)?;
    socket.local_addr()
}

/// Is there a route out, and through which local address? IPv4 is asked first; a network that has only IPv6 (some mobile
/// and university networks) has no IPv4 route, and would otherwise read as offline all day.
#[cfg(desktop)]
fn probe() -> NetState {
    let local = route_to("0.0.0.0:0", "1.1.1.1:53")
        .or_else(|_| route_to("[::]:0", "[2606:4700:4700::1111]:53"));
    match local {
        Ok(addr) => NetState {
            online: true,
            local_addr: Some(addr.ip().to_string()),
        },
        Err(_) => NetState {
            online: false,
            local_addr: None,
        },
    }
}

fn situation(app: &AppHandle) -> Situation {
    let Some(state) = app.try_state::<crate::state::AppState>() else {
        return Situation::Other;
    };
    let p = state.player();
    match crate::dto::state_dto(&p).transport {
        TransportDto::Playing { .. } => Situation::Playing,
        TransportDto::Failed { failure, .. } => {
            use crate::dto::FailureDto::{Expired, Offline, RateLimited};
            if matches!(failure, Offline | RateLimited | Expired { .. }) {
                Situation::FailedRetryable
            } else {
                Situation::Other
            }
        }
        _ => Situation::Other,
    }
}

fn handle(app: &AppHandle, trigger: Trigger) {
    if app.try_state::<ShellState>().is_none() {
        return;
    }
    for action in decide(trigger, situation(app)) {
        match action {
            Action::Retry => publish(app, |p| p.command(Command::Retry)),
            Action::Notice(message) => {
                let _ = super::emit_noted(
                    app,
                    crate::state::NOTICE_EVENT,
                    crate::dto::NoticeDto {
                        message: message.to_string(),
                    },
                );
            }
        }
    }
}

#[cfg(all(test, desktop))]
mod tests {
    use super::route_to;

    #[test]
    fn a_route_names_the_local_address_it_would_use() {
        let addr = route_to("127.0.0.1:0", "127.0.0.1:9").unwrap();
        assert!(addr.ip().is_loopback());
    }

    #[test]
    fn an_address_family_mismatch_is_no_route() {
        // An IPv4 socket cannot reach an IPv6 target: that is what makes the probe try the other family next.
        assert!(route_to("0.0.0.0:0", "[::1]:9").is_err());
    }
}
