use std::{collections::VecDeque, net::SocketAddr, time::Duration};

use thiserror::Error;
use tokio::{
    sync::{mpsc, oneshot, watch},
    task::JoinHandle,
    time::{Instant, interval_at, sleep_until},
};

use super::{
    client::{GlobalCacheClient, GlobalCacheClientError, GlobalCacheTimeouts, InspectionReport},
    protocol::{ConnectorAddress, DeviceLine},
};

const REQUEST_QUEUE_CAPACITY: usize = 128;

#[derive(Debug, Clone, Copy)]
pub struct GlobalCacheSessionConfig {
    pub timeouts: GlobalCacheTimeouts,
    pub health_check_interval: Duration,
    pub initial_backoff: Duration,
    pub maximum_backoff: Duration,
}

impl Default for GlobalCacheSessionConfig {
    fn default() -> Self {
        Self {
            timeouts: GlobalCacheTimeouts::default(),
            health_check_interval: Duration::from_secs(10),
            initial_backoff: Duration::from_millis(500),
            maximum_backoff: Duration::from_secs(30),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GlobalCacheSessionStatus {
    Disconnected,
    Connecting,
    Ready {
        version: String,
        relay_count: usize,
    },
    BackingOff {
        attempt: u32,
        retry_in_ms: u64,
        last_error: String,
    },
    Incompatible {
        reason: String,
    },
    RevalidationRequired {
        reason: String,
    },
    Stopped,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum GlobalCacheSessionError {
    #[error(transparent)]
    Client(#[from] GlobalCacheClientError),
    #[error("Global Caché session request queue is closed")]
    QueueClosed,
    #[error("connector is absent from the validated RELAY capabilities")]
    ConnectorUnavailable,
    #[error("device capabilities changed and require explicit revalidation")]
    CapabilitiesChanged,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct CapabilityFingerprint(Vec<(u16, u16, String, Option<String>)>);

impl CapabilityFingerprint {
    fn from_devices(devices: &[DeviceLine]) -> Self {
        let mut entries = devices
            .iter()
            .map(|device| {
                (
                    device.module,
                    device.ports,
                    device.device_type.to_ascii_uppercase(),
                    device
                        .subtype
                        .as_ref()
                        .map(|value| value.to_ascii_uppercase()),
                )
            })
            .collect::<Vec<_>>();
        entries.sort();
        Self(entries)
    }
}

enum SessionRequest {
    Inspect {
        response: oneshot::Sender<Result<InspectionReport, GlobalCacheSessionError>>,
    },
    GetState {
        connector: ConnectorAddress,
        response: oneshot::Sender<Result<bool, GlobalCacheSessionError>>,
    },
    SetState {
        connector: ConnectorAddress,
        state: bool,
        response: oneshot::Sender<Result<bool, GlobalCacheSessionError>>,
    },
    Stop {
        response: oneshot::Sender<()>,
    },
}

#[derive(Clone)]
pub struct GlobalCacheSessionHandle {
    request_tx: mpsc::Sender<SessionRequest>,
    status_rx: watch::Receiver<GlobalCacheSessionStatus>,
}

impl GlobalCacheSessionHandle {
    pub fn subscribe_status(&self) -> watch::Receiver<GlobalCacheSessionStatus> {
        self.status_rx.clone()
    }

    pub async fn inspect(&self) -> Result<InspectionReport, GlobalCacheSessionError> {
        let (response, receive) = oneshot::channel();
        self.request_tx
            .send(SessionRequest::Inspect { response })
            .await
            .map_err(|_| GlobalCacheSessionError::QueueClosed)?;
        receive
            .await
            .map_err(|_| GlobalCacheSessionError::QueueClosed)?
    }

    pub async fn get_state(
        &self,
        connector: ConnectorAddress,
    ) -> Result<bool, GlobalCacheSessionError> {
        let (response, receive) = oneshot::channel();
        self.request_tx
            .send(SessionRequest::GetState {
                connector,
                response,
            })
            .await
            .map_err(|_| GlobalCacheSessionError::QueueClosed)?;
        receive
            .await
            .map_err(|_| GlobalCacheSessionError::QueueClosed)?
    }

    pub async fn set_state(
        &self,
        connector: ConnectorAddress,
        state: bool,
    ) -> Result<bool, GlobalCacheSessionError> {
        let (response, receive) = oneshot::channel();
        self.request_tx
            .send(SessionRequest::SetState {
                connector,
                state,
                response,
            })
            .await
            .map_err(|_| GlobalCacheSessionError::QueueClosed)?;
        receive
            .await
            .map_err(|_| GlobalCacheSessionError::QueueClosed)?
    }
}

pub struct GlobalCacheSession {
    handle: GlobalCacheSessionHandle,
    task: JoinHandle<()>,
}

impl GlobalCacheSession {
    pub fn start(endpoint: SocketAddr, config: GlobalCacheSessionConfig) -> Self {
        let (request_tx, request_rx) = mpsc::channel(REQUEST_QUEUE_CAPACITY);
        let (status_tx, status_rx) = watch::channel(GlobalCacheSessionStatus::Disconnected);
        let task = tokio::spawn(run_session(endpoint, config, request_rx, status_tx));
        Self {
            handle: GlobalCacheSessionHandle {
                request_tx,
                status_rx,
            },
            task,
        }
    }

    pub fn handle(&self) -> GlobalCacheSessionHandle {
        self.handle.clone()
    }

    pub async fn stop(self) {
        let (response, receive) = oneshot::channel();
        if self
            .handle
            .request_tx
            .send(SessionRequest::Stop { response })
            .await
            .is_ok()
        {
            let _ = receive.await;
        }
        let _ = self.task.await;
    }
}

async fn run_session(
    endpoint: SocketAddr,
    config: GlobalCacheSessionConfig,
    mut request_rx: mpsc::Receiver<SessionRequest>,
    status_tx: watch::Sender<GlobalCacheSessionStatus>,
) {
    let mut client = None;
    let mut inspection = None;
    let mut validated_capabilities = None;
    let mut pending_requests = VecDeque::new();
    let mut reconnect_at = Instant::now();
    let mut reconnect_attempt = 0_u32;
    let mut health = interval_at(
        Instant::now() + config.health_check_interval,
        config.health_check_interval,
    );

    loop {
        if client.is_none() {
            tokio::select! {
                request = request_rx.recv() => {
                    match request {
                        Some(SessionRequest::Stop { response }) => {
                            let _ = status_tx.send(GlobalCacheSessionStatus::Stopped);
                            let _ = response.send(());
                            return;
                        }
                        Some(request) => pending_requests.push_back(request),
                        None => {
                            let _ = status_tx.send(GlobalCacheSessionStatus::Stopped);
                            return;
                        }
                    }
                }
                _ = sleep_until(reconnect_at) => {
                    let _ = status_tx.send(GlobalCacheSessionStatus::Connecting);
                    match connect_and_inspect(endpoint, config.timeouts).await {
                        Ok((connected, report)) => {
                            let fingerprint = CapabilityFingerprint::from_devices(&report.devices);
                            if validated_capabilities
                                .as_ref()
                                .is_some_and(|validated| validated != &fingerprint)
                            {
                                let _ = status_tx.send(
                                    GlobalCacheSessionStatus::RevalidationRequired {
                                        reason: "módulos ou portas mudaram após reconexão".to_owned(),
                                    },
                                );
                                fail_pending(
                                    &mut pending_requests,
                                    GlobalCacheSessionError::CapabilitiesChanged,
                                );
                                reconnect_at = Instant::now() + config.maximum_backoff;
                                continue;
                            }
                            validated_capabilities.get_or_insert(fingerprint);
                            reconnect_attempt = 0;
                            let relay_count = report.relay_states.len();
                            let version = report.version.version.clone();
                            inspection = Some(report);
                            client = Some(connected);
                            let _ = status_tx.send(GlobalCacheSessionStatus::Ready {
                                version,
                                relay_count,
                            });
                        }
                        Err(error @ GlobalCacheClientError::NoRelayCapability) => {
                            let reason = error.to_string();
                            let _ = status_tx.send(GlobalCacheSessionStatus::Incompatible {
                                reason: reason.clone(),
                            });
                            fail_pending(
                                &mut pending_requests,
                                GlobalCacheSessionError::Client(error),
                            );
                            reconnect_at = Instant::now() + config.maximum_backoff;
                        }
                        Err(error) => {
                            reconnect_attempt = reconnect_attempt.saturating_add(1);
                            let delay = reconnect_delay(
                                config.initial_backoff,
                                config.maximum_backoff,
                                reconnect_attempt,
                            );
                            let _ = status_tx.send(GlobalCacheSessionStatus::BackingOff {
                                attempt: reconnect_attempt,
                                retry_in_ms: duration_ms(delay),
                                last_error: error.to_string(),
                            });
                            reconnect_at = Instant::now() + delay;
                        }
                    }
                }
            }
            continue;
        }

        if let Some(request) = pending_requests.pop_front() {
            if process_request(request, &mut client, inspection.as_ref()).await {
                schedule_reconnect(
                    &mut reconnect_attempt,
                    &mut reconnect_at,
                    &status_tx,
                    &config,
                    "sessão TCP perdida durante comando".to_owned(),
                );
            }
            continue;
        }

        tokio::select! {
            request = request_rx.recv() => {
                match request {
                    Some(SessionRequest::Stop { response }) => {
                        client.take();
                        let _ = status_tx.send(GlobalCacheSessionStatus::Stopped);
                        let _ = response.send(());
                        return;
                    }
                    Some(request) => pending_requests.push_back(request),
                    None => {
                        let _ = status_tx.send(GlobalCacheSessionStatus::Stopped);
                        return;
                    }
                }
            }
            _ = health.tick() => {
                let current_fingerprint = inspection
                    .as_ref()
                    .map(|report| CapabilityFingerprint::from_devices(&report.devices));
                let Some(connected) = client.as_mut() else {
                    continue;
                };
                match connected.inspect().await {
                    Ok(report) => {
                        let fingerprint = CapabilityFingerprint::from_devices(&report.devices);
                        if current_fingerprint.as_ref() != Some(&fingerprint) {
                            client = None;
                            inspection = None;
                            let _ = status_tx.send(
                                GlobalCacheSessionStatus::RevalidationRequired {
                                    reason: "capacidades mudaram durante health check".to_owned(),
                                },
                            );
                            reconnect_at = Instant::now() + config.maximum_backoff;
                        } else {
                            inspection = Some(report);
                        }
                    }
                    Err(error) => {
                        client = None;
                        inspection = None;
                        schedule_reconnect(
                            &mut reconnect_attempt,
                            &mut reconnect_at,
                            &status_tx,
                            &config,
                            error.to_string(),
                        );
                    }
                }
            }
        }
    }
}

async fn connect_and_inspect(
    endpoint: SocketAddr,
    timeouts: GlobalCacheTimeouts,
) -> Result<(GlobalCacheClient, InspectionReport), GlobalCacheClientError> {
    let mut client = GlobalCacheClient::connect(endpoint, timeouts).await?;
    let report = client.inspect().await?;
    Ok((client, report))
}

async fn process_request(
    request: SessionRequest,
    client: &mut Option<GlobalCacheClient>,
    inspection: Option<&InspectionReport>,
) -> bool {
    match request {
        SessionRequest::Inspect { response } => {
            let result = inspection
                .cloned()
                .ok_or(GlobalCacheSessionError::QueueClosed);
            let _ = response.send(result);
            false
        }
        SessionRequest::GetState {
            connector,
            response,
        } => {
            if !connector_is_valid(inspection, connector) {
                let _ = response.send(Err(GlobalCacheSessionError::ConnectorUnavailable));
                return false;
            }
            let result = client
                .as_mut()
                .expect("ready session has a client")
                .get_state(connector)
                .await
                .map_err(GlobalCacheSessionError::Client);
            let connection_lost = result.as_ref().is_err_and(error_loses_connection);
            let _ = response.send(result);
            if connection_lost {
                *client = None;
            }
            connection_lost
        }
        SessionRequest::SetState {
            connector,
            state,
            response,
        } => {
            if !connector_is_valid(inspection, connector) {
                let _ = response.send(Err(GlobalCacheSessionError::ConnectorUnavailable));
                return false;
            }
            let result = client
                .as_mut()
                .expect("ready session has a client")
                .set_state(connector, state)
                .await
                .map_err(GlobalCacheSessionError::Client);
            let connection_lost = result.as_ref().is_err_and(error_loses_connection);
            let _ = response.send(result);
            if connection_lost {
                *client = None;
            }
            connection_lost
        }
        SessionRequest::Stop { response } => {
            let _ = response.send(());
            false
        }
    }
}

fn connector_is_valid(inspection: Option<&InspectionReport>, connector: ConnectorAddress) -> bool {
    inspection.is_some_and(|report| report.relay_states.contains_key(&connector))
}

fn error_loses_connection(error: &GlobalCacheSessionError) -> bool {
    matches!(
        error,
        GlobalCacheSessionError::Client(
            GlobalCacheClientError::Eof
                | GlobalCacheClientError::Io(_)
                | GlobalCacheClientError::TransactionTimeout(_)
                | GlobalCacheClientError::Protocol(_)
        )
    )
}

fn fail_pending(pending: &mut VecDeque<SessionRequest>, error: GlobalCacheSessionError) {
    while let Some(request) = pending.pop_front() {
        match request {
            SessionRequest::Inspect { response } => {
                let _ = response.send(Err(clone_session_error(&error)));
            }
            SessionRequest::GetState { response, .. }
            | SessionRequest::SetState { response, .. } => {
                let _ = response.send(Err(clone_session_error(&error)));
            }
            SessionRequest::Stop { response } => {
                let _ = response.send(());
            }
        }
    }
}

fn clone_session_error(error: &GlobalCacheSessionError) -> GlobalCacheSessionError {
    match error {
        GlobalCacheSessionError::Client(client) => {
            GlobalCacheSessionError::Client(clone_client_error(client))
        }
        GlobalCacheSessionError::QueueClosed => GlobalCacheSessionError::QueueClosed,
        GlobalCacheSessionError::ConnectorUnavailable => {
            GlobalCacheSessionError::ConnectorUnavailable
        }
        GlobalCacheSessionError::CapabilitiesChanged => {
            GlobalCacheSessionError::CapabilitiesChanged
        }
    }
}

fn clone_client_error(error: &GlobalCacheClientError) -> GlobalCacheClientError {
    match error {
        GlobalCacheClientError::ConnectTimeout => GlobalCacheClientError::ConnectTimeout,
        GlobalCacheClientError::TransactionTimeout(operation) => {
            GlobalCacheClientError::TransactionTimeout(operation)
        }
        GlobalCacheClientError::Eof => GlobalCacheClientError::Eof,
        GlobalCacheClientError::Io(message) => GlobalCacheClientError::Io(message.clone()),
        GlobalCacheClientError::Protocol(protocol) => {
            GlobalCacheClientError::Protocol(clone_protocol_error(protocol))
        }
        GlobalCacheClientError::Remote(remote) => GlobalCacheClientError::Remote(remote.clone()),
        GlobalCacheClientError::StateConfirmationMismatch => {
            GlobalCacheClientError::StateConfirmationMismatch
        }
        GlobalCacheClientError::NoRelayCapability => GlobalCacheClientError::NoRelayCapability,
    }
}

fn clone_protocol_error(
    error: &super::protocol::ProtocolParseError,
) -> super::protocol::ProtocolParseError {
    use super::protocol::ProtocolParseError;
    match error {
        ProtocolParseError::LineTooLong => ProtocolParseError::LineTooLong,
        ProtocolParseError::NonAscii => ProtocolParseError::NonAscii,
        ProtocolParseError::Malformed(line) => ProtocolParseError::Malformed(line.clone()),
    }
}

fn schedule_reconnect(
    reconnect_attempt: &mut u32,
    reconnect_at: &mut Instant,
    status_tx: &watch::Sender<GlobalCacheSessionStatus>,
    config: &GlobalCacheSessionConfig,
    last_error: String,
) {
    *reconnect_attempt = reconnect_attempt.saturating_add(1);
    let delay = reconnect_delay(
        config.initial_backoff,
        config.maximum_backoff,
        *reconnect_attempt,
    );
    *reconnect_at = Instant::now() + delay;
    let _ = status_tx.send(GlobalCacheSessionStatus::BackingOff {
        attempt: *reconnect_attempt,
        retry_in_ms: duration_ms(delay),
        last_error,
    });
}

fn reconnect_delay(initial: Duration, maximum: Duration, attempt: u32) -> Duration {
    let exponent = attempt.saturating_sub(1).min(16);
    let base_ms = duration_ms(initial)
        .saturating_mul(1_u64 << exponent)
        .min(duration_ms(maximum));
    let deterministic_jitter_percent = 80 + u64::from((attempt * 17) % 41);
    Duration::from_millis(
        base_ms
            .saturating_mul(deterministic_jitter_percent)
            .saturating_div(100)
            .min(duration_ms(maximum)),
    )
}

fn duration_ms(duration: Duration) -> u64 {
    duration.as_millis().min(u128::from(u64::MAX)) as u64
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use tokio::time::timeout;

    use crate::{
        integrations::global_cache::protocol::ConnectorAddress,
        simulators::global_cache::{
            FakeGlobalCacheProfile, FakeGlobalCacheServer, FakeGlobalCacheServerConfig,
        },
    };

    use super::{
        GlobalCacheSession, GlobalCacheSessionConfig, GlobalCacheSessionStatus, reconnect_delay,
    };

    fn test_config() -> GlobalCacheSessionConfig {
        GlobalCacheSessionConfig {
            health_check_interval: Duration::from_secs(60),
            initial_backoff: Duration::from_millis(10),
            maximum_backoff: Duration::from_millis(100),
            ..GlobalCacheSessionConfig::default()
        }
    }

    #[tokio::test]
    async fn session_serializes_requests_over_one_connection() {
        let server = FakeGlobalCacheServer::start(
            FakeGlobalCacheProfile::Ip2Cc,
            FakeGlobalCacheServerConfig {
                connection_limit: Some(1),
                ..FakeGlobalCacheServerConfig::default()
            },
        )
        .await
        .unwrap();
        let session = GlobalCacheSession::start(server.addr(), test_config());
        let handle = session.handle();
        wait_until_ready(handle.subscribe_status()).await;

        let connector = ConnectorAddress::new(1, 1).unwrap();
        assert!(handle.set_state(connector, true).await.unwrap());

        let mut requests = Vec::new();
        for _ in 0..10 {
            let request_handle = handle.clone();
            requests.push(tokio::spawn(async move {
                request_handle.get_state(connector).await.unwrap()
            }));
        }
        for request in requests {
            assert!(request.await.unwrap());
        }

        let report = handle.inspect().await.unwrap();
        assert_eq!(report.relay_states.len(), 3);
        session.stop().await;
        assert_eq!(server.device().lock().await.relay_state(1, 1), Some(true));
        server.stop().await.unwrap();
    }

    #[test]
    fn reconnect_backoff_is_bounded_and_jittered() {
        let initial = Duration::from_millis(500);
        let maximum = Duration::from_secs(30);
        let first = reconnect_delay(initial, maximum, 1);
        let second = reconnect_delay(initial, maximum, 2);
        let late = reconnect_delay(initial, maximum, 30);

        assert!((Duration::from_millis(400)..=Duration::from_millis(600)).contains(&first));
        assert!((Duration::from_millis(800)..=Duration::from_millis(1_200)).contains(&second));
        assert!(late <= maximum);
    }

    async fn wait_until_ready(mut status: tokio::sync::watch::Receiver<GlobalCacheSessionStatus>) {
        timeout(Duration::from_secs(1), async {
            loop {
                if matches!(*status.borrow(), GlobalCacheSessionStatus::Ready { .. }) {
                    return;
                }
                status.changed().await.unwrap();
            }
        })
        .await
        .expect("session did not become ready");
    }
}
