use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    net::{IpAddr, Ipv4Addr, SocketAddr},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::{Mutex, watch},
    task::JoinHandle,
    time::sleep,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FakeGlobalCacheProfile {
    Ip2Cc,
    Gc10012,
    Gc10006,
}

#[derive(Debug, Clone)]
pub struct FakeGlobalCacheServerConfig {
    pub bind_addr: SocketAddr,
    pub response_chunk_size: Option<usize>,
    pub response_delay: Duration,
    pub silent_commands: BTreeSet<String>,
    pub eof_after_commands: BTreeSet<String>,
    pub forced_errors: BTreeMap<String, String>,
    pub connection_limit: Option<usize>,
    pub profiles_by_connection: Vec<FakeGlobalCacheProfile>,
    pub reboot_on_connection: bool,
}

impl Default for FakeGlobalCacheServerConfig {
    fn default() -> Self {
        Self {
            bind_addr: SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0),
            response_chunk_size: None,
            response_delay: Duration::ZERO,
            silent_commands: BTreeSet::new(),
            eof_after_commands: BTreeSet::new(),
            forced_errors: BTreeMap::new(),
            connection_limit: None,
            profiles_by_connection: Vec::new(),
            reboot_on_connection: false,
        }
    }
}

#[derive(Debug)]
pub struct FakeGlobalCache {
    profile: FakeGlobalCacheProfile,
    relay_states: BTreeMap<(u16, u16), bool>,
    command_log: Vec<String>,
}

impl FakeGlobalCache {
    pub fn new(profile: FakeGlobalCacheProfile) -> Self {
        let relay_module = match profile {
            FakeGlobalCacheProfile::Ip2Cc => Some(1),
            FakeGlobalCacheProfile::Gc10012 => Some(3),
            FakeGlobalCacheProfile::Gc10006 => None,
        };
        let relay_states = relay_module
            .map(|module| {
                (1..=3)
                    .map(|port| ((module, port), false))
                    .collect::<BTreeMap<_, _>>()
            })
            .unwrap_or_default();

        Self {
            profile,
            relay_states,
            command_log: Vec::new(),
        }
    }

    pub fn handle_command(&mut self, command: &str) -> Vec<String> {
        let command = command.trim_end_matches('\r');
        self.command_log.push(command.to_owned());

        match command {
            "getversion" => self.version_response(),
            "getdevices" => self.devices_response(),
            _ if command.starts_with("getstate,") => self.getstate_response(command),
            _ if command.starts_with("setstate,") => self.setstate_response(command),
            _ => vec!["unknowncommand 1".to_owned()],
        }
    }

    pub fn relay_state(&self, module: u16, port: u16) -> Option<bool> {
        self.relay_states.get(&(module, port)).copied()
    }

    pub fn setstate_count(&self) -> usize {
        self.command_log
            .iter()
            .filter(|command| command.starts_with("setstate,"))
            .count()
    }

    pub fn reboot(&mut self) {
        for state in self.relay_states.values_mut() {
            *state = false;
        }
    }

    pub fn replace_profile(&mut self, profile: FakeGlobalCacheProfile) {
        let previous_log = std::mem::take(&mut self.command_log);
        *self = Self::new(profile);
        self.command_log = previous_log;
    }

    fn version_response(&self) -> Vec<String> {
        match self.profile {
            FakeGlobalCacheProfile::Ip2Cc => vec!["710-1001-05".to_owned()],
            FakeGlobalCacheProfile::Gc10012 | FakeGlobalCacheProfile::Gc10006 => {
                vec!["version,0,3.2.1".to_owned()]
            }
        }
    }

    fn devices_response(&self) -> Vec<String> {
        let mut lines = match self.profile {
            FakeGlobalCacheProfile::Ip2Cc => vec!["device,1,3 RELAY".to_owned()],
            FakeGlobalCacheProfile::Gc10012 => vec![
                "device,1,3 IR".to_owned(),
                "device,2,1 SERIAL".to_owned(),
                "device,3,3 RELAY".to_owned(),
            ],
            FakeGlobalCacheProfile::Gc10006 => {
                vec!["device,1,3 IR".to_owned(), "device,2,1 SERIAL".to_owned()]
            }
        };
        lines.push("endlistdevices".to_owned());
        lines
    }

