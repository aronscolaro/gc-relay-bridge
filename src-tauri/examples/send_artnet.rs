use std::{env, net::SocketAddr, time::Duration};

use gc_relay_bridge_lib::simulators::artnet::ArtNetGenerator;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let target = env::args()
        .nth(1)
        .unwrap_or_else(|| "127.0.0.1:6454".to_owned())
        .parse::<SocketAddr>()?;
    let port_address = env::args()
        .nth(2)
        .unwrap_or_else(|| "1".to_owned())
        .parse::<u16>()?;
    let channel = env::args()
        .nth(3)
        .unwrap_or_else(|| "128".to_owned())
        .parse::<u16>()?;
    let value = env::args()
        .nth(4)
        .unwrap_or_else(|| "204".to_owned())
        .parse::<u8>()?;
    let frames = env::args()
        .nth(5)
        .unwrap_or_else(|| "220".to_owned())
        .parse::<u16>()?;

    let mut generator = ArtNetGenerator::bind(target, port_address, 0, true).await?;
    for _ in 0..frames {
        generator.send_level(channel, value).await?;
        tokio::time::sleep(Duration::from_millis(23)).await;
    }
    Ok(())
}
