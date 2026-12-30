//! MEGA v2 CloudRAID transport. Five data sectors and one XOR parity sector
//! form each stripe of 80 encrypted bytes. Only one stripe window is buffered.

use super::{
    MegaClient, RESUME_REWIND, TIME_LEFT_HEADER, TransferEnd, is_out_of_bandwidth_status,
    pause_loop, seconds_left,
};
use crate::worker::{Download, OutOfBandwidthError};
use aes::Aes128;
use anyhow::{Context, Result, bail};
use cipher::{KeyIvInit, StreamCipher, StreamCipherSeek};
use ctr::Ctr128BE;
use futures::{StreamExt, future::join_all};
use std::path::Path;
use tokio::fs::{self, OpenOptions};
use tokio::io::{AsyncSeekExt, AsyncWriteExt};
use tokio::select;
use url::Url;

const SECTOR: u64 = 16;
const STRIPE: u64 = 5 * SECTOR;
const WINDOW: u64 = STRIPE * 16_384;

/// Bytes held by a shard for the given logical file prefix; parity has the
/// same length as the first data shard, including a partial last sector.
fn shard_size(size: u64, part: usize) -> u64 {
    let index = part.saturating_sub(1) as u64;
    size / STRIPE * SECTOR + (size % STRIPE).saturating_sub(index * SECTOR).min(SECTOR)
}

async fn shard(
    client: &MegaClient,
    download: &Download,
    source: &str,
    start: u64,
    end: u64,
) -> Result<Vec<u8>> {
    if start == end {
        return Ok(Vec::new());
    }
    let mut url = Url::parse(source).context("invalid MEGA CloudRAID URL")?;
    // MEGA's storage endpoints accept an inclusive byte range in the URL.
    url.path_segments_mut()
        .map_err(|_| anyhow::anyhow!("invalid MEGA CloudRAID endpoint"))?
        .pop_if_empty()
        .push(&format!("{start}-{}", end - 1));
    download.record_request();
    let response = client.http.get(url).send().await?;
    if is_out_of_bandwidth_status(response.status()) {
        let retry_after = response
            .headers()
            .get(TIME_LEFT_HEADER)
            .and_then(|value| value.to_str().ok()?.trim().parse().ok())
            .and_then(seconds_left);
        return Err(OutOfBandwidthError { retry_after }.into());
    }
    let mut stream = response.error_for_status()?.bytes_stream();
    let expected = (end - start) as usize;
    let mut bytes = Vec::with_capacity(expected);
    while let Some(chunk) = stream.next().await {
        let chunk = chunk?;
        if chunk.len() > expected - bytes.len() {
            bail!("MEGA CloudRAID shard exceeded requested size");
        }
        bytes.extend_from_slice(&chunk);
    }
    if bytes.len() != expected {
        bail!("MEGA CloudRAID shard was truncated");
    }
    Ok(bytes)
}

/// Fetch data sectors concurrently. Ask for parity only when exactly one data
/// shard failed; quota errors always go back to the normal session policy.
async fn window(
    client: &MegaClient,
    download: &Download,
    urls: &[String; 6],
    start: u64,
    end: u64,
) -> Result<Vec<u8>> {
    let results = join_all((1..6).map(|part| {
        shard(
            client,
            download,
            &urls[part],
            shard_size(start, part),
            shard_size(end, part),
        )
    }))
    .await;
    let mut parts: [Option<Vec<u8>>; 6] = Default::default();
    let mut missing = 0;
    for (index, result) in results.into_iter().enumerate() {
        match result {
            Ok(data) => parts[index + 1] = Some(data),
            Err(error) => {
                if error.downcast_ref::<OutOfBandwidthError>().is_some() {
                    return Err(error);
                }
                missing += 1;
            }
        }
    }
    if missing > 1 {
        bail!("MEGA CloudRAID has more than one unavailable data shard");
    }
    if missing == 1 {
        parts[0] = Some(
            shard(
                client,
                download,
                &urls[0],
                shard_size(start, 0),
                shard_size(end, 0),
            )
            .await?,
        );
    }
    reconstruct(&parts, end - start)
}

/// Reassemble an aligned range, padding only absent bytes of the final stripe.
fn reconstruct(parts: &[Option<Vec<u8>>; 6], count: u64) -> Result<Vec<u8>> {
    let mut output = Vec::with_capacity(count as usize);
    for (index, part) in parts.iter().enumerate() {
        if let Some(bytes) = part
            && bytes.len() as u64 != shard_size(count, index)
        {
            bail!("MEGA CloudRAID shard length mismatch");
        }
    }
    let missing = parts[1..].iter().filter(|part| part.is_none()).count();
    if missing > 1 || (missing == 1 && parts[0].is_none()) {
        bail!("MEGA CloudRAID cannot reconstruct this range");
    }
    for position in 0..count {
        let part = ((position % STRIPE) / SECTOR + 1) as usize;
        let offset = (position / STRIPE * SECTOR + position % SECTOR) as usize;
        let byte = match &parts[part] {
            Some(bytes) => bytes[offset],
            None => parts
                .iter()
                .filter_map(|bytes| bytes.as_ref()?.get(offset))
                .fold(0, |a, b| a ^ b),
        };
        output.push(byte);
    }
    Ok(output)
}

pub(super) async fn transfer(
    client: &MegaClient,
    download: &Download,
    path: &Path,
    urls: &[String; 6],
    size: u64,
) -> Result<TransferEnd> {
    let local_len = match fs::metadata(path).await {
        Ok(metadata) => metadata.len(),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => 0,
        Err(error) => return Err(error.into()),
    };
    if local_len == size && path.exists() {
        download.set_downloaded(size);
        return Ok(TransferEnd::Finished { resumed: true });
    }
    let start = if local_len < size {
        local_len.saturating_sub(RESUME_REWIND) / STRIPE * STRIPE
    } else {
        0
    };
    let mut file = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(path)
        .await?;
    file.set_len(start).await?;
    file.seek(std::io::SeekFrom::Start(start)).await?;
    download.start(start).await;
    let mut iv = [0; 16];
    if let Some(nonce) = download.node.aes_iv {
        iv[..8].copy_from_slice(&nonce);
    }
    let mut cipher = Ctr128BE::<Aes128>::new((&download.node.aes_key).into(), (&iv).into());
    cipher.seek(start);
    let mut position = start;
    let mut pause = download.pause_receiver();
    while position < size {
        let end = position.saturating_add(WINDOW).min(size);
        let mut data = select! {
            biased;
            _ = pause_loop(&mut pause) => {
                download.mark_paused_if_requested();
                return Ok(TransferEnd::Paused);
            }
            result = window(client, download, urls, position, end) => result?,
        };
        cipher.apply_keystream(&mut data);
        file.write_all(&data).await?;
        position = end;
        download.set_downloaded(position);
    }
    file.flush().await?;
    Ok(TransferEnd::Finished { resumed: start > 0 })
}

#[cfg(test)]
mod tests;
