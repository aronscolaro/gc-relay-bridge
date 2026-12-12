use std::{
    collections::BTreeMap,
    io,
    net::{Ipv4Addr, SocketAddr, SocketAddrV4},
};

use thiserror::Error;
use tokio::net::UdpSocket;

pub const AMXB_MULTICAST_ADDRESS: Ipv4Addr = Ipv4Addr::new(239, 255, 250, 250);
pub const AMXB_PORT: u16 = 9_131;
const MAX_BEACON_BYTES: usize = 8_192;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoveredGlobalCache {
    pub uuid: String,
    pub make: Option<String>,
    pub model: Option<String>,
    pub revision: Option<String>,
    pub config_url: Option<String>,
    pub advertised_ipv4: Option<Ipv4Addr>,
    pub source: SocketAddr,
    pub fields: BTreeMap<String, String>,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum AmxbParseError {
    #[error("AMXB beacon is not ASCII")]
    NonAscii,
    #[error("packet does not start with AMXB")]
    MissingSignature,
    #[error("AMXB beacon has no UUID")]
    MissingUuid,
    #[error("malformed AMXB field")]
    MalformedField,
}

#[derive(Debug, Error)]
pub enum DiscoverySocketError {
    #[error("Global Caché discovery socket error: {0}")]
    Io(#[from] io::Error),
    #[error(transparent)]
    Parse(#[from] AmxbParseError),
}

#[derive(Debug)]
pub struct GlobalCacheDiscoverySocket {
    socket: UdpSocket,
}

impl GlobalCacheDiscoverySocket {
    pub fn bind(interface_ipv4: Ipv4Addr) -> Result<Self, DiscoverySocketError> {
        let std_socket =
            std::net::UdpSocket::bind(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, AMXB_PORT))?;
        std_socket.join_multicast_v4(&AMXB_MULTICAST_ADDRESS, &interface_ipv4)?;
        std_socket.set_nonblocking(true)?;
        Ok(Self {
            socket: UdpSocket::from_std(std_socket)?,
        })
    }

    pub async fn receive(&self) -> Result<DiscoveredGlobalCache, DiscoverySocketError> {
        let mut buffer = [0_u8; MAX_BEACON_BYTES];
        let (length, source) = self.socket.recv_from(&mut buffer).await?;
        Ok(parse_amxb(&buffer[..length], source)?)
    }

    pub fn local_addr(&self) -> Result<SocketAddr, DiscoverySocketError> {
        Ok(self.socket.local_addr()?)
    }
}

#[derive(Debug, Default)]
pub struct DiscoveryRegistry {
    devices: BTreeMap<String, DiscoveredGlobalCache>,
}

impl DiscoveryRegistry {
    pub fn observe(&mut self, device: DiscoveredGlobalCache) -> bool {
        let key = normalize_uuid(&device.uuid);
        self.devices.insert(key, device).is_none()
    }

    pub fn devices(&self) -> impl Iterator<Item = &DiscoveredGlobalCache> {
        self.devices.values()
    }

    pub fn get(&self, uuid: &str) -> Option<&DiscoveredGlobalCache> {
        self.devices.get(&normalize_uuid(uuid))
    }
}

pub fn parse_amxb(
    payload: &[u8],
    source: SocketAddr,
) -> Result<DiscoveredGlobalCache, AmxbParseError> {
    if !payload.is_ascii() {
        return Err(AmxbParseError::NonAscii);
    }
    let text = std::str::from_utf8(payload).expect("ASCII is valid UTF-8");
    let Some(mut remainder) = text.strip_prefix("AMXB") else {
        return Err(AmxbParseError::MissingSignature);
    };

    let mut fields = BTreeMap::new();
    while !remainder.trim_matches(['\0', '\r', '\n', ' ']).is_empty() {
        remainder = remainder.trim_start_matches(['\0', '\r', '\n', ' ']);
        let Some(field_body) = remainder.strip_prefix("<-") else {
            return Err(AmxbParseError::MalformedField);
        };
        let Some(end) = field_body.find('>') else {
            return Err(AmxbParseError::MalformedField);
        };
        let raw_field = &field_body[..end];
        let Some((key, value)) = raw_field.split_once('=') else {
            return Err(AmxbParseError::MalformedField);
        };
        if key.is_empty() || value.is_empty() {
            return Err(AmxbParseError::MalformedField);
        }
        fields.insert(key.to_ascii_uppercase(), value.to_owned());
        remainder = &field_body[end + 1..];
    }

    let uuid = fields
        .get("UUID")
        .cloned()
        .filter(|value| !value.trim().is_empty())
        .ok_or(AmxbParseError::MissingUuid)?;
    let config_url = fields.get("CONFIG-URL").cloned();
    let advertised_ipv4 = config_url.as_deref().and_then(ipv4_from_config_url);

    Ok(DiscoveredGlobalCache {
        uuid,
        make: fields.get("MAKE").cloned(),
        model: fields.get("MODEL").cloned(),
        revision: fields.get("REVISION").cloned(),
        config_url,
        advertised_ipv4,
        source,
        fields,
    })
}

fn ipv4_from_config_url(url: &str) -> Option<Ipv4Addr> {
    let without_scheme = url
        .strip_prefix("http://")
        .or_else(|| url.strip_prefix("https://"))?;
    let authority = without_scheme.split('/').next()?;
    let host = authority
        .rsplit_once(':')
        .filter(|(_, port)| port.parse::<u16>().is_ok())
        .map(|(host, _)| host)
        .unwrap_or(authority);
    host.parse().ok()
}

fn normalize_uuid(uuid: &str) -> String {
    uuid.trim().to_ascii_lowercase()
}

#[cfg(test)]
mod tests {
    use std::net::{IpAddr, Ipv4Addr, SocketAddr};

    use super::{AmxbParseError, DiscoveryRegistry, parse_amxb};

    const SOURCE: SocketAddr = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(198, 51, 100, 21)), 9_131);

    #[test]
    fn parses_documented_amxb_fields_and_config_ipv4() {
        let beacon = b"AMXB<-UUID=GlobalCache_020000001234><-SDKClass=Utility><-Make=GlobalCache><-Model=iTachIP2CC><-Revision=710-1001-05><-Config-URL=http://198.51.100.50:80>\r";
        let parsed = parse_amxb(beacon, SOURCE).unwrap();

        assert_eq!(parsed.uuid, "GlobalCache_020000001234");
        assert_eq!(parsed.make.as_deref(), Some("GlobalCache"));
        assert_eq!(parsed.model.as_deref(), Some("iTachIP2CC"));
        assert_eq!(parsed.revision.as_deref(), Some("710-1001-05"));
        assert_eq!(
            parsed.advertised_ipv4,
            Some(Ipv4Addr::new(198, 51, 100, 50))
        );
        assert_eq!(parsed.source, SOURCE);
    }

    #[test]
    fn registry_deduplicates_uuid_case_insensitively() {
        let first =
            parse_amxb(b"AMXB<-UUID=GC_AA><-Config-URL=http://192.0.2.20>", SOURCE).unwrap();
        let updated =
            parse_amxb(b"AMXB<-UUID=gc_aa><-Config-URL=http://192.0.2.21>", SOURCE).unwrap();
        let mut registry = DiscoveryRegistry::default();

        assert!(registry.observe(first));
        assert!(!registry.observe(updated));
        assert_eq!(registry.devices().count(), 1);
        assert_eq!(
            registry.get("GC_AA").unwrap().advertised_ipv4,
            Some(Ipv4Addr::new(192, 0, 2, 21))
        );
    }

    #[test]
    fn rejects_non_amxb_missing_uuid_and_malformed_fields() {
        assert_eq!(
            parse_amxb(b"OTHER<-UUID=x>", SOURCE).unwrap_err(),
            AmxbParseError::MissingSignature
        );
        assert_eq!(
            parse_amxb(b"AMXB<-MODEL=IP2CC>", SOURCE).unwrap_err(),
            AmxbParseError::MissingUuid
        );
        assert_eq!(
            parse_amxb(b"AMXB<-UUID>", SOURCE).unwrap_err(),
            AmxbParseError::MalformedField
        );
    }
}
