use thiserror::Error;

const MAX_LINE_BYTES: usize = 4_096;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ConnectorAddress {
    pub module: u16,
    pub port: u16,
}

impl ConnectorAddress {
    pub fn new(module: u16, port: u16) -> Result<Self, CommandEncodeError> {
        if module == 0 || port == 0 {
            return Err(CommandEncodeError::InvalidConnector);
        }
        Ok(Self { module, port })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GlobalCacheCommand {
    GetVersion,
    GetDevices,
    GetState(ConnectorAddress),
    SetState {
        connector: ConnectorAddress,
        state: bool,
    },
}

impl GlobalCacheCommand {
    pub fn encode(&self) -> Vec<u8> {
        let command = match self {
            Self::GetVersion => "getversion".to_owned(),
            Self::GetDevices => "getdevices".to_owned(),
            Self::GetState(connector) => {
                format!("getstate,{}:{}", connector.module, connector.port)
            }
            Self::SetState { connector, state } => format!(
                "setstate,{}:{},{}",
                connector.module,
                connector.port,
                u8::from(*state)
            ),
        };
        format!("{command}\r").into_bytes()
    }
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum CommandEncodeError {
    #[error("Global Caché connector module and port must be greater than zero")]
    InvalidConnector,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VersionLine {
    pub module: Option<u16>,
    pub version: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceLine {
    pub module: u16,
    pub ports: u16,
    pub device_type: String,
    pub subtype: Option<String>,
}

impl DeviceLine {
    pub fn is_relay(&self) -> bool {
        self.device_type.eq_ignore_ascii_case("RELAY")
    }

    pub fn connectors(&self) -> impl Iterator<Item = ConnectorAddress> + '_ {
        (1..=self.ports).map(|port| ConnectorAddress {
            module: self.module,
            port,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StateLine {
    pub connector: ConnectorAddress,
    pub state: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RemoteErrorLine {
    Legacy {
        code: u16,
    },
    Itach {
        connector: ConnectorAddress,
        code: u16,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParsedLine {
    Version(VersionLine),
    Device(DeviceLine),
    EndListDevices,
    State(StateLine),
    SetStateAck(StateLine),
    RemoteError(RemoteErrorLine),
    Unknown(String),
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum ProtocolParseError {
    #[error("Global Caché response line exceeded {MAX_LINE_BYTES} bytes")]
    LineTooLong,
    #[error("Global Caché response contains non-ASCII data")]
    NonAscii,
    #[error("malformed Global Caché response: {0}")]
    Malformed(String),
}

#[derive(Debug, Default)]
pub struct CrFramer {
    pending: Vec<u8>,
}

impl CrFramer {
    pub fn push(&mut self, bytes: &[u8]) -> Result<Vec<String>, ProtocolParseError> {
        self.pending.extend_from_slice(bytes);
        if !self.pending.contains(&b'\r') && self.pending.len() > MAX_LINE_BYTES {
            self.pending.clear();
            return Err(ProtocolParseError::LineTooLong);
        }

        let mut lines = Vec::new();
        while let Some(position) = self.pending.iter().position(|byte| *byte == b'\r') {
            if position > MAX_LINE_BYTES {
                self.pending.drain(..=position);
                return Err(ProtocolParseError::LineTooLong);
            }
            let raw = self.pending.drain(..=position).collect::<Vec<_>>();
            let line = &raw[..position];
            if !line.is_ascii() {
                return Err(ProtocolParseError::NonAscii);
            }
            lines.push(String::from_utf8(line.to_vec()).expect("ASCII is valid UTF-8"));
        }
        Ok(lines)
    }

    pub fn pending_len(&self) -> usize {
        self.pending.len()
    }
}

pub fn parse_line(line: &str) -> Result<ParsedLine, ProtocolParseError> {
    if line == "endlistdevices" {
        return Ok(ParsedLine::EndListDevices);
    }
    if line.starts_with("device,") {
        return parse_device(line).map(ParsedLine::Device);
    }
    if line.starts_with("version,") {
        return parse_gc100_version(line).map(ParsedLine::Version);
    }
    if line.starts_with("state,") {
        return parse_state(line).map(ParsedLine::State);
    }
    if line.starts_with("setstate,") {
        return parse_state_with_prefix(line, "setstate").map(ParsedLine::SetStateAck);
    }
    if line.starts_with("unknowncommand ") {
        return parse_legacy_error(line).map(ParsedLine::RemoteError);
    }
    if line.starts_with("ERR_") {
        return parse_itach_error(line).map(ParsedLine::RemoteError);
    }
    Ok(ParsedLine::Unknown(line.to_owned()))
}

pub fn parse_version_line(line: &str) -> Result<ParsedLine, ProtocolParseError> {
    match parse_line(line)? {
        ParsedLine::Unknown(raw) if is_simple_version(&raw) => {
            Ok(ParsedLine::Version(VersionLine {
                module: None,
                version: raw,
            }))
        }
        parsed => Ok(parsed),
    }
}

fn parse_device(line: &str) -> Result<DeviceLine, ProtocolParseError> {
    let mut fields = line.splitn(3, ',');
    if fields.next() != Some("device") {
        return malformed(line);
    }
    let module = parse_u16(fields.next(), line)?;
    let Some(ports_and_type) = fields.next() else {
        return malformed(line);
    };
    let Some((ports, raw_type)) = ports_and_type.split_once(' ') else {
        return malformed(line);
    };
    let ports = ports
        .parse::<u16>()
        .map_err(|_| ProtocolParseError::Malformed(line.to_owned()))?;
    if raw_type.is_empty() {
        return malformed(line);
    }
    let (device_type, subtype) = raw_type
        .split_once('_')
        .map(|(device_type, subtype)| (device_type, Some(subtype.to_owned())))
        .unwrap_or((raw_type, None));
    if device_type.is_empty() || subtype.as_deref() == Some("") {
        return malformed(line);
    }
    let is_ethernet_header =
        module == 0 && ports == 0 && device_type.eq_ignore_ascii_case("ETHERNET");
    let is_addressable_device = module > 0 && ports > 0;
    if !is_ethernet_header && !is_addressable_device {
        return malformed(line);
    }

    Ok(DeviceLine {
        module,
        ports,
        device_type: device_type.to_owned(),
        subtype,
    })
}

fn parse_gc100_version(line: &str) -> Result<VersionLine, ProtocolParseError> {
    let mut fields = line.splitn(3, ',');
    if fields.next() != Some("version") {
        return malformed(line);
    }
    let module = parse_u16(fields.next(), line)?;
    let version = fields
        .next()
        .filter(|value| !value.is_empty())
        .ok_or_else(|| ProtocolParseError::Malformed(line.to_owned()))?;
    Ok(VersionLine {
        module: Some(module),
        version: version.to_owned(),
    })
}

fn parse_state(line: &str) -> Result<StateLine, ProtocolParseError> {
    parse_state_with_prefix(line, "state")
}

fn parse_state_with_prefix(
    line: &str,
    expected_prefix: &str,
) -> Result<StateLine, ProtocolParseError> {
    let mut fields = line.split(',');
    if fields.next() != Some(expected_prefix) {
        return malformed(line);
    }
    let connector = parse_connector(
        fields
            .next()
            .ok_or_else(|| ProtocolParseError::Malformed(line.to_owned()))?,
        line,
    )?;
    let state = match fields.next() {
        Some("0") => false,
        Some("1") => true,
        _ => return malformed(line),
    };
    if fields.next().is_some() {
        return malformed(line);
    }
    Ok(StateLine { connector, state })
}

fn parse_legacy_error(line: &str) -> Result<RemoteErrorLine, ProtocolParseError> {
    let code = line
        .strip_prefix("unknowncommand ")
        .and_then(|raw| raw.parse::<u16>().ok())
        .ok_or_else(|| ProtocolParseError::Malformed(line.to_owned()))?;
    Ok(RemoteErrorLine::Legacy { code })
}

fn parse_itach_error(line: &str) -> Result<RemoteErrorLine, ProtocolParseError> {
    let Some((connector, code)) = line
        .strip_prefix("ERR_")
        .and_then(|raw| raw.split_once(','))
    else {
        return malformed(line);
    };
    Ok(RemoteErrorLine::Itach {
        connector: parse_connector(connector, line)?,
        code: code
            .parse()
            .map_err(|_| ProtocolParseError::Malformed(line.to_owned()))?,
    })
}

fn parse_connector(raw: &str, original_line: &str) -> Result<ConnectorAddress, ProtocolParseError> {
    let Some((module, port)) = raw.split_once(':') else {
        return malformed(original_line);
    };
    let module = module
        .parse::<u16>()
        .ok()
        .filter(|value| *value > 0)
        .ok_or_else(|| ProtocolParseError::Malformed(original_line.to_owned()))?;
    let port = port
        .parse::<u16>()
        .ok()
        .filter(|value| *value > 0)
        .ok_or_else(|| ProtocolParseError::Malformed(original_line.to_owned()))?;
    Ok(ConnectorAddress { module, port })
}

fn parse_u16(raw: Option<&str>, original_line: &str) -> Result<u16, ProtocolParseError> {
    raw.and_then(|value| value.parse().ok())
        .ok_or_else(|| ProtocolParseError::Malformed(original_line.to_owned()))
}

fn is_simple_version(line: &str) -> bool {
    !line.is_empty()
        && line.len() <= 128
        && line.is_ascii()
        && line
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_'))
}

fn malformed<T>(line: &str) -> Result<T, ProtocolParseError> {
    Err(ProtocolParseError::Malformed(line.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::{
        ConnectorAddress, CrFramer, DeviceLine, GlobalCacheCommand, ParsedLine, ProtocolParseError,
        RemoteErrorLine, StateLine, VersionLine, parse_line, parse_version_line,
    };

    #[test]
    fn command_encoding_is_cr_terminated_and_not_arbitrary() {
        let connector = ConnectorAddress::new(3, 2).unwrap();
        assert_eq!(
            GlobalCacheCommand::GetVersion.encode(),
            b"getversion\r".to_vec()
        );
        assert_eq!(
            GlobalCacheCommand::GetDevices.encode(),
            b"getdevices\r".to_vec()
        );
        assert_eq!(
            GlobalCacheCommand::GetState(connector).encode(),
            b"getstate,3:2\r".to_vec()
        );
        assert_eq!(
            GlobalCacheCommand::SetState {
                connector,
                state: true
            }
            .encode(),
            b"setstate,3:2,1\r".to_vec()
        );
        assert!(ConnectorAddress::new(0, 1).is_err());
    }

    #[test]
    fn framer_handles_fragmentation_and_multiple_lines() {
        let mut framer = CrFramer::default();
        assert!(framer.push(b"state,1").unwrap().is_empty());
        assert_eq!(framer.pending_len(), 7);
        assert_eq!(
            framer.push(b":1,1\rstate,1:2,0\rpartial").unwrap(),
            vec!["state,1:1,1", "state,1:2,0"]
        );
        assert_eq!(framer.pending_len(), 7);
    }

    #[test]
    fn parser_handles_devices_versions_states_and_errors() {
        assert_eq!(
            parse_line("device,0,0 ETHERNET").unwrap(),
            ParsedLine::Device(DeviceLine {
                module: 0,
                ports: 0,
                device_type: "ETHERNET".to_owned(),
                subtype: None,
            })
        );
        assert_eq!(
            parse_line("device,3,3 RELAY").unwrap(),
            ParsedLine::Device(DeviceLine {
                module: 3,
                ports: 3,
                device_type: "RELAY".to_owned(),
                subtype: None,
            })
        );
        assert_eq!(
            parse_line("device,1,3 IR_BLASTER").unwrap(),
            ParsedLine::Device(DeviceLine {
                module: 1,
                ports: 3,
                device_type: "IR".to_owned(),
                subtype: Some("BLASTER".to_owned()),
            })
        );
        assert_eq!(
            parse_line("version,0,3.2.1").unwrap(),
            ParsedLine::Version(VersionLine {
                module: Some(0),
                version: "3.2.1".to_owned(),
            })
        );
        assert_eq!(
            parse_version_line("710-1001-05").unwrap(),
            ParsedLine::Version(VersionLine {
                module: None,
                version: "710-1001-05".to_owned(),
            })
        );
        assert_eq!(
            parse_line("state,1:2,1").unwrap(),
            ParsedLine::State(StateLine {
                connector: ConnectorAddress { module: 1, port: 2 },
                state: true,
            })
        );
        assert_eq!(
            parse_line("setstate,1:2,0").unwrap(),
            ParsedLine::SetStateAck(StateLine {
                connector: ConnectorAddress { module: 1, port: 2 },
                state: false,
            })
        );
        assert_eq!(
            parse_line("unknowncommand 7").unwrap(),
            ParsedLine::RemoteError(RemoteErrorLine::Legacy { code: 7 })
        );
        assert_eq!(
            parse_line("ERR_1:3,5").unwrap(),
            ParsedLine::RemoteError(RemoteErrorLine::Itach {
                connector: ConnectorAddress { module: 1, port: 3 },
                code: 5,
            })
        );
    }

    #[test]
    fn malformed_recognized_line_is_not_downgraded_to_unknown() {
        assert_eq!(
            parse_line("state,1:1,2").unwrap_err(),
            ProtocolParseError::Malformed("state,1:1,2".to_owned())
        );
        assert_eq!(
            parse_line("device,1,RELAY").unwrap_err(),
            ProtocolParseError::Malformed("device,1,RELAY".to_owned())
        );
        assert_eq!(
            parse_line("device,0,3 RELAY").unwrap_err(),
            ProtocolParseError::Malformed("device,0,3 RELAY".to_owned())
        );
        assert_eq!(
            parse_line("device,1,0 RELAY").unwrap_err(),
            ProtocolParseError::Malformed("device,1,0 RELAY".to_owned())
        );
        assert_eq!(
            parse_version_line("unexpected line").unwrap(),
            ParsedLine::Unknown("unexpected line".to_owned())
        );
    }

    #[test]
    fn relay_descriptor_enumerates_only_declared_ports() {
        let descriptor = DeviceLine {
            module: 3,
            ports: 3,
            device_type: "RELAY".to_owned(),
            subtype: None,
        };
        assert!(descriptor.is_relay());
        assert_eq!(
            descriptor.connectors().collect::<Vec<_>>(),
            vec![
                ConnectorAddress { module: 3, port: 1 },
                ConnectorAddress { module: 3, port: 2 },
                ConnectorAddress { module: 3, port: 3 },
            ]
        );
    }
}
