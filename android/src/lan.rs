use std::{fmt, net::Ipv4Addr};

pub struct Endpoint {
    host: Ipv4Addr,
    port: u16,
}

impl Endpoint {
    pub fn parse(input: &str) -> Result<Self, String> {
        let input = input.trim();
        let input = input.strip_prefix("http://").unwrap_or(input);
        let input = input.strip_suffix("/mcp").unwrap_or(input);
        let (host, port) = input.split_once(':').unwrap_or((input, "8000"));
        let host: Ipv4Addr = host.parse().map_err(|_| {
            "Enter your WanGP computer's LAN IPv4 address, for example 192.168.1.20:8000."
        })?;
        if !host.is_private() {
            return Err("Use the WanGP computer’s private LAN address (10.x.x.x, 172.16–31.x.x, or 192.168.x.x).".into());
        }
        let port = port
            .parse()
            .ok()
            .filter(|port| *port != 0)
            .ok_or("Enter an MCP port between 1 and 65535.")?;
        Ok(Self { host, port })
    }

    pub fn mcp_url(&self) -> String {
        format!("http://{self}/mcp")
    }
}

impl fmt::Display for Endpoint {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}:{}", self.host, self.port)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_private_servers_and_normalizes_mcp_urls() {
        for (input, expected) in [
            (" 192.168.0.8 ", "http://192.168.0.8:8000/mcp"),
            ("http://10.0.0.9:8012/mcp", "http://10.0.0.9:8012/mcp"),
            ("172.31.1.2:65535", "http://172.31.1.2:65535/mcp"),
        ] {
            assert_eq!(Endpoint::parse(input).unwrap().mcp_url(), expected);
        }
    }

    #[test]
    fn rejects_non_lan_hosts_and_ambiguous_urls() {
        for input in [
            "127.0.0.1:8000",
            "0.0.0.0:8000",
            "8.8.8.8",
            "172.32.1.2",
            "localhost",
            "::1",
            "https://192.168.1.2",
            "192.168.1.2:0",
            "192.168.1.2:65536",
            "192.168.1.2:8000/other",
            "http://192.168.1.2@8.8.8.8:8000/mcp",
            "192.168.1.2:8000/mcp?x=1",
        ] {
            assert!(Endpoint::parse(input).is_err(), "{input}");
        }
    }
}
