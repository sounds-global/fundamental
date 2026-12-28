use crate::PushError;
use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use std::net::{IpAddr, Ipv4Addr};
use tokio::net::lookup_host;

/// The system's resolver, refusing a host with any address outside the public internet. The client
/// dials what this returns, so a name cannot change between the check and the call.
#[derive(Debug)]
pub(crate) struct PublicAddresses;

impl Resolve for PublicAddresses {
    fn resolve(&self, name: Name) -> Resolving {
        Box::pin(async move {
            let host = name.as_str();
            let addresses: Vec<_> = lookup_host((host, 0)).await?.collect();
            if let Some(private) = addresses.iter().find(|found| !is_public(found.ip())) {
                return Err(PushError::PrivateAddress {
                    host: host.to_owned(),
                    address: private.ip(),
                }
                .into());
            }
            Ok(Box::new(addresses.into_iter()) as Addrs)
        })
    }
}

/// Whether `address` is of the public internet, by the special-purpose registries of IANA; the
/// standard library's `is_global` is not stable.
fn is_public(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(address) => is_public_v4(address),
        IpAddr::V6(address) => match address.segments() {
            // An IPv4 address, mapped or translated (NAT64): what counts is the one inside.
            [0, 0, 0, 0, 0, 0xffff, high, low] | [0x64, 0xff9b, 0, 0, 0, 0, high, low] => {
                is_public_v4(Ipv4Addr::from_bits(u32::from(high) << 16 | u32::from(low)))
            }
            // 2001::/23 is for protocols, Teredo among them; 2001:db8::/32 is documentation.
            [0x2001, second, ..] => second >= 0x200 && second != 0xdb8,
            // 6to4, which holds an IPv4 address, and documentation.
            [0x2002, ..] | [0x3fff, 0..=0xfff, ..] => false,
            // Only 2000::/3 is given out.
            [first, ..] => first & 0xe000 == 0x2000,
        },
    }
}

fn is_public_v4(address: Ipv4Addr) -> bool {
    let special = match address.octets() {
        // "This network", shared by a provider's customers, protocols, benchmarks, and multicast
        // with all above it.
        [0 | 224.., ..] | [100, 64..=127, ..] | [192, 0, 0, _] | [198, 18 | 19, ..] => true,
        _ => false,
    };
    !(special
        || address.is_private()
        || address.is_loopback()
        || address.is_link_local()
        || address.is_documentation())
}

#[cfg(test)]
mod tests {
    use super::is_public;

    #[test]
    fn only_addresses_of_the_public_internet_are_public() {
        for (address, public) in [
            ("142.250.74.10", true),
            ("100.63.255.255", true),
            ("100.128.0.1", true),
            ("172.32.0.1", true),
            ("2a00:1450:400e::5f", true),
            ("2001:4860:4860::8888", true),
            ("::ffff:142.250.74.10", true),
            ("64:ff9b::142.250.74.10", true),
            ("0.0.0.0", false),
            ("10.1.2.3", false),
            ("100.64.0.1", false),
            ("127.0.0.1", false),
            ("169.254.169.254", false),
            ("172.16.0.1", false),
            ("192.0.0.8", false),
            ("192.0.2.1", false),
            ("192.168.1.1", false),
            ("198.19.0.1", false),
            ("224.0.0.1", false),
            ("255.255.255.255", false),
            ("::", false),
            ("::1", false),
            ("::ffff:10.0.0.1", false),
            ("::127.0.0.1", false),
            ("64:ff9b::a9fe:a9fe", false),
            ("2001::1", false),
            ("2001:db8::1", false),
            ("2002:7f00:1::", false),
            ("3fff::1", false),
            ("fd00:ec2::254", false),
            ("fe80::1", false),
            ("ff02::1", false),
        ] {
            let parsed = address.parse().expect("an IP address");
            assert_eq!(is_public(parsed), public, "{address}");
        }
    }
}
