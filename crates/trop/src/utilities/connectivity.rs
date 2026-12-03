//! Trop/Utilities/Connectivity.swift: whether this computer can reach the
//! internet.
//!
//! Desktop difference: Swift listens to `NWPathMonitor`. Here the app asks
//! for the `route` every `CHECK_EVERY` and keeps the answer with `update`.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

static IS_OFFLINE: AtomicBool = AtomicBool::new(false);

pub struct Connectivity;

impl Connectivity {
    pub const CHECK_EVERY: Duration = Duration::from_secs(1);

    pub fn is_offline() -> bool {
        IS_OFFLINE.load(Ordering::Relaxed)
    }

    /// Takes two answers in a row. A dropped connection often comes back
    /// within a second, so only the second "no" counts as offline; the first
    /// "yes" counts as online. True when that changed something.
    pub fn update(before: bool, now: bool) -> bool {
        let is_offline = !now && (!before || Self::is_offline());
        IS_OFFLINE.swap(is_offline, Ordering::Relaxed) != is_offline
    }

    /// This computer's IPv4 and IPv6 addresses on its way to the internet,
    /// if it knows one. Connecting a UDP socket only looks the way up and
    /// sends nothing. The addresses are kept for documentation, so nobody
    /// owns them.
    // ponytail: a router without internet still counts, as on iOS; failed
    // songs are skipped either way.
    pub fn route() -> [Option<IpAddr>; 2] {
        let from_here = |from: SocketAddr, to: SocketAddr| {
            let socket = UdpSocket::bind(from).ok()?;
            socket.connect(to).ok()?;
            Some(socket.local_addr().ok()?.ip())
        };
        let v4 = Ipv4Addr::new(192, 0, 2, 1);
        let v6 = Ipv6Addr::new(0x2001, 0xdb8, 0, 0, 0, 0, 0, 1);
        [
            from_here(
                (Ipv4Addr::UNSPECIFIED, 0).into(),
                (v4, PORT_FOR_LOOKUP).into(),
            ),
            from_here(
                (Ipv6Addr::UNSPECIFIED, 0).into(),
                (v6, PORT_FOR_LOOKUP).into(),
            ),
        ]
    }
}

/// Any port but 0 does; this one is HTTPS.
const PORT_FOR_LOOKUP: u16 = 443;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_second_miss_counts_as_offline() {
        assert!(!Connectivity::update(true, true));
        assert!(!Connectivity::update(true, false), "one miss");
        assert!(Connectivity::update(false, false));
        assert!(Connectivity::is_offline());
        assert!(!Connectivity::update(false, false), "already offline");
        assert!(Connectivity::update(false, true), "back at once");
        assert!(!Connectivity::is_offline());
    }
}
