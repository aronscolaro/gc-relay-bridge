use std::{
    net::{Ipv4Addr, SocketAddrV4},
    str::FromStr,
    sync::{Arc, Mutex},
    time::Instant,
};

use if_addrs::IfAddr;
use serde::Serialize;
use tokio::{sync::RwLock, task::JoinHandle, time::sleep};

use crate::engine::automation_runtime::AutomationInput;

use super::{
    monitor::{ArtNetMonitor, ArtNetMonitorSnapshot},
    poll_responder::{ArtPollResponder, ArtPollResponse},
    protocol::ARTNET_PORT,
    receiver::{ArtNetIngressEvent, ArtNetReceiver},
};

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ArtNetNetworkInterface {
    pub id: String,
    pub name: String,
    pub ipv4: String,
    pub netmask: String,
    pub broadcast: Option<String>,
    pub loopback: bool,
}

pub fn list_ipv4_interfaces() -> Result<Vec<ArtNetNetworkInterface>, String> {
    let mut interfaces = if_addrs::get_if_addrs()
        .map_err(|error| format!("could not list network interfaces: {error}"))?
        .into_iter()
        .filter_map(|interface| {
            let IfAddr::V4(address) = interface.addr else {
                return None;
            };
            Some(ArtNetNetworkInterface {
                id: format!("{}@{}", interface.name, address.ip),
                name: interface.name,
                ipv4: address.ip.to_string(),
                netmask: address.netmask.to_string(),
                broadcast: address.broadcast.map(|value| value.to_string()),
                loopback: address.ip.is_loopback(),
            })
        })
        .collect::<Vec<_>>();
    interfaces.sort_unstable_by(|left, right| {
        left.loopback
            .cmp(&right.loopback)
            .then_with(|| left.name.cmp(&right.name))
            .then_with(|| left.ipv4.cmp(&right.ipv4))
    });
    Ok(interfaces)
}

#[derive(Debug)]
pub struct ArtNetService {
    monitor: Arc<RwLock<ArtNetMonitor>>,
    task: Mutex<Option<JoinHandle<()>>>,
    started_at: Instant,
    automation_tx: Option<tokio::sync::mpsc::UnboundedSender<AutomationInput>>,
}

impl Default for ArtNetService {
    fn default() -> Self {
        Self {
            monitor: Arc::new(RwLock::new(ArtNetMonitor::default())),
            task: Mutex::new(None),
            started_at: Instant::now(),
            automation_tx: None,
        }
    }
}

impl ArtNetService {
    pub fn with_automation(
        automation_tx: tokio::sync::mpsc::UnboundedSender<AutomationInput>,
    ) -> Self {
        Self {
            automation_tx: Some(automation_tx),
            ..Self::default()
        }
    }

    pub async fn start(&self, interface_ipv4: &str, port_address: u16) -> Result<(), String> {
        self.start_on_interface(interface_ipv4, interface_ipv4, port_address)
            .await
    }

    pub async fn start_on_interface(
        &self,
        interface_id: &str,
        interface_ipv4: &str,
        port_address: u16,
    ) -> Result<(), String> {
        if port_address > 0x7fff {
            return Err("Port-Address must be between 0 and 32767".to_owned());
        }
        let interface_ipv4 =
            Ipv4Addr::from_str(interface_ipv4).map_err(|_| "invalid IPv4 interface".to_owned())?;

        let known_interface = list_ipv4_interfaces()?
            .into_iter()
            .any(|interface| interface.ipv4 == interface_ipv4.to_string());
        if !known_interface {
            return Err("the IPv4 address is not assigned to a local interface".to_owned());
        }

        let already_running = {
            let monitor = self.monitor.read().await;
            let snapshot = monitor.clone().snapshot(self.now_ms());
            snapshot.running
                && snapshot.interface_ipv4.as_deref() == Some(&interface_ipv4.to_string())
                && snapshot.port_address == port_address
        };
        if already_running {
            return Ok(());
        }

        self.abort_task();
        let receiver = ArtNetReceiver::bind_standard(interface_ipv4)
            .await
            .map_err(|error| {
                format!(
                    "could not open {}:{} for Art-Net: {error}",
                    interface_ipv4, ARTNET_PORT
                )
            })?;
        tracing::info!(
            interface_ipv4 = %interface_ipv4,
            port_address,
            udp_port = ARTNET_PORT,
            "Art-Net monitor started"
        );
        self.start_receiver(receiver, interface_id, interface_ipv4, port_address)
            .await;
        Ok(())
    }

    async fn start_receiver(
        &self,
        receiver: ArtNetReceiver,
        interface_id: &str,
        interface_ipv4: Ipv4Addr,
        port_address: u16,
    ) {
        {
            let mut monitor = self.monitor.write().await;
            monitor.start(interface_ipv4.to_string(), port_address, self.now_ms());
        }

        let monitor = Arc::clone(&self.monitor);
        let started_at = self.started_at;
        let interface_id = interface_id.to_owned();
        let automation_tx = self.automation_tx.clone();
        let task = tokio::spawn(async move {
            run_receiver(receiver, monitor, started_at, interface_id, automation_tx).await;
        });
        *self.task.lock().expect("Art-Net task mutex poisoned") = Some(task);
    }

