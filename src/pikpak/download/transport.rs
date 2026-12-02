//! CDN body transfers share one bounded range planner and ordered disk checkpoint.
//! Dropping the attempt future cancels outstanding HTTP reads, even on a stalled CDN.
use super::{DownloadControl, parse_content_range, plan_parallel_ranges};
use crate::pikpak::{NETWORK_IDLE_TIMEOUT, http_builder};
use anyhow::{Context, Result, anyhow, ensure};
use futures_util::{StreamExt, future, stream};
use reqwest::{Client, Response, StatusCode, header};
use std::{fs, io::Write, path::Path, sync::atomic::Ordering};

pub(super) struct DownloadTransport<'a> {
    http: Client,
    control: &'a DownloadControl,
    total: u64,
}

impl<'a> DownloadTransport<'a> {
    pub(super) fn new(control: &'a DownloadControl, total: u64) -> Result<Self> {
        let http = http_builder().read_timeout(NETWORK_IDLE_TIMEOUT).build()?;
        Ok(Self {
            http,
            control,
            total,
        })
    }

    pub(super) async fn attempt(
        &self,
        url: &str,
        part: &Path,
        existing: u64,
        connections: usize,
        chunk_size: u64,
    ) -> Result<u64> {
        let mut stop = self.control.stop.subscribe();
        let cancelled = async {
            let _ = stop.wait_for(|stopped| *stopped).await;
        };
        let transfer = async {
            let mut committed = existing;
            if connections > 1 {
                let mut file = fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(part)?;
                'batches: while committed < self.total {
                    let ranges =
                        plan_parallel_ranges(committed, self.total, chunk_size, connections);
                    let mut results = stream::iter(ranges)
                        .map(|(start, end)| self.download_bounded_range(url, start, end))
                        .buffered(connections);
                    while let Some(result) = results.next().await {
                        let Some(bytes) = result? else {
                            break 'batches;
                        };
                        self.control.check()?;
                        file.write_all(&bytes).context("download write failed")?;
                        committed += bytes.len() as u64;
                    }
                }
                if committed == self.total {
                    return Ok(committed);
                }
            }
            // Peers in the last batch may have already received later bytes.
            // Their futures and buffers are gone; resume only at the next disk byte.
            self.control.bytes.store(committed, Ordering::Relaxed);
            self.download_sequential_attempt(url, part, committed).await
        };
        match future::select(Box::pin(cancelled), Box::pin(transfer)).await {
            future::Either::Left(_) => Err(anyhow!("Download stopped")),
            future::Either::Right((result, _)) => result,
        }
    }

    async fn download_bounded_range(
        &self,
        url: &str,
        start: u64,
        end: u64,
    ) -> Result<Option<Vec<u8>>> {
        let mut response = self
            .http
            .get(url)
            .header(header::RANGE, format!("bytes={start}-{end}"))
            .send()
            .await
            .context("download range request failed")?;
        match response.status() {
            StatusCode::OK | StatusCode::RANGE_NOT_SATISFIABLE => return Ok(None),
            StatusCode::PARTIAL_CONTENT => {}
            status => return Err(anyhow!("download range failed ({status})")),
        }
        let bounds = response_range(&response)?;
        ensure!(
            bounds == (start, end, self.total),
            "unexpected Content-Range for bytes {start}-{end}/{}",
            self.total
        );
        let expected = (end - start + 1) as usize;
        let mut bytes = Vec::with_capacity(expected);
        while let Some(chunk) = response
            .chunk()
            .await
            .context("download range body failed")?
        {
            self.control.check()?;
            ensure!(
                chunk.len() <= expected - bytes.len(),
                "oversized download range"
            );
            bytes.extend_from_slice(&chunk);
            self.control
                .bytes
                .fetch_add(chunk.len() as u64, Ordering::Relaxed);
        }
        ensure!(
            bytes.len() == expected,
            "incomplete download range {start}-{end}"
        );
        Ok(Some(bytes))
    }

    async fn download_sequential_attempt(
        &self,
        url: &str,
        part: &Path,
        existing: u64,
    ) -> Result<u64> {
        let mut requested_start = existing;
        let mut request = self.http.get(url);
        if existing > 0 {
            request = request.header(header::RANGE, format!("bytes={existing}-"));
        }
        let mut response = request.send().await.context("download request failed")?;
        if existing > 0 && response.status() == StatusCode::RANGE_NOT_SATISFIABLE {
            requested_start = 0;
            response = self
                .http
                .get(url)
                .send()
                .await
                .context("full download request failed")?;
        }
        let (mut written, expected) = match response.status() {
            StatusCode::PARTIAL_CONTENT => {
                let (start, end, total) = response_range(&response)?;
                ensure!(
                    start == requested_start
                        && end == total - 1
                        && (self.total == 0 || total == self.total),
                    "unexpected Content-Range for download at byte {requested_start}"
                );
                (start, Some(total))
            }
            StatusCode::OK => {
                if let Some(len) = response.content_length() {
                    ensure!(
                        self.total == 0 || len == self.total,
                        "unexpected full download length {len}"
                    );
                }
                (
                    0,
                    if self.total > 0 {
                        Some(self.total)
                    } else {
                        response.content_length()
                    },
                )
            }
            status => return Err(anyhow!("download failed ({status})")),
        };
        self.control.check()?;
        let mut file = fs::OpenOptions::new()
            .create(true)
            .write(true)
            .append(written > 0)
            .truncate(written == 0)
            .open(part)?;
        self.control.bytes.store(written, Ordering::Relaxed);
        // A full-length sidecar is promotable on restart. Hold its last byte
        // until EOF proves the body did not continue beyond the expected size.
        let mut last_byte = None;
        while let Some(chunk) = response.chunk().await.context("download read failed")? {
            self.control.check()?;
            let next = written
                .checked_add(chunk.len() as u64)
                .context("download size overflow")?;
            ensure!(
                expected.is_none_or(|limit| next <= limit),
                "oversized download body"
            );
            if !chunk.is_empty() && Some(next) == expected {
                let (last, rest) = chunk.split_last().unwrap();
                file.write_all(rest)?;
                last_byte = Some(*last);
            } else {
                file.write_all(&chunk)?;
            }
            written = next;
            self.control.bytes.store(written, Ordering::Relaxed);
        }
        ensure!(
            expected.is_none_or(|limit| written == limit),
            "incomplete download body"
        );
        self.control.check()?;
        if let Some(byte) = last_byte {
            file.write_all(&[byte])?;
        }
        Ok(written)
    }
}

fn response_range(response: &Response) -> Result<(u64, u64, u64)> {
    let value = response
        .headers()
        .get(header::CONTENT_RANGE)
        .context("missing Content-Range")?
        .to_str()?;
    let (start, end) = parse_content_range(value)?;
    let total = value
        .split_once('/')
        .and_then(|(_, total)| total.parse().ok())
        .context("invalid Content-Range total")?;
    ensure!(end < total, "invalid Content-Range bounds");
    if let Some(len) = response.content_length() {
        ensure!(
            len == end - start + 1,
            "Content-Length and Content-Range disagree"
        );
    }
    Ok((start, end, total))
}
