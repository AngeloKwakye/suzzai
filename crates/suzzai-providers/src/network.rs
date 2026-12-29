//! Limits which addresses suzzai connects to on behalf of its users.

use std::{
    io,
    net::{IpAddr, Ipv4Addr, SocketAddr},
};

use reqwest::{
    Url,
    dns::{Addrs, Name, Resolve, Resolving},
};

/// Which addresses people may enter as the address of a service.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Network {
    /// Also private ones, for models that run on your own machines.
    Any,
    /// Only public ones, for when you don't trust everyone who can sign up.
    PublicOnly,
}

impl Network {
    fn allows(self, ip: IpAddr) -> bool {
        // Cloud providers serve the machine's credentials at these addresses.
        let (is_link_local, is_public) = match ip.to_canonical() {
            IpAddr::V4(ip) => (ip.is_link_local(), is_public_v4(ip)),
            IpAddr::V6(ip) => {
                let first = ip.segments()[0];
                // 2002::/16 and 2001:0::/32 can contain any IPv4 address.
                let tunnel = first == 0x2002 || (first == 0x2001 && ip.segments()[1] == 0);
                let is_public = (first & 0xe000) == 0x2000 && !tunnel;
                (ip.is_unicast_link_local(), is_public)
            }
        };
        !is_link_local && (is_public || self == Self::Any)
    }

    /// The resolver only sees names, so addresses in the URL are checked here.
    pub(crate) fn allows_url(self, url: &Url) -> bool {
        let host = url.host_str().unwrap_or_default();
        match host.trim_matches(['[', ']']).parse() {
            Ok(ip) => self.allows(ip),
            Err(_) => true,
        }
    }
}

fn is_public_v4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    !(ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || a == 0
        || a >= 224
        || (a == 100 && (64..128).contains(&b))
        || (a == 192 && b == 0 && c == 0)
        || (a == 198 && (18..20).contains(&b)))
}

/// Checks the addresses that are really connected to, so a name can't change
/// its meaning after a check.
impl Resolve for Network {
    fn resolve(&self, name: Name) -> Resolving {
        let network = *self;
        Box::pin(async move {
            let found = tokio::net::lookup_host((name.as_str(), 0)).await?;
            let allowed: Vec<SocketAddr> = found
                .filter(|address| network.allows(address.ip()))
                .collect();
            if allowed.is_empty() {
                return Err(io::Error::other("the address is not allowed").into());
            }
            Ok(Box::new(allowed.into_iter()) as Addrs)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_addresses_can_be_blocked() {
        let allows = |network: Network, ip: &str| network.allows(ip.parse().unwrap());
        for ip in ["1.1.1.1", "2606:4700::1111"] {
            assert!(allows(Network::PublicOnly, ip), "{ip}");
        }
        for ip in [
            "127.0.0.1",
            "10.0.0.1",
            "172.17.0.1",
            "192.168.1.1",
            "100.64.0.1",
            "0.0.0.0",
            "::1",
            "::ffff:127.0.0.1",
            "fd00::1",
        ] {
            assert!(!allows(Network::PublicOnly, ip), "{ip}");
            assert!(allows(Network::Any, ip), "{ip}");
        }
        for ip in ["64:ff9b::7f00:1", "2002:7f00:1::"] {
            assert!(!allows(Network::PublicOnly, ip), "{ip}");
        }
        for ip in ["169.254.169.254", "::ffff:169.254.169.254", "fe80::1"] {
            assert!(!allows(Network::Any, ip), "{ip}");
        }
    }

    #[test]
    fn addresses_in_urls_are_checked_too() {
        for (url, allowed) in [
            ("http://127.0.0.1/v1", false),
            ("http://2130706433/v1", false),
            ("http://[::1]:80/v1", false),
            ("https://1.1.1.1/v1", true),
            ("https://example.com/v1", true),
        ] {
            let url = url.parse().unwrap();
            assert_eq!(Network::PublicOnly.allows_url(&url), allowed, "{url}");
        }
    }
}