    fn getstate_response(&self, command: &str) -> Vec<String> {
        let Some((module, port)) = parse_connector(command.trim_start_matches("getstate,")) else {
            return vec!["unknowncommand 2".to_owned()];
        };
        let Some(state) = self.relay_state(module, port) else {
            return vec![format!("ERR_{module}:{port},4")];
        };
        vec![format!("state,{module}:{port},{}", u8::from(state))]
    }

    fn setstate_response(&mut self, command: &str) -> Vec<String> {
        let mut fields = command.trim_start_matches("setstate,").split(',');
        let Some(connector) = fields.next() else {
            return vec!["unknowncommand 2".to_owned()];
        };
        let Some(raw_state) = fields.next() else {
            return vec!["unknowncommand 2".to_owned()];
        };
        if fields.next().is_some() {
            return vec!["unknowncommand 2".to_owned()];
        }
        let Some((module, port)) = parse_connector(connector) else {
            return vec!["unknowncommand 2".to_owned()];
        };
        let state = match raw_state {
            "0" => false,
            "1" => true,
            _ => return vec![format!("ERR_{module}:{port},5")],
        };
        let Some(stored) = self.relay_states.get_mut(&(module, port)) else {
            return vec![format!("ERR_{module}:{port},4")];
        };
        *stored = state;
        let response_prefix = match self.profile {
            FakeGlobalCacheProfile::Ip2Cc => "setstate",
            FakeGlobalCacheProfile::Gc10012 | FakeGlobalCacheProfile::Gc10006 => "state",
        };
        vec![format!(
            "{response_prefix},{module}:{port},{}",
            u8::from(state)
        )]
    }
}

#[derive(Debug)]
pub struct FakeGlobalCacheServer {
    addr: SocketAddr,
    device: Arc<Mutex<FakeGlobalCache>>,
    shutdown_tx: watch::Sender<bool>,
    task: JoinHandle<io::Result<()>>,
}

impl FakeGlobalCacheServer {
    pub async fn start(
        profile: FakeGlobalCacheProfile,
        config: FakeGlobalCacheServerConfig,
    ) -> io::Result<Self> {
        let listener = TcpListener::bind(config.bind_addr).await?;
        let addr = listener.local_addr()?;
        let device = Arc::new(Mutex::new(FakeGlobalCache::new(profile)));
        let (shutdown_tx, shutdown_rx) = watch::channel(false);
        let task_device = Arc::clone(&device);
        let task = tokio::spawn(run_server(listener, task_device, config, shutdown_rx));

        Ok(Self {
            addr,
            device,
            shutdown_tx,
            task,
        })
    }

    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    pub fn device(&self) -> Arc<Mutex<FakeGlobalCache>> {
        Arc::clone(&self.device)
    }

    pub async fn stop(self) -> io::Result<()> {
        let _ = self.shutdown_tx.send(true);
        self.task
            .await
            .map_err(|error| io::Error::other(format!("fake server task failed: {error}")))?
    }
}

async fn run_server(
    listener: TcpListener,
    device: Arc<Mutex<FakeGlobalCache>>,
    config: FakeGlobalCacheServerConfig,
    mut shutdown_rx: watch::Receiver<bool>,
) -> io::Result<()> {
    let active_connections = Arc::new(AtomicUsize::new(0));
    let connection_count = Arc::new(AtomicUsize::new(0));
    let config = Arc::new(config);

    loop {
        tokio::select! {
            changed = shutdown_rx.changed() => {
                if changed.is_err() || *shutdown_rx.borrow() {
                    return Ok(());
                }
            }
            accepted = listener.accept() => {
                let (stream, _) = accepted?;
                let active = active_connections.fetch_add(1, Ordering::SeqCst);
                if config.connection_limit.is_some_and(|limit| active >= limit) {
                    active_connections.fetch_sub(1, Ordering::SeqCst);
                    drop(stream);
                    continue;
                }

                let connection_index = connection_count.fetch_add(1, Ordering::SeqCst);
                {
                    let mut fake = device.lock().await;
                    if let Some(profile) = config.profiles_by_connection.get(connection_index) {
                        fake.replace_profile(*profile);
                    }
                    if config.reboot_on_connection {
                        fake.reboot();
                    }
                }

                let connection_device = Arc::clone(&device);
                let connection_config = Arc::clone(&config);
                let connection_shutdown = shutdown_rx.clone();
                let connection_active = Arc::clone(&active_connections);
                tokio::spawn(async move {
                    let _guard = ActiveConnectionGuard(connection_active);
                    let _ = handle_connection(
                        stream,
                        connection_device,
                        connection_config,
                        connection_shutdown,
                    )
                    .await;
                });
            }
        }
    }
}

