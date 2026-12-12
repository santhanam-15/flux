use std::net::SocketAddr;
use std::time::Duration;
use tokio::net::TcpStream;
use tokio::time::timeout;

#[derive(Clone, serde::Serialize)]
pub struct NetworkStatusPayload {
    pub online: bool,
    pub waiting_count: usize,
}

/// Performs a real TCP connectivity probe to public DNS/HTTPS endpoints.
/// Avoids relying on OS-level "connected" flags which can report false positives.
pub async fn probe_connectivity() -> bool {
    let targets: [SocketAddr; 2] = [
        "1.1.1.1:443".parse().unwrap(),
        "8.8.8.8:443".parse().unwrap(),
    ];

    for addr in targets {
        if let Ok(Ok(_)) = timeout(Duration::from_millis(2500), TcpStream::connect(addr)).await {
            return true;
        }
    }
    false
}

/// Waits until 2 consecutive connectivity probes succeed in a row.
pub async fn wait_until_stable_online() {
    let mut consecutive_ok = 0u8;
    loop {
        if probe_connectivity().await {
            consecutive_ok += 1;
            if consecutive_ok >= 2 {
                return;
            }
            tokio::time::sleep(Duration::from_secs(1)).await;
        } else {
            consecutive_ok = 0;
            tokio::time::sleep(Duration::from_secs(3)).await;
        }
    }
}