    pub async fn stop(&self) {
        self.abort_task();
        self.monitor.write().await.stop();
    }

    pub async fn clear_highlights(&self) {
        self.monitor.write().await.clear_highlights(self.now_ms());
    }

    pub async fn snapshot(&self) -> ArtNetMonitorSnapshot {
        self.monitor.write().await.snapshot(self.now_ms())
    }

    fn abort_task(&self) {
        if let Some(task) = self
            .task
            .lock()
            .expect("Art-Net task mutex poisoned")
            .take()
        {
            task.abort();
        }
    }

    fn now_ms(&self) -> u64 {
        self.started_at.elapsed().as_millis() as u64
    }
}

async fn run_receiver(
    mut receiver: ArtNetReceiver,
    monitor: Arc<RwLock<ArtNetMonitor>>,
    started_at: Instant,
    interface_id: String,
    automation_tx: Option<tokio::sync::mpsc::UnboundedSender<AutomationInput>>,
) {
    let responder = ArtPollResponder::disabled();
    loop {
        let now_ms = started_at.elapsed().as_millis() as u64;
        let event = match receiver.receive(now_ms).await {
            Ok(event) => event,
            Err(error) => {
                monitor
                    .write()
                    .await
                    .fail(format!("receptor Art-Net interrompido: {error}"));
                return;
            }
        };

        match event {
            ArtNetIngressEvent::DmxAccepted {
                source,
                packet,
                sequence,
            } => {
                tracing::debug!(
                    source_ipv4 = %source.remote_ipv4,
                    physical = source.physical,
                    port_address = packet.port_address,
                    sequence = packet.sequence,
                    payload_length = packet.payload.len(),
                    "accepted ArtDmx"
                );
                {
                    let mut state = monitor.write().await;
                    state.ingest(source, &packet, sequence, now_ms);
                    state.update_metrics(receiver.metrics());
                }
                if let Some(tx) = &automation_tx {
                    let _ = tx.send(AutomationInput::ArtNet {
                        interface_id: interface_id.clone(),
                        source,
                        packet,
                    });
                }
            }
            ArtNetIngressEvent::Poll { remote, packet } => {
                {
                    monitor.write().await.update_metrics(receiver.metrics());
                }
                match responder.response_for(&packet, remote, now_ms) {
                    Ok(ArtPollResponse::Ready { delay, packets }) => {
                        sleep(delay).await;
                        for packet in packets {
                            if let Err(error) = receiver.send_unicast(&packet, remote).await {
                                monitor
                                    .write()
                                    .await
                                    .fail(format!("failed to reply to ArtPoll: {error}"));
                                return;
                            }
                        }
                    }
                    Ok(ArtPollResponse::DisabledMissingOemCode | ArtPollResponse::NotTargeted) => {}
                    Err(error) => {
                        monitor
                            .write()
                            .await
                            .fail(format!("invalid ArtPollReply: {error}"));
                        return;
                    }
                }
            }
            ArtNetIngressEvent::DmxSequenceRejected { .. }
            | ArtNetIngressEvent::Unsupported { .. } => {
                monitor.write().await.update_metrics(receiver.metrics());
            }
            ArtNetIngressEvent::Invalid { error, remote } => {
                tracing::warn!(%remote, %error, "invalid Art-Net datagram");
                monitor.write().await.update_metrics(receiver.metrics());
            }
        }
    }
}

pub async fn send_local_artnet_probe(target: SocketAddrV4, packet: &[u8]) -> Result<usize, String> {
    let socket = tokio::net::UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))
        .await
        .map_err(|error| error.to_string())?;
    socket
        .send_to(packet, target)
        .await
        .map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use std::{net::Ipv4Addr, time::Duration};

    use crate::simulators::artnet::ArtNetGenerator;

    use super::{ArtNetReceiver, ArtNetService, list_ipv4_interfaces};

    #[test]
    fn interface_listing_contains_loopback_on_supported_test_hosts() {
        let interfaces = list_ipv4_interfaces().unwrap();
        assert!(!interfaces.is_empty());
        assert!(interfaces.iter().any(|interface| interface.loopback));
        assert!(
            interfaces
                .iter()
                .all(|interface| !interface.ipv4.is_empty())
        );
    }

    #[tokio::test]
    async fn service_receives_loopback_artdmx_and_publishes_snapshot() {
        let service = ArtNetService::default();
        let receiver = ArtNetReceiver::bind(Ipv4Addr::LOCALHOST, 0).await.unwrap();
        let endpoint = receiver.local_addr().unwrap();
        service
            .start_receiver(receiver, "127.0.0.1", Ipv4Addr::LOCALHOST, 1)
            .await;
        let mut generator = ArtNetGenerator::bind(endpoint, 1, 0, true).await.unwrap();
        generator.send_level(128, 204).await.unwrap();
        tokio::time::sleep(Duration::from_millis(30)).await;

        let snapshot = service.snapshot().await;
        assert_eq!(snapshot.metrics.datagrams_total, 1);
        assert_eq!(snapshot.metrics.accepted_dmx, 1);
        assert_eq!(snapshot.channels[127].value, Some(204));
        assert_eq!(snapshot.source.unwrap().ipv4, "127.0.0.1");
        service.stop().await;
    }
}
