# User guide

## First use

1. Open the application and confirm **DISARMED**.
2. In **Global Caché**, enter the device name, IPv4 address or hostname, and port 4998.
3. Select **Test connection and capabilities** and review the discovered relays before saving.
4. In **Settings**, select the Art-Net network interface.
5. In **Outputs and rules**, select a validated relay, configure its safety policies, and add rules.
6. Mark the relay commissioned after reviewing it. Observe input values before arming.

Use **Edit** to revise a device or output without changing its ID. Test the device again after a host or port change.

## Rules and modes

- Art-Net rules use the raw Port-Address, a channel from 1 to 512, thresholds, debounce, and source policy.
- MIDI CC uses an input port, channel 1–16, and CC 0–119. MIDI Note rules use note 0–127.
- An output combines its rules using OR and defaults to waiting for its first event.
- **Disarmed** monitors inputs, **Commissioning** allows confirmed manual tests, and **Armed** automates validated and commissioned outputs.
- Switch through Disarmed between Commissioning and Armed.

## Backup and support

In Settings, import and export configuration JSON while Disarmed. Diagnostics can create a support ZIP. Both exports exclude the separate safety state.

Use a qualified installer and low-voltage test loads. Keep mains voltage away from the dry relay contacts.
