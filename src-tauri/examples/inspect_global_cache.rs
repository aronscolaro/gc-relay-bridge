use std::{env, net::SocketAddr};

use gc_relay_bridge_lib::integrations::global_cache::client::{
    GlobalCacheClient, GlobalCacheTimeouts,
};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let host = env::args()
        .nth(1)
        .ok_or("usage: inspect_global_cache <ip> [port]")?;
    let port = env::args()
        .nth(2)
        .map(|raw| raw.parse::<u16>())
        .transpose()?
        .unwrap_or(4998);
    let endpoint = format!("{host}:{port}").parse::<SocketAddr>()?;

    let mut client = GlobalCacheClient::connect(endpoint, GlobalCacheTimeouts::default()).await?;
    let inspection = client.inspect().await?;

    println!("endpoint={}", client.endpoint());
    println!(
        "version={} module={}",
        inspection.version.version,
        inspection
            .version
            .module
            .map(|module| module.to_string())
            .unwrap_or_else(|| "none".to_owned())
    );
    for device in &inspection.devices {
        println!(
            "device module={} ports={} type={} subtype={}",
            device.module,
            device.ports,
            device.device_type,
            device.subtype.as_deref().unwrap_or("none")
        );
    }
    for (connector, state) in &inspection.relay_states {
        println!(
            "relay module={} port={} state={}",
            connector.module,
            connector.port,
            u8::from(*state)
        );
    }
    for line in client.unattributed_lines() {
        println!("unattributed={line}");
    }

    client.close().await?;
    Ok(())
}