struct ActiveConnectionGuard(Arc<AtomicUsize>);

impl Drop for ActiveConnectionGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

async fn handle_connection(
    mut stream: TcpStream,
    device: Arc<Mutex<FakeGlobalCache>>,
    config: Arc<FakeGlobalCacheServerConfig>,
    mut shutdown_rx: watch::Receiver<bool>,
) -> io::Result<()> {
    let mut buffered = Vec::new();
    let mut read_buffer = [0_u8; 2_048];

    loop {
        let read = tokio::select! {
            changed = shutdown_rx.changed() => {
                if changed.is_err() || *shutdown_rx.borrow() {
                    return Ok(());
                }
                continue;
            }
            read = stream.read(&mut read_buffer) => read?,
        };
        if read == 0 {
            return Ok(());
        }
        buffered.extend_from_slice(&read_buffer[..read]);

        let mut response = Vec::new();
        let mut close_after_response = false;
        while let Some(position) = buffered.iter().position(|byte| *byte == b'\r') {
            let command_bytes = buffered.drain(..=position).collect::<Vec<_>>();
            let command = String::from_utf8_lossy(&command_bytes[..position]).into_owned();

            if config.silent_commands.contains(&command) {
                continue;
            }

            let lines = if let Some(error) = config.forced_errors.get(&command) {
                vec![error.clone()]
            } else {
                device.lock().await.handle_command(&command)
            };
            for line in lines {
                response.extend_from_slice(line.as_bytes());
                response.push(b'\r');
            }
            close_after_response |= config.eof_after_commands.contains(&command);
        }

        if response.is_empty() {
            if close_after_response {
                return Ok(());
            }
            continue;
        }
        if !config.response_delay.is_zero() {
            sleep(config.response_delay).await;
        }
        write_response(&mut stream, &response, config.response_chunk_size).await?;
        if close_after_response {
            return Ok(());
        }
    }
}

async fn write_response(
    stream: &mut TcpStream,
    response: &[u8],
    response_chunk_size: Option<usize>,
) -> io::Result<()> {
    if let Some(chunk_size) = response_chunk_size.filter(|size| *size > 0) {
        for chunk in response.chunks(chunk_size) {
            stream.write_all(chunk).await?;
            tokio::task::yield_now().await;
        }
    } else {
        stream.write_all(response).await?;
    }
    stream.flush().await
}

fn parse_connector(connector: &str) -> Option<(u16, u16)> {
    let (module, port) = connector.split_once(':')?;
    Some((module.parse().ok()?, port.parse().ok()?))
}

