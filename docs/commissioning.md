# Commissioning guide

## Preparation

- Connect the computer and Global Caché controller to the same trusted LAN.
- On Windows, allow the application through the firewall for private networks only.
- Close iHelp or iTest before the initial GC-100 test.
- Use a meter or a safe low-voltage load. Keep mains voltage away from the dry contacts.

## Global Caché

1. Keep the application Disarmed and test the endpoint.
2. Record the firmware, `getdevices` response, and reported RELAY modules.
3. Confirm the module and port against the device. IP2CC commonly uses `1:1` through `1:3`.
4. Enter Commissioning and use **Test On** and **Test Off** one relay at a time.
5. Verify actual state, reconnection, and the behavior after a reboot.

Run a read-only inspection with the controller's IPv4 address in place of the example:

```sh
cd src-tauri
cargo run --example inspect_global_cache -- 192.0.2.10 4998
```

## Art-Net

1. Select the input interface and use unicast where possible.
2. Verify Port-Address and channels 1 and 512 in the monitor.
3. Cross the 127/128 threshold with the engine Disarmed and check the desired state.
4. Stop the stream and verify stale input handling and the configured loss policy.
5. Arm only after verifying all configured outputs.

## MIDI

1. Connect the port, start Learn, and move one control.
2. Confirm the candidate and verify that the capture event leaves the output idle.
3. Test CC 0/127, Note On, Note Off, and velocity zero.
4. Reconnect the USB device and verify its identification.

Record firmware, timing, and test results.
