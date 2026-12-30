use super::*;
use crate::MegaFile;
use crate::client::tests::file_node_with_contents;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

/// Stripe the encrypted data independently from the implementation under test.
fn stripe(ciphertext: &[u8]) -> [Vec<u8>; 6] {
    let mut parts: [Vec<u8>; 6] = Default::default();
    for line in ciphertext.chunks(80) {
        let mut parity = [0u8; 16];
        for (index, sector) in line.chunks(16).enumerate() {
            parts[index + 1].extend_from_slice(sector);
            for (position, byte) in sector.iter().enumerate() {
                parity[position] ^= byte;
            }
        }
        parts[0].extend_from_slice(&parity[..line.len().min(16)]);
    }
    parts
}

fn data(size: usize) -> Vec<u8> {
    (0..size)
        .map(|i| (i.wrapping_mul(73) % 251) as u8)
        .collect()
}

#[test]
fn reconstructs_every_possible_tail_and_missing_shard() {
    for size in 0..=241 {
        let expected = data(size);
        let parts = stripe(&expected);
        for missing in 0..6 {
            let mut supplied = parts.clone().map(Some);
            supplied[missing] = None;
            assert_eq!(reconstruct(&supplied, size as u64).unwrap(), expected);
        }
    }
}

#[test]
fn rejects_short_shards_and_two_missing_data_shards() {
    let mut parts = stripe(&data(177)).map(Some);
    parts[1].as_mut().unwrap().pop();
    assert!(reconstruct(&parts, 177).is_err());
    parts[1] = None;
    parts[2] = None;
    assert!(reconstruct(&parts, 177).is_err());
}

/// A fake MEGA storage service: metadata plus inclusive encrypted shard ranges.
/// Codes other than 200 simulate inaccessible endpoints or an expired quota.
async fn server(
    ciphertext: &[u8],
    statuses: [u16; 6],
) -> (MegaClient, tokio::task::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let origin = Url::parse(&format!("http://{addr}/")).unwrap();
    let urls: Vec<_> = (0..6).map(|i| format!("http://{addr}/raid/{i}")).collect();
    let metadata = serde_json::json!([{"g": urls, "s": ciphertext.len()}]).to_string();
    let parts = Arc::new(stripe(ciphertext));
    let task = tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let parts = parts.clone();
            let metadata = metadata.clone();
            tokio::spawn(async move {
                let mut request = Vec::new();
                let mut buf = [0; 4096];
                let header_end = loop {
                    let n = socket.read(&mut buf).await.unwrap_or(0);
                    if n == 0 {
                        return;
                    }
                    request.extend_from_slice(&buf[..n]);
                    if let Some(i) = request.windows(4).position(|w| w == b"\r\n\r\n") {
                        break i + 4;
                    }
                };
                let headers = String::from_utf8_lossy(&request[..header_end]);
                let content_length = headers
                    .lines()
                    .find_map(|line| {
                        let (key, value) = line.split_once(':')?;
                        key.eq_ignore_ascii_case("content-length")
                            .then(|| value.trim().parse::<usize>().unwrap())
                    })
                    .unwrap_or(0);
                let line = headers.lines().next().unwrap().to_owned();
                while request.len() < header_end + content_length {
                    let n = socket.read(&mut buf).await.unwrap_or(0);
                    if n == 0 {
                        return;
                    }
                    request.extend_from_slice(&buf[..n]);
                }
                let (status, body) = if line.starts_with("POST /cs") {
                    let body: serde_json::Value =
                        serde_json::from_slice(&request[header_end..header_end + content_length])
                            .unwrap();
                    assert_eq!(body[0]["v"], 2);
                    (200, metadata.as_bytes())
                } else {
                    let path = line.split_whitespace().nth(1).unwrap();
                    let segments: Vec<_> = path.trim_matches('/').split('/').collect();
                    let part: usize = segments[1].parse().unwrap();
                    let (start, end) = segments[2].split_once('-').unwrap();
                    let start: usize = start.parse().unwrap();
                    let end: usize = end.parse().unwrap();
                    let status = statuses[part];
                    (
                        status,
                        if status == 200 {
                            &parts[part][start..=end]
                        } else {
                            &[]
                        },
                    )
                };
                let headers = format!(
                    "HTTP/1.1 {status} Result\r\nContent-Length: {}\r\nConnection: close\r\nx-mega-time-left: 600\r\n\r\n",
                    body.len()
                );
                let _ = socket.write_all(headers.as_bytes()).await;
                let _ = socket.write_all(body).await;
            });
        }
    });
    (
        MegaClient::new(
            reqwest::Client::builder().no_proxy().build().unwrap(),
            origin,
        ),
        task,
    )
}

async fn run_case(statuses: [u16; 6], resume: bool) -> Result<Vec<u8>> {
    let plain = data(2 * WINDOW as usize + 67);
    let mut cipher = Ctr128BE::<Aes128>::new((&[0; 16]).into(), (&[0; 16]).into());
    let mut encrypted = plain.clone();
    cipher.apply_keystream(&mut encrypted);
    let (client, task) = server(&encrypted, statuses).await;
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("concert.flac.partial");
    if resume {
        fs::write(&path, &plain[..2 * 1024 * 1024 + 9])
            .await
            .unwrap();
    }
    let file = MegaFile::new(
        file_node_with_contents("concert", "concert.flac", &plain),
        Default::default(),
    );
    let download = Download::new(&file, temp.path());
    let result = tokio::time::timeout(
        std::time::Duration::from_secs(20),
        client.download_file(&download, &path),
    )
    .await
    .unwrap();
    task.abort();
    assert!(result?);
    let received = fs::read(path).await?;
    assert_eq!(received, plain);
    Ok(received)
}

#[tokio::test]
async fn cloudraid_downloads_and_verifies_across_windows() {
    run_case([200; 6], false).await.unwrap();
}

#[tokio::test]
async fn cloudraid_recovers_a_failed_data_endpoint_and_resumes() {
    run_case([200, 200, 503, 200, 200, 200], true)
        .await
        .unwrap();
}

#[tokio::test]
async fn cloudraid_quota_errors_are_not_treated_as_missing_shards() {
    let error = run_case([200, 200, 509, 200, 200, 200], false)
        .await
        .unwrap_err();
    let quota = error.downcast_ref::<OutOfBandwidthError>().unwrap();
    assert_eq!(quota.retry_after.unwrap().as_secs(), 600);
}

#[tokio::test]
async fn cloudraid_rejects_two_failed_data_endpoints() {
    let error = run_case([200, 503, 503, 200, 200, 200], false)
        .await
        .unwrap_err();
    assert!(error.to_string().contains("more than one"));
}
