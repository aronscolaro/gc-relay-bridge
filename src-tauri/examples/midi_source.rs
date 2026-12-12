#[cfg(unix)]
use std::time::Duration;

#[cfg(unix)]
use midir::{MidiOutput, os::unix::VirtualOutput};

#[cfg(unix)]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let output = MidiOutput::new("NOVA XD MIDI simulator")?;
    let mut connection = output.create_virtual("NOVA XD Test MIDI")?;
    for value in (0_u8..=127).cycle().take(600) {
        connection.send(&[0xb0, 21, value])?;
        std::thread::sleep(Duration::from_millis(350));
    }
    Ok(())
}

#[cfg(not(unix))]
fn main() {
    eprintln!("The virtual MIDI source example is available on macOS/Linux only.");
}
