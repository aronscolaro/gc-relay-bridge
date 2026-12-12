use std::{
    collections::{BTreeMap, VecDeque},
    io,
    net::SocketAddr,
    time::Duration,
};

use thiserror::Error;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    time::timeout,
};

use super::protocol::{
    ConnectorAddress, CrFramer, DeviceLine, GlobalCacheCommand, ParsedLine, ProtocolParseError,
    RemoteErrorLine, StateLine, VersionLine, parse_line, parse_version_line,
};

const MAX_UNATTRIBUTED_LINES: usize = 100;

#[derive(Debug, Clone, Copy)]
pub struct GlobalCacheTimeouts {
    pub connect: Duration,
    pub simple_command: Duration,
    pub get_devices: Duration,
}

impl Default for GlobalCacheTimeouts {
    fn default() -> Self {
        Self {
            connect: Duration::from_secs(3),
            simple_command: Duration::from_millis(1_500),
            get_devices: Duration::from_secs(3),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InspectionReport {
    pub version: VersionLine,
    pub devices: Vec<DeviceLine>,
    pub relay_states: BTreeMap<ConnectorAddress, bool>,
}

impl InspectionReport {
    pub fn relay_connectors(&self) -> impl Iterator<Item = ConnectorAddress> + '_ {
        self.devices
            .iter()
            .filter(|device| device.is_relay())
            .flat_map(DeviceLine::connectors)
    }
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum GlobalCacheClientError {
    #[error("Global Caché connection timed out")]
    ConnectTimeout,
    #[error("Global Caché {0} transaction timed out")]
    TransactionTimeout(&'static str),
    #[error("Global Caché closed the TCP connection")]
    Eof,
    #[error("Global Caché I/O error: {0}")]
    Io(String),
    #[error(transparent)]
    Protocol(#[from] ProtocolParseError),
    #[error("Global Caché returned an error: {0:?}")]
    Remote(RemoteErrorLine),
    #[error("Global Caché response did not confirm the requested connector/state")]
    StateConfirmationMismatch,
    #[error("device reports no RELAY capability")]
    NoRelayCapability,
}

impl From<io::Error> for GlobalCacheClientError {
    fn from(error: io::Error) -> Self {
        Self::Io(error.to_string())
    }
}

#[derive(Debug)]
pub struct GlobalCacheClient {
    endpoint: SocketAddr,
    stream: TcpStream,
    framer: CrFramer,
    pending_lines: VecDeque<String>,
    unattributed_lines: VecDeque<String>,
    timeouts: GlobalCacheTimeouts,
}

impl GlobalCacheClient {
    pub async fn connect(
        endpoint: SocketAddr,
        timeouts: GlobalCacheTimeouts,
    ) -> Result<Self, GlobalCacheClientError> {
        let stream = timeout(timeouts.connect, TcpStream::connect(endpoint))
            .await
            .map_err(|_| GlobalCacheClientError::ConnectTimeout)??;
        stream.set_nodelay(true)?;
        Ok(Self {
            endpoint,
            stream,
            framer: CrFramer::default(),
            pending_lines: VecDeque::new(),
            unattributed_lines: VecDeque::new(),
            timeouts,
        })
    }

    pub fn endpoint(&self) -> SocketAddr {
        self.endpoint
    }

    pub fn unattributed_lines(&self) -> impl Iterator<Item = &str> {
        self.unattributed_lines.iter().map(String::as_str)
    }

    pub async fn inspect(&mut self) -> Result<InspectionReport, GlobalCacheClientError> {
        let version = self.get_version().await?;
        let devices = self.get_devices().await?;
        let relay_connectors = devices
            .iter()
            .filter(|device| device.is_relay())
            .flat_map(DeviceLine::connectors)
            .collect::<Vec<_>>();
        if relay_connectors.is_empty() {
            return Err(GlobalCacheClientError::NoRelayCapability);
        }

        let mut relay_states = BTreeMap::new();
        for connector in relay_connectors {
            relay_states.insert(connector, self.get_state(connector).await?);
        }
        Ok(InspectionReport {
            version,
            devices,
            relay_states,
        })
    }

    pub async fn get_version(&mut self) -> Result<VersionLine, GlobalCacheClientError> {
        self.write_command(&GlobalCacheCommand::GetVersion).await?;
        let result = timeout(self.timeouts.simple_command, async {
            loop {
                let raw = self.read_line().await?;
                match parse_version_line(&raw)? {
                    ParsedLine::Version(version) => return Ok(version),
                    ParsedLine::RemoteError(error) => {
                        return Err(GlobalCacheClientError::Remote(error));
                    }
                    _ => self.record_unattributed(raw),
                }
            }
        })
        .await;
        result.map_err(|_| GlobalCacheClientError::TransactionTimeout("getversion"))?
    }

    pub async fn get_devices(&mut self) -> Result<Vec<DeviceLine>, GlobalCacheClientError> {
        self.write_command(&GlobalCacheCommand::GetDevices).await?;
        let result = timeout(self.timeouts.get_devices, async {
            let mut devices = Vec::new();
            loop {
                let raw = self.read_line().await?;
                match parse_line(&raw)? {
                    ParsedLine::Device(device) => devices.push(device),
                    ParsedLine::EndListDevices => return Ok(devices),
                    ParsedLine::RemoteError(error) => {
                        return Err(GlobalCacheClientError::Remote(error));
                    }
                    _ => self.record_unattributed(raw),
                }
            }
        })
        .await;
        result.map_err(|_| GlobalCacheClientError::TransactionTimeout("getdevices"))?
    }

    pub async fn get_state(
        &mut self,
        connector: ConnectorAddress,
    ) -> Result<bool, GlobalCacheClientError> {
        self.write_command(&GlobalCacheCommand::GetState(connector))
            .await?;
        self.read_matching_state("getstate", connector, None).await
    }

    pub async fn set_state(
        &mut self,
        connector: ConnectorAddress,
        state: bool,
    ) -> Result<bool, GlobalCacheClientError> {
        self.write_command(&GlobalCacheCommand::SetState { connector, state })
            .await?;
        self.read_matching_state("setstate", connector, Some(state))
            .await
    }

    pub async fn close(mut self) -> Result<(), GlobalCacheClientError> {
        self.stream.shutdown().await?;
        Ok(())
    }

    async fn read_matching_state(
        &mut self,
        operation: &'static str,
        connector: ConnectorAddress,
        expected_state: Option<bool>,
    ) -> Result<bool, GlobalCacheClientError> {
        let result = timeout(self.timeouts.simple_command, async {
            loop {
                let raw = self.read_line().await?;
                match parse_line(&raw)? {
                    ParsedLine::State(StateLine {
                        connector: response_connector,
                        state,
                    }) if response_connector == connector => {
                        if expected_state.is_some_and(|expected| expected != state) {
                            return Err(GlobalCacheClientError::StateConfirmationMismatch);
                        }
                        return Ok(state);
                    }
                    ParsedLine::SetStateAck(StateLine {
                        connector: response_connector,
                        state,
                    }) if operation == "setstate" && response_connector == connector => {
                        if expected_state.is_some_and(|expected| expected != state) {
                            return Err(GlobalCacheClientError::StateConfirmationMismatch);
                        }
                        return Ok(state);
                    }
                    ParsedLine::RemoteError(error) => {
                        return Err(GlobalCacheClientError::Remote(error));
                    }
                    _ => self.record_unattributed(raw),
                }
            }
        })
        .await;
        result.map_err(|_| GlobalCacheClientError::TransactionTimeout(operation))?
    }

    async fn write_command(
        &mut self,
        command: &GlobalCacheCommand,
    ) -> Result<(), GlobalCacheClientError> {
        self.stream.write_all(&command.encode()).await?;
        self.stream.flush().await?;
        Ok(())
    }

    async fn read_line(&mut self) -> Result<String, GlobalCacheClientError> {
        loop {
            if let Some(line) = self.pending_lines.pop_front() {
                return Ok(line);
            }

            let mut read_buffer = [0_u8; 2_048];
            let read = self.stream.read(&mut read_buffer).await?;
            if read == 0 {
                return Err(GlobalCacheClientError::Eof);
            }
            self.pending_lines
                .extend(self.framer.push(&read_buffer[..read])?);
        }
    }

    fn record_unattributed(&mut self, line: String) {
        if self.unattributed_lines.len() == MAX_UNATTRIBUTED_LINES {
            self.unattributed_lines.pop_front();
        }
        self.unattributed_lines.push_back(line);
    }
}

#[cfg(test)]
mod tests {
    use std::{collections::BTreeSet, time::Duration};

    use crate::simulators::global_cache::{
        FakeGlobalCacheProfile, FakeGlobalCacheServer, FakeGlobalCacheServerConfig,
    };

    use super::{ConnectorAddress, GlobalCacheClient, GlobalCacheClientError, GlobalCacheTimeouts};

    fn short_timeouts() -> GlobalCacheTimeouts {
        GlobalCacheTimeouts {
            connect: Duration::from_secs(1),
            simple_command: Duration::from_millis(100),
            get_devices: Duration::from_millis(100),
        }
    }

    #[tokio::test]
    async fn inspection_handles_fragmented_ip2cc_and_reads_all_relays() {
        let server = FakeGlobalCacheServer::start(
            FakeGlobalCacheProfile::Ip2Cc,
            FakeGlobalCacheServerConfig {
                response_chunk_size: Some(1),
                ..FakeGlobalCacheServerConfig::default()
            },
        )
        .await
        .unwrap();
        let mut client = GlobalCacheClient::connect(server.addr(), short_timeouts())
            .await
            .unwrap();

        let report = client.inspect().await.unwrap();
        assert_eq!(report.version.version, "710-1001-05");
        assert_eq!(report.relay_states.len(), 3);
        assert!(
            report
                .relay_states
                .values()
                .all(|reported_state| !reported_state)
        );
        assert!(client.unattributed_lines().next().is_none());
        client.close().await.unwrap();
        server.stop().await.unwrap();
    }

    #[tokio::test]
    async fn ip2cc_setstate_echo_is_accepted_as_exact_confirmation() {
        let server = FakeGlobalCacheServer::start(
            FakeGlobalCacheProfile::Ip2Cc,
            FakeGlobalCacheServerConfig::default(),
        )
        .await
        .unwrap();
        let mut client = GlobalCacheClient::connect(server.addr(), short_timeouts())
            .await
            .unwrap();
        client.inspect().await.unwrap();
        let connector = ConnectorAddress::new(1, 2).unwrap();

        assert!(client.set_state(connector, true).await.unwrap());
        assert!(client.get_state(connector).await.unwrap());

        client.close().await.unwrap();
        server.stop().await.unwrap();
    }

    #[tokio::test]
    async fn gc10012_setstate_is_confirmed_and_gc10006_is_rejected() {
        let relay_server = FakeGlobalCacheServer::start(
            FakeGlobalCacheProfile::Gc10012,
            FakeGlobalCacheServerConfig::default(),
        )
        .await
        .unwrap();
        let mut client = GlobalCacheClient::connect(relay_server.addr(), short_timeouts())
            .await
            .unwrap();
        let report = client.inspect().await.unwrap();
        let connector = ConnectorAddress::new(3, 2).unwrap();
        assert!(report.relay_states.contains_key(&connector));
        assert!(client.set_state(connector, true).await.unwrap());
        assert!(client.get_state(connector).await.unwrap());
        client.close().await.unwrap();
        relay_server.stop().await.unwrap();

        let incompatible_server = FakeGlobalCacheServer::start(
            FakeGlobalCacheProfile::Gc10006,
            FakeGlobalCacheServerConfig::default(),
        )
        .await
        .unwrap();
        let mut incompatible =
            GlobalCacheClient::connect(incompatible_server.addr(), short_timeouts())
                .await
                .unwrap();
        assert_eq!(
            incompatible.inspect().await.unwrap_err(),
            GlobalCacheClientError::NoRelayCapability
        );
        incompatible.close().await.unwrap();
        incompatible_server.stop().await.unwrap();
    }

    #[tokio::test]
    async fn silent_command_times_out_without_becoming_a_false_state() {
        let mut silent_commands = BTreeSet::new();
        silent_commands.insert("getstate,1:1".to_owned());
        let server = FakeGlobalCacheServer::start(
            FakeGlobalCacheProfile::Ip2Cc,
            FakeGlobalCacheServerConfig {
                silent_commands,
                ..FakeGlobalCacheServerConfig::default()
            },
        )
        .await
        .unwrap();
        let mut client = GlobalCacheClient::connect(server.addr(), short_timeouts())
            .await
            .unwrap();

        assert_eq!(
            client
                .get_state(ConnectorAddress::new(1, 1).unwrap())
                .await
                .unwrap_err(),
            GlobalCacheClientError::TransactionTimeout("getstate")
        );
        client.close().await.unwrap();
        server.stop().await.unwrap();
    }
}
