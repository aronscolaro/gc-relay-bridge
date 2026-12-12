use std::{net::SocketAddrV4, time::Duration};

use super::{
    poll_reply::{ArtPollReplyConfig, ArtPollReplyError, build_artpoll_replies},
    protocol::ArtPollPacket,
};

const MAX_POLL_REPLY_DELAY_MS: u64 = 1_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArtPollResponse {
    DisabledMissingOemCode,
    NotTargeted,
    Ready {
        delay: Duration,
        packets: Vec<Vec<u8>>,
    },
}

#[derive(Debug, Clone, Default)]
pub struct ArtPollResponder {
    config: Option<ArtPollReplyConfig>,
}

impl ArtPollResponder {
    pub fn disabled() -> Self {
        Self { config: None }
    }

    pub fn enabled(config: ArtPollReplyConfig) -> Result<Self, ArtPollReplyError> {
        build_artpoll_replies(&config)?;
        Ok(Self {
            config: Some(config),
        })
    }

    pub fn response_for(
        &self,
        poll: &ArtPollPacket,
        remote: SocketAddrV4,
        now_ms: u64,
    ) -> Result<ArtPollResponse, ArtPollReplyError> {
        let Some(config) = &self.config else {
            return Ok(ArtPollResponse::DisabledMissingOemCode);
        };
        if !poll.matches_any_port_address(&config.port_addresses) {
            return Ok(ArtPollResponse::NotTargeted);
        }
        let seed = u64::from(u32::from(*remote.ip()))
            ^ u64::from(remote.port())
            ^ now_ms
            ^ u64::from(config.node_report_counter);
        Ok(ArtPollResponse::Ready {
            delay: Duration::from_millis(seed % (MAX_POLL_REPLY_DELAY_MS + 1)),
            packets: build_artpoll_replies(config)?,
        })
    }
}

#[cfg(test)]
mod tests {
    use std::net::{Ipv4Addr, SocketAddrV4};

    use super::{ArtPollResponder, ArtPollResponse, MAX_POLL_REPLY_DELAY_MS};
    use crate::integrations::artnet::{poll_reply::ArtPollReplyConfig, protocol::ArtPollPacket};

    fn poll(targeted: bool, bottom: u16, top: u16) -> ArtPollPacket {
        ArtPollPacket {
            protocol_version: 14,
            flags: if targeted { 0x20 } else { 0 },
            diagnostic_priority: 0,
            target_top: top,
            target_bottom: bottom,
            esta_man: 0,
            oem_code: 0,
        }
    }

    #[test]
    fn responder_is_disabled_without_official_oem_code() {
        assert_eq!(
            ArtPollResponder::disabled()
                .response_for(
                    &poll(false, 0, 0),
                    SocketAddrV4::new(Ipv4Addr::LOCALHOST, 6454),
                    0,
                )
                .unwrap(),
            ArtPollResponse::DisabledMissingOemCode
        );
    }

    #[test]
    fn targeted_poll_filters_and_delay_never_exceeds_one_second() {
        let config = ArtPollReplyConfig::nova_xd(
            Ipv4Addr::new(192, 0, 2, 50),
            0x1234,
            0x4e58,
            [2, 0, 0, 0, 0, 1],
            vec![1, 2],
        );
        let responder = ArtPollResponder::enabled(config).unwrap();
        let remote = SocketAddrV4::new(Ipv4Addr::new(192, 0, 2, 100), 6454);

        assert_eq!(
            responder
                .response_for(&poll(true, 3, 4), remote, 0)
                .unwrap(),
            ArtPollResponse::NotTargeted
        );
        let ArtPollResponse::Ready { delay, packets } = responder
            .response_for(&poll(true, 1, 1), remote, 99)
            .unwrap()
        else {
            panic!("expected response");
        };
        assert!(delay.as_millis() <= u128::from(MAX_POLL_REPLY_DELAY_MS));
        assert_eq!(packets.len(), 2);
    }
}