#[cfg(test)]
mod tests {
    use std::{
        collections::{BTreeMap, BTreeSet},
        time::Duration,
    };

    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpStream,
        time::{sleep, timeout},
    };

    use super::{
        FakeGlobalCache, FakeGlobalCacheProfile, FakeGlobalCacheServer, FakeGlobalCacheServerConfig,
    };

    #[test]
    fn ip2cc_exposes_and_controls_three_relays() {
        let mut fake = FakeGlobalCache::new(FakeGlobalCacheProfile::Ip2Cc);

        assert_eq!(
            fake.handle_command("getdevices\r"),
            vec!["device,1,3 RELAY".to_owned(), "endlistdevices".to_owned()]
        );
        assert_eq!(
            fake.handle_command("setstate,1:2,1\r"),
            vec!["setstate,1:2,1".to_owned()]
        );
        assert_eq!(fake.relay_state(1, 2), Some(true));
        fake.reboot();
        assert_eq!(fake.relay_state(1, 2), Some(false));
    }

    #[test]
    fn gc10006_has_no_relay_capability() {
        let mut fake = FakeGlobalCache::new(FakeGlobalCacheProfile::Gc10006);

        assert_eq!(
            fake.handle_command("getdevices"),
            vec![
                "device,1,3 IR".to_owned(),
                "device,2,1 SERIAL".to_owned(),
                "endlistdevices".to_owned()
            ]
        );
        assert_eq!(
            fake.handle_command("setstate,3:1,1"),
            vec!["ERR_3:1,4".to_owned()]
        );
    }

    #[tokio::test]
    async fn tcp_server_fragments_and_groups_cr_framed_responses() {
        let server = FakeGlobalCacheServer::start(
            FakeGlobalCacheProfile::Ip2Cc,
            FakeGlobalCacheServerConfig {
                response_chunk_size: Some(2),
                ..FakeGlobalCacheServerConfig::default()
            },
        )
        .await
        .unwrap();
        let mut stream = TcpStream::connect(server.addr()).await.unwrap();
        stream.write_all(b"getversion\rgetdevices\r").await.unwrap();

        assert_eq!(
            read_lines(&mut stream, 3).await,
            vec!["710-1001-05", "device,1,3 RELAY", "endlistdevices"]
        );
        server.stop().await.unwrap();
    }

    #[tokio::test]
    async fn tcp_server_can_inject_timeout_eof_error_and_reboot() {
        let mut silent_commands = BTreeSet::new();
        silent_commands.insert("getstate,1:1".to_owned());
        let mut eof_after_commands = BTreeSet::new();
        eof_after_commands.insert("getversion".to_owned());
        let mut forced_errors = BTreeMap::new();
        forced_errors.insert("setstate,1:3,1".to_owned(), "ERR_1:3,6".to_owned());

        let server = FakeGlobalCacheServer::start(
            FakeGlobalCacheProfile::Ip2Cc,
            FakeGlobalCacheServerConfig {
                silent_commands,
                eof_after_commands,
                forced_errors,
                reboot_on_connection: true,
                ..FakeGlobalCacheServerConfig::default()
            },
        )
        .await
        .unwrap();

        let mut timeout_stream = TcpStream::connect(server.addr()).await.unwrap();
        timeout_stream.write_all(b"getstate,1:1\r").await.unwrap();
        let mut byte = [0_u8; 1];
        assert!(
            timeout(Duration::from_millis(25), timeout_stream.read(&mut byte))
                .await
                .is_err()
        );
        drop(timeout_stream);

        let mut error_stream = TcpStream::connect(server.addr()).await.unwrap();
        error_stream.write_all(b"setstate,1:3,1\r").await.unwrap();
        assert_eq!(read_lines(&mut error_stream, 1).await, vec!["ERR_1:3,6"]);
        drop(error_stream);

        let mut eof_stream = TcpStream::connect(server.addr()).await.unwrap();
        eof_stream.write_all(b"getversion\r").await.unwrap();
        assert_eq!(read_lines(&mut eof_stream, 1).await, vec!["710-1001-05"]);
        assert_eq!(eof_stream.read(&mut byte).await.unwrap(), 0);
        server.stop().await.unwrap();
    }

    #[tokio::test]
    async fn tcp_server_can_change_capabilities_after_reconnection() {
        let server = FakeGlobalCacheServer::start(
            FakeGlobalCacheProfile::Ip2Cc,
            FakeGlobalCacheServerConfig {
                profiles_by_connection: vec![
                    FakeGlobalCacheProfile::Ip2Cc,
                    FakeGlobalCacheProfile::Gc10006,
                ],
                ..FakeGlobalCacheServerConfig::default()
            },
        )
        .await
        .unwrap();

        let mut first = TcpStream::connect(server.addr()).await.unwrap();
        first.write_all(b"getdevices\r").await.unwrap();
        assert_eq!(
            read_lines(&mut first, 2).await,
            vec!["device,1,3 RELAY", "endlistdevices"]
        );
        drop(first);
        sleep(Duration::from_millis(10)).await;

        let mut second = TcpStream::connect(server.addr()).await.unwrap();
        second.write_all(b"getdevices\r").await.unwrap();
        assert_eq!(
            read_lines(&mut second, 3).await,
            vec!["device,1,3 IR", "device,2,1 SERIAL", "endlistdevices"]
        );
        server.stop().await.unwrap();
    }

    async fn read_lines(stream: &mut TcpStream, expected: usize) -> Vec<String> {
        let mut bytes = Vec::new();
        let mut byte = [0_u8; 1];
        while bytes.iter().filter(|value| **value == b'\r').count() < expected {
            timeout(Duration::from_secs(1), stream.read_exact(&mut byte))
                .await
                .expect("fake server response timed out")
                .expect("fake server closed before all lines arrived");
            bytes.push(byte[0]);
        }

        String::from_utf8(bytes)
            .unwrap()
            .split_terminator('\r')
            .map(str::to_owned)
            .collect()
    }
}
