pub mod automation_core;
pub mod automation_runtime;
pub mod output_coordinator;
pub mod rule_engine;

#[cfg(test)]
mod integration_tests {
    use std::{net::Ipv4Addr, time::Duration};

    use tokio::{net::UdpSocket, time::timeout};

    use crate::{
        config::{RecoveryPolicy, SignalLossPolicy},
        domain::{GlobalMode, RuleState},
        engine::{
            output_coordinator::{
                AggregateEvaluation, CoordinatorAction, OutputCoordinator, OutputPolicy,
            },
            rule_engine::{LevelRule, aggregate_or},
        },
        simulators::{
            artnet::{ArtNetGenerator, build_artdmx},
            global_cache::{FakeGlobalCache, FakeGlobalCacheProfile},
            midi::MidiMockMessage,
        },
    };

    #[test]
    fn stable_artnet_flow_does_not_spam_global_cache() {
        let frame_off = build_artdmx(1, 0, 1, &[0, 0]).unwrap();
        let frame_on = build_artdmx(1, 0, 2, &[128, 0]).unwrap();
        let mut rule = LevelRule::new("rule-1", 128, 127, 0).unwrap();
        let mut coordinator = OutputCoordinator::new();
        coordinator.register_output(OutputPolicy {
            id: "output-1".to_owned(),
            enabled: true,
            commissioned: true,
            target_valid: true,
            connected: true,
            signal_loss_policy: SignalLossPolicy::HoldLast,
            recovery_policy: RecoveryPolicy::ReconcileImmediately,
            minimum_dwell_ms: 0,
        });
        coordinator.set_mode(GlobalMode::Armed);
        coordinator.confirm_observed("output-1", false).unwrap();

        let off_value = frame_off[18] as u16;
        assert_eq!(rule.apply_sample(off_value, 0), RuleState::Deasserted);
        let off_aggregate = aggregate_or([(true, rule.state())]).unwrap();
        assert_eq!(
            coordinator
                .evaluate("output-1", AggregateEvaluation::known(off_aggregate), 0,)
                .unwrap(),
            CoordinatorAction::None
        );

        let on_value = frame_on[18] as u16;
        assert_eq!(rule.apply_sample(on_value, 1), RuleState::Asserted);
        let on_aggregate = aggregate_or([(true, rule.state())]).unwrap();
        let action = coordinator
            .evaluate("output-1", AggregateEvaluation::known(on_aggregate), 1)
            .unwrap();
        let intent = match action {
            CoordinatorAction::CommandReady(intent) => intent,
            other => panic!("expected command, got {other:?}"),
        };

        assert!(coordinator.revalidate_intent(&intent));
        coordinator.mark_command_written(&intent, 1).unwrap();

        let mut fake = FakeGlobalCache::new(FakeGlobalCacheProfile::Ip2Cc);
        let responses = fake.handle_command(&format!("setstate,1:1,{}", u8::from(intent.target)));
        assert_eq!(responses, vec!["setstate,1:1,1".to_owned()]);
        coordinator.confirm_observed("output-1", true).unwrap();

        for tick in 2..10_002 {
            assert_eq!(rule.apply_sample(on_value, tick), RuleState::Asserted);
            let aggregate = aggregate_or([(true, rule.state())]).unwrap();
            assert_eq!(
                coordinator
                    .evaluate("output-1", AggregateEvaluation::known(aggregate), tick,)
                    .unwrap(),
                CoordinatorAction::None
            );
        }

        assert_eq!(fake.setstate_count(), 1);
        assert_eq!(fake.relay_state(1, 1), Some(true));
    }

    #[tokio::test]
    async fn udp_artnet_frame_drives_rule_and_fake_device() {
        let receiver = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let mut generator = ArtNetGenerator::bind(receiver.local_addr().unwrap(), 9, 0, true)
            .await
            .unwrap();
        generator.send_level(42, 200).await.unwrap();

        let mut datagram = [0_u8; 530];
        let (received, _) = timeout(Duration::from_secs(1), receiver.recv_from(&mut datagram))
            .await
            .expect("Art-Net UDP receive timed out")
            .unwrap();
        assert_eq!(received, 530);

        let mut rule = LevelRule::new("udp-rule", 128, 127, 0).unwrap();
        assert_eq!(
            rule.apply_sample(datagram[18 + 41].into(), 0),
            RuleState::Asserted
        );
        let mut coordinator = OutputCoordinator::new();
        coordinator.register_output(OutputPolicy {
            id: "udp-output".to_owned(),
            enabled: true,
            commissioned: true,
            target_valid: true,
            connected: true,
            signal_loss_policy: SignalLossPolicy::Off,
            recovery_policy: RecoveryPolicy::ReconcileImmediately,
            minimum_dwell_ms: 0,
        });
        coordinator.set_mode(GlobalMode::Armed);
        coordinator.confirm_observed("udp-output", false).unwrap();

        let CoordinatorAction::CommandReady(intent) = coordinator
            .evaluate("udp-output", AggregateEvaluation::known(rule.state()), 0)
            .unwrap()
        else {
            panic!("expected UDP-triggered command");
        };
        coordinator.mark_command_written(&intent, 0).unwrap();

        let mut fake = FakeGlobalCache::new(FakeGlobalCacheProfile::Ip2Cc);
        assert_eq!(
            fake.handle_command("setstate,1:1,1"),
            vec!["setstate,1:1,1".to_owned()]
        );
        assert_eq!(fake.relay_state(1, 1), Some(true));
    }

    #[test]
    fn midi_mock_flow_acts_gc100_relay_and_ignores_realtime() {
        let message = MidiMockMessage::ControlChange {
            channel_1_based: 2,
            controller: 21,
            value: 64,
        };
        let mut rule = LevelRule::new("midi-rule", 64, 63, 0).unwrap();
        let mut coordinator = OutputCoordinator::new();
        coordinator.register_output(OutputPolicy {
            id: "output-midi".to_owned(),
            enabled: true,
            commissioned: true,
            target_valid: true,
            connected: true,
            signal_loss_policy: SignalLossPolicy::Off,
            recovery_policy: RecoveryPolicy::ReconcileImmediately,
            minimum_dwell_ms: 0,
        });
        coordinator.set_mode(GlobalMode::Armed);
        coordinator.confirm_observed("output-midi", false).unwrap();

        assert_eq!(MidiMockMessage::Clock.trigger_value(), None);
        assert_eq!(
            rule.apply_sample(message.trigger_value().unwrap(), 10),
            RuleState::Asserted
        );
        let action = coordinator
            .evaluate("output-midi", AggregateEvaluation::known(rule.state()), 10)
            .unwrap();
        let CoordinatorAction::CommandReady(intent) = action else {
            panic!("expected MIDI-triggered command");
        };

        coordinator.mark_command_written(&intent, 10).unwrap();
        let mut fake = FakeGlobalCache::new(FakeGlobalCacheProfile::Gc10012);
        assert_eq!(
            fake.handle_command("setstate,3:2,1"),
            vec!["state,3:2,1".to_owned()]
        );
        coordinator.confirm_observed("output-midi", true).unwrap();

        assert_eq!(fake.relay_state(3, 2), Some(true));
        assert_eq!(fake.setstate_count(), 1);
    }
}
