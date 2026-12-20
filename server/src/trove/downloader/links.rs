//! Only public http(s) links are downloaded: no local files, and no addresses inside the server's own
//! network.

use std::net::IpAddr;

const LOCAL_LINK: &str = "Links to this server’s own network can’t be downloaded.";

pub fn is_private_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let o = v4.octets();
            o[0] == 0
                || o[0] == 10
                || (o[0] == 100 && (64..128).contains(&o[1]))
                || o[0] == 127
                || (o[0] == 169 && o[1] == 254)
                || (o[0] == 172 && (16..32).contains(&o[1]))
                || (o[0] == 192 && o[1] == 0 && o[2] == 0)
                || (o[0] == 192 && o[1] == 168)
                || (o[0] == 198 && (18..20).contains(&o[1]))
                || o[0] >= 224
        }
        IpAddr::V6(v6) => {
            // IPv4-mapped (::ffff:127.0.0.1)
            if let Some(v4) = v6.to_ipv4_mapped() {
                return is_private_ip(IpAddr::V4(v4));
            }
            let s = v6.segments();
            let embedded = |hi: u16, lo: u16| IpAddr::V4(std::net::Ipv4Addr::from((u32::from(hi) << 16) | u32::from(lo)));
            // an IPv4 address inside IPv6 reaches that IPv4 address: IPv4-compatible (::a.b.c.d),
            // NAT64 (64:ff9b::/96) and 6to4 (2002::/16)
            let compatible = s[..6] == [0; 6] && !v6.is_unspecified() && !v6.is_loopback();
            let inner = if compatible || s[..6] == [0x64, 0xff9b, 0, 0, 0, 0] {
                Some(embedded(s[6], s[7]))
            } else if s[0] == 0x2002 {
                Some(embedded(s[1], s[2]))
            } else {
                None
            };
            v6.is_unspecified()
                || v6.is_loopback()
                || inner.is_some_and(is_private_ip)
                || (s[0] & 0xfe00) == 0xfc00
                || (s[0] & 0xffc0) == 0xfe80
                || (s[0] & 0xffc0) == 0xfec0
                || (s[0] & 0xff00) == 0xff00
        }
    }
}

fn host_of(u: &url::Url) -> String {
    u.host_str().unwrap_or("").trim_start_matches('[').trim_end_matches(']').trim_end_matches('.').to_lowercase()
}

/// Why a link can't be downloaded, or None.
pub fn check_url(raw: &str) -> Option<&'static str> {
    let Ok(u) = url::Url::parse(raw.trim()) else { return Some("That doesn’t look like a link.") };
    if u.scheme() != "http" && u.scheme() != "https" {
        return Some("Only http and https links can be downloaded.");
    }
    let host = host_of(&u);
    if host == "localhost" || [".localhost", ".local", ".internal", ".lan"].iter().any(|s| host.ends_with(s)) {
        return Some(LOCAL_LINK);
    }
    if host.parse::<IpAddr>().is_ok_and(is_private_ip) {
        return Some(LOCAL_LINK);
    }
    None
}

/// check_url plus DNS: a public-looking name that points into the server's own network is refused too.
/// Redirects made later by the site itself aren't covered, so DOWNLOAD_PROXY is the way to isolate
/// yt-dlp completely.
pub async fn check_link(raw: &str, proxy: bool) -> Option<&'static str> {
    if let Some(p) = check_url(raw) {
        return Some(p);
    }
    let u = url::Url::parse(raw.trim()).ok()?;
    let host = host_of(&u);
    if host.parse::<IpAddr>().is_ok() || proxy {
        return None; // with a proxy, the proxy resolves names
    }
    let port = u.port_or_known_default().unwrap_or(443);
    match tokio::net::lookup_host((host.as_str(), port)).await {
        Ok(addrs) => addrs.into_iter().any(|a| is_private_ip(a.ip())).then_some(LOCAL_LINK),
        // an unknown name: yt-dlp reports it with a clearer message
        Err(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_local_links() {
        assert!(check_url("https://www.youtube.com/watch?v=x").is_none());
        assert!(check_url("file:///etc/passwd").is_some());
        assert!(check_url("http://127.0.0.1:3000/").is_some());
        assert!(check_url("http://[::ffff:10.0.0.1]/").is_some());
        // IPv4 inside IPv6: compatible, NAT64, 6to4, and the old site-local range
        assert!(check_url("http://[::127.0.0.1]/").is_some());
        assert!(check_url("http://[64:ff9b::a00:1]/").is_some());
        assert!(check_url("http://[2002:c0a8:101::1]/").is_some());
        assert!(check_url("http://[fec0::1]/").is_some());
        assert!(check_url("http://[2002:808:808::1]/").is_none());
        assert!(check_url("http://[2606:4700::1111]/").is_none());
        assert!(check_url("http://router.lan/").is_some());
        assert!(check_url("http://8.8.8.8/").is_none());
        assert!(check_url("not a link").is_some());
    }
}
