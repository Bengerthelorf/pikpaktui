use anyhow::{Context, Result, anyhow};
use base64::Engine as _;
use hmac::{Hmac, Mac};
use reqwest::blocking::{Body, RequestBuilder, Response};
use serde::Deserialize;
use sha1::Sha1;
use std::fs;
use std::io::{self, Read};
use std::path::Path;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};
use std::time::{SystemTime, UNIX_EPOCH};

use super::{PikPak, sanitize};

#[derive(Clone, Default)]
pub(crate) struct UploadProgress {
    pub name: String,
    pub stage: String,
    pub bytes: u64,
    pub total: u64,
    pub completed: usize,
    pub failed: usize,
}

#[derive(Clone, Default)]
pub(crate) struct UploadControl {
    cancelled: Arc<AtomicBool>,
    progress: Arc<Mutex<UploadProgress>>,
}

impl UploadControl {
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Relaxed)
    }
    pub fn snapshot(&self) -> UploadProgress {
        self.progress
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }
    fn check(&self) -> Result<()> {
        anyhow::ensure!(
            !self.is_cancelled(),
            "Upload cancelled; files already completed remain in the destination"
        );
        Ok(())
    }
    fn update(&self, name: &str, stage: &str, bytes: u64, total: u64) {
        let mut progress = self.progress.lock().unwrap_or_else(|e| e.into_inner());
        progress.name = name.to_owned();
        progress.stage = stage.to_owned();
        progress.bytes = bytes;
        progress.total = total;
    }
    fn record_file(&self, ok: bool) {
        let mut progress = self.progress.lock().unwrap_or_else(|e| e.into_inner());
        if ok {
            progress.completed += 1;
        } else {
            progress.failed += 1;
        }
    }
    fn set_bytes(&self, bytes: u64) {
        self.progress
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .bytes = bytes;
    }
}

fn check_upload(control: Option<&UploadControl>) -> Result<()> {
    if let Some(control) = control {
        control.check()?;
    }
    Ok(())
}
fn report_upload(control: Option<&UploadControl>, name: &str, stage: &str, bytes: u64, total: u64) {
    if let Some(control) = control {
        control.update(name, stage, bytes, total);
    }
}

impl PikPak {
    pub fn upload_file(
        &self,
        parent_id: Option<&str>,
        local_path: &Path,
    ) -> Result<(String, bool)> {
        self.upload_file_controlled(parent_id, local_path, None)
    }

    pub(crate) fn upload_file_controlled(
        &self,
        parent_id: Option<&str>,
        local_path: &Path,
        control: Option<&UploadControl>,
    ) -> Result<(String, bool)> {
        check_upload(control)?;
        let file_name = local_path
            .file_name()
            .ok_or_else(|| anyhow!("invalid file path"))?
            .to_string_lossy()
            .to_string();

        let meta = fs::symlink_metadata(local_path)
            .with_context(|| format!("cannot stat '{}'", local_path.display()))?;
        if meta.file_type().is_symlink() {
            return Err(anyhow!(
                "refusing to upload symbolic link file '{}'",
                local_path.display()
            ));
        }
        if !meta.is_file() {
            return Err(anyhow!("not a regular file: '{}'", local_path.display()));
        }
        let file_size = meta.len();

        report_upload(control, &file_name, "Hashing", 0, file_size);
        let hash = match control {
            Some(control) => pikpak_hash_controlled(local_path, Some(control))?,
            None => pikpak_hash(local_path)?,
        };
        check_upload(control)?;
        report_upload(control, &file_name, "Preparing upload", 0, file_size);

        let url = self.drive_url("drive/v1/files");
        let mut payload = serde_json::json!({
            "kind": "drive#file",
            "name": file_name,
            "size": file_size.to_string(),
            "hash": hash,
            "upload_type": "UPLOAD_TYPE_RESUMABLE",
            "objProvider": { "provider": "UPLOAD_TYPE_UNKNOWN" },
        });
        if let Some(pid) = parent_id {
            payload["parent_id"] = serde_json::json!(pid);
        }

        let token = self.access_token()?;
        let rb = self.http.post(&url).bearer_auth(&token).json(&payload);
        let response = self.send_authed("upload init", rb)?;
        let init: UploadInitResponse = response.json().context("invalid upload init json")?;

        // Instant completion (hash dedup): the server already had this content,
        // so there's nothing to upload.
        if init.file.phase.as_deref() == Some("PHASE_TYPE_COMPLETE") {
            report_upload(control, &file_name, "Instant upload", 0, file_size);
            self.clear_ls_cache();
            return Ok((file_name, true));
        }

        let resumable = init
            .resumable
            .ok_or_else(|| anyhow!("no resumable context in upload init response"))?;

        let params = resumable.params;
        let endpoint = params
            .endpoint
            .filter(|s| !s.is_empty())
            .ok_or_else(|| anyhow!("upload init response missing OSS endpoint"))?;
        let key = params
            .key
            .filter(|s| !s.is_empty())
            .ok_or_else(|| anyhow!("upload init response missing OSS key"))?;
        let oss_args = OssArgs {
            object_url: format!("https://{}/{key}", endpoint.trim_end_matches('/')),
            key,
            access_key_id: params.access_key_id.unwrap_or_default(),
            access_key_secret: params.access_key_secret.unwrap_or_default(),
            security_token: params.security_token.unwrap_or_default(),
            bucket: params
                .bucket
                .filter(|s| !s.is_empty())
                .ok_or_else(|| anyhow!("upload init response missing OSS bucket"))?,
        };

        let upload_id = self.oss_initiate_multipart(&oss_args)?;
        let etags =
            self.oss_upload_chunks(&oss_args, &upload_id, local_path, file_size, control)?;
        check_upload(control)?;
        report_upload(
            control,
            &file_name,
            "Finalizing on server",
            file_size,
            file_size,
        );
        self.oss_complete_multipart(&oss_args, &upload_id, &etags)?;

        self.clear_ls_cache();
        let file_id = init.file.id.as_deref().filter(|id| !id.is_empty())
            .ok_or_else(|| anyhow!("upload transferred but response omitted file ID; finalization cannot be confirmed"))?;
        self.wait_uploaded_file(file_id)?;
        Ok((file_name, false))
    }

    pub(crate) fn upload_path_controlled(
        &self,
        parent_id: &str,
        path: &Path,
        control: &UploadControl,
    ) -> Result<String> {
        control.check()?;
        control.update(&path.display().to_string(), "Inspecting path", 0, 0);
        let meta = fs::symlink_metadata(path)
            .with_context(|| format!("cannot stat '{}'", path.display()))?;
        if meta.is_dir() {
            let (ok, failed) = self.upload_dir_controlled(parent_id, path, Some(control))?;
            Ok(format!(
                "Uploaded folder '{}' ({} ok, {} failed)",
                path.display(),
                ok,
                failed
            ))
        } else {
            let (name, dedup) =
                self.upload_file_controlled(Some(parent_id), path, Some(control))?;
            control.record_file(true);
            Ok(format!(
                "Uploaded '{}'{}",
                name,
                if dedup { " (instant, dedup)" } else { "" }
            ))
        }
    }

    fn upload_dir_controlled(
        &self,
        parent_id: &str,
        local_dir: &Path,
        control: Option<&UploadControl>,
    ) -> Result<(usize, usize)> {
        check_upload(control)?;
        let local_meta = fs::symlink_metadata(local_dir)
            .with_context(|| format!("cannot stat '{}'", local_dir.display()))?;
        if local_meta.file_type().is_symlink() {
            return Err(anyhow!(
                "refusing to upload symbolic link directory '{}'",
                local_dir.display()
            ));
        }
        if !local_meta.is_dir() {
            return Err(anyhow!("not a directory: '{}'", local_dir.display()));
        }
        let name = local_dir
            .file_name()
            .ok_or_else(|| anyhow!("directory has no name"))?
            .to_string_lossy();
        let folder = self.mkdir(parent_id, &name)?;
        self.upload_dir_inner(&folder.id, local_dir, control)
    }

    fn upload_dir_inner(
        &self,
        parent_id: &str,
        local_dir: &Path,
        control: Option<&UploadControl>,
    ) -> Result<(usize, usize)> {
        let mut ok = 0usize;
        let mut failed = 0usize;
        let entries = std::fs::read_dir(local_dir)
            .with_context(|| format!("cannot read dir: {}", local_dir.display()))?;
        for entry in entries {
            check_upload(control)?;
            let entry = match entry {
                Ok(entry) => entry,
                Err(e) => {
                    if control.is_none() {
                        eprintln!("  [error] cannot read directory entry: {e}");
                    }
                    if let Some(control) = control {
                        control.record_file(false);
                    }
                    failed += 1;
                    continue;
                }
            };
            let path = entry.path();
            let file_type = match entry.file_type() {
                Ok(file_type) => file_type,
                Err(e) => {
                    if control.is_none() {
                        eprintln!("  [error] cannot inspect '{}': {e}", path.display());
                    }
                    if let Some(control) = control {
                        control.record_file(false);
                    }
                    failed += 1;
                    continue;
                }
            };
            if file_type.is_symlink() {
                if control.is_none() {
                    eprintln!("  [skip] symbolic link '{}'", path.display());
                }
                if let Some(control) = control {
                    control.record_file(false);
                }
                failed += 1;
            } else if file_type.is_dir() {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                match self.mkdir(parent_id, &name) {
                    Ok(sub) => {
                        let (sub_ok, sub_fail) = self.upload_dir_inner(&sub.id, &path, control)?;
                        ok += sub_ok;
                        failed += sub_fail;
                    }
                    Err(e) => {
                        // The whole subtree is skipped, so count its files —
                        // "1 failed" for a folder of 200 would misreport badly.
                        if control.is_none() {
                            eprintln!("  [error] mkdir '{}': {:#}", name, e);
                        }
                        let skipped = Self::count_files_in(&path).max(1);
                        if let Some(control) = control {
                            let mut progress =
                                control.progress.lock().unwrap_or_else(|e| e.into_inner());
                            progress.failed += skipped;
                        }
                        failed += skipped;
                    }
                }
            } else if file_type.is_file() {
                match self.upload_file_controlled(Some(parent_id), &path, control) {
                    Ok(_) => {
                        ok += 1;
                        if let Some(control) = control {
                            control.record_file(true);
                        }
                    }
                    Err(e) => {
                        check_upload(control)?;
                        if control.is_none() {
                            eprintln!("  [error] '{}': {:#}", path.display(), e);
                        }
                        if let Some(control) = control {
                            control.record_file(false);
                        }
                        failed += 1;
                    }
                }
            }
        }
        Ok((ok, failed))
    }

    fn count_files_in(dir: &Path) -> usize {
        std::fs::read_dir(dir)
            .map(|rd| {
                rd.flatten()
                    .map(|e| match e.file_type() {
                        Ok(file_type) if file_type.is_dir() => Self::count_files_in(&e.path()),
                        Ok(file_type) if file_type.is_file() => 1,
                        _ => 0,
                    })
                    .sum()
            })
            .unwrap_or(0)
    }

    fn oss_initiate_multipart(&self, oss: &OssArgs) -> Result<String> {
        let date = httpdate_now();
        let auth = oss_hmac_auth(
            "POST",
            &date,
            &oss.security_token,
            &oss.access_key_id,
            &oss.access_key_secret,
            &format!("/{}/{}", oss.bucket, oss.key),
            "application/octet-stream",
            "?uploads",
        );

        let url = format!("{}?uploads", oss.object_url);
        let response = self
            .http
            .post(&url)
            .header("Authorization", auth)
            .header("Date", &date)
            .header("Content-Type", "application/octet-stream")
            .header("x-oss-security-token", &oss.security_token)
            .send()
            .context("OSS initiate multipart failed")?;

        let status = response.status();
        let body = response.text().unwrap_or_default();
        if !status.is_success() {
            return Err(anyhow!(
                "OSS initiate multipart failed ({}): {}",
                status,
                sanitize(&body)
            ));
        }

        extract_xml_tag(&body, "UploadId")
            .ok_or_else(|| anyhow!("no UploadId in initiate multipart response"))
    }

    fn oss_upload_chunks(
        &self,
        oss: &OssArgs,
        upload_id: &str,
        local_path: &Path,
        file_size: u64,
        control: Option<&UploadControl>,
    ) -> Result<Vec<String>> {
        const CHUNK_SIZE: u64 = 10 * 1024 * 1024;

        let mut file = fs::File::open(local_path)
            .with_context(|| format!("cannot open '{}'", local_path.display()))?;

        let num_parts = if file_size == 0 {
            1
        } else {
            file_size.div_ceil(CHUNK_SIZE)
        };

        let mut etags = Vec::new();

        let name = local_path.file_name().unwrap_or_default().to_string_lossy();
        report_upload(control, &name, "Uploading", 0, file_size);
        for part_num in 1..=num_parts {
            check_upload(control)?;
            let part_start = (part_num - 1) * CHUNK_SIZE;
            let remaining = (file_size - part_start).min(CHUNK_SIZE);

            let mut buf = vec![0u8; remaining as usize];
            file.read_exact(&mut buf)?;

            let date = httpdate_now();
            let auth = oss_hmac_auth(
                "PUT",
                &date,
                &oss.security_token,
                &oss.access_key_id,
                &oss.access_key_secret,
                &format!("/{}/{}", oss.bucket, oss.key),
                "application/octet-stream",
                &format!("?partNumber={}&uploadId={}", part_num, upload_id),
            );

            let url = format!(
                "{}?partNumber={part_num}&uploadId={upload_id}",
                oss.object_url
            );
            let request = || {
                self.http
                    .put(&url)
                    .header("Authorization", &auth)
                    .header("Date", &date)
                    .header("Content-Type", "application/octet-stream")
                    .header("x-oss-security-token", &oss.security_token)
            };
            let response = send_upload_part(request, buf, part_start, control)
                .with_context(|| format!("OSS upload part {} failed", part_num))?;

            let status = response.status();
            if !status.is_success() {
                let body = response.text().unwrap_or_default();
                return Err(anyhow!(
                    "OSS upload part {} failed ({}): {}",
                    part_num,
                    status,
                    sanitize(&body)
                ));
            }

            // Fail at the part that lost its ETag: an empty one silently
            // recorded here only surfaces later as a confusing
            // CompleteMultipartUpload error (or a corrupt accepted object).
            let etag = response
                .headers()
                .get("ETag")
                .and_then(|v| v.to_str().ok())
                .filter(|t| !t.is_empty())
                .ok_or_else(|| anyhow!("OSS upload part {} returned no ETag", part_num))?
                .to_string();

            etags.push(etag);
        }

        Ok(etags)
    }

    fn oss_complete_multipart(
        &self,
        oss: &OssArgs,
        upload_id: &str,
        etags: &[String],
    ) -> Result<()> {
        let mut xml = String::from("<CompleteMultipartUpload>");
        for (i, etag) in etags.iter().enumerate() {
            xml.push_str(&format!(
                "<Part><PartNumber>{}</PartNumber><ETag>{}</ETag></Part>",
                i + 1,
                etag
            ));
        }
        xml.push_str("</CompleteMultipartUpload>");

        let date = httpdate_now();
        let auth = oss_hmac_auth(
            "POST",
            &date,
            &oss.security_token,
            &oss.access_key_id,
            &oss.access_key_secret,
            &format!("/{}/{}", oss.bucket, oss.key),
            "application/octet-stream",
            &format!("?uploadId={}", upload_id),
        );

        let url = format!("{}?uploadId={upload_id}", oss.object_url);
        let response = self
            .http
            .post(&url)
            .header("Authorization", auth)
            .header("Date", &date)
            .header("Content-Type", "application/octet-stream")
            .header("x-oss-security-token", &oss.security_token)
            .body(xml)
            .send()
            .context("OSS complete multipart failed")?;

        let status = response.status();
        if !status.is_success() {
            let body = response.text().unwrap_or_default();
            return Err(anyhow!(
                "OSS complete multipart failed ({}): {}",
                status,
                sanitize(&body)
            ));
        }
        Ok(())
    }
}

// reqwest pulls from this reader as it sends the PUT. The immutable part buffer
// can be replayed without reopening a file that may have changed between attempts.
struct UploadPartReader {
    data: Arc<Vec<u8>>,
    position: usize,
    part_start: u64,
    control: UploadControl,
}

impl Read for UploadPartReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.control.is_cancelled() {
            return Err(io::Error::other("Upload cancelled"));
        }
        let count = (&self.data[self.position..]).read(buf)?;
        self.position += count;
        self.control
            .set_bytes(self.part_start + self.position as u64);
        Ok(count)
    }
}

fn send_upload_part(
    request: impl Fn() -> RequestBuilder,
    data: Vec<u8>,
    part_start: u64,
    control: Option<&UploadControl>,
) -> Result<Response> {
    let Some(control) = control else {
        return Ok(request().body(data).send()?);
    };
    let len = data.len() as u64;
    let data = Arc::new(data);
    let mut retried = false;
    loop {
        control.check()?;
        control.set_bytes(part_start);
        let reader = UploadPartReader {
            data: data.clone(),
            position: 0,
            part_start,
            control: control.clone(),
        };
        let result = request().body(Body::sized(reader, len)).send();
        control.check()?;
        // Only the PUT of the same upload ID and part number is replayed.
        let transient = match &result {
            Ok(response) => matches!(response.status().as_u16(), 408 | 502..=504),
            Err(error) => error.is_request() || error.is_body() || error.is_timeout(),
        };
        if retried || !transient {
            return Ok(result?);
        }
        retried = true;
    }
}

/// GCID from the official web WASM: SHA1 of concatenated binary block digests.
fn gcid_block_size(size: u64) -> usize {
    if size <= 128 * 1024 * 1024 {
        256 * 1024
    } else if size <= 256 * 1024 * 1024 {
        512 * 1024
    } else if size <= 512 * 1024 * 1024 {
        1024 * 1024
    } else {
        2 * 1024 * 1024
    }
}

pub fn pikpak_hash(path: &Path) -> Result<String> {
    pikpak_hash_controlled(path, None)
}

fn pikpak_hash_controlled(path: &Path, control: Option<&UploadControl>) -> Result<String> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    hash_with_progress(path, |done, size| {
        check_upload(control)?;
        report_upload(control, &name, "Hashing", done, size);
        Ok(())
    })
}

pub(super) fn hash_with_progress(
    path: &Path,
    mut progress: impl FnMut(u64, u64) -> Result<()>,
) -> Result<String> {
    use sha1::Digest;
    let size = fs::metadata(path)
        .with_context(|| format!("cannot stat '{}'", path.display()))?
        .len();
    let mut file =
        fs::File::open(path).with_context(|| format!("cannot open '{}'", path.display()))?;
    let mut final_hasher = Sha1::new();
    let mut buf = vec![0; gcid_block_size(size)];
    let mut remaining = size;
    progress(0, size)?;
    while remaining > 0 {
        let len = (remaining.min(buf.len() as u64)) as usize;
        file.read_exact(&mut buf[..len])?;
        final_hasher.update(Sha1::digest(&buf[..len]));
        remaining -= len as u64;
        progress(size - remaining, size)?;
    }
    Ok(format!("{:X}", final_hasher.finalize()))
}

#[allow(clippy::too_many_arguments)]
fn oss_hmac_auth(
    method: &str,
    date: &str,
    security_token: &str,
    access_key_id: &str,
    access_key_secret: &str,
    canonicalized_resource: &str,
    content_type: &str,
    query_string: &str,
) -> String {
    type HmacSha1 = Hmac<Sha1>;

    let canonicalized_headers = format!("x-oss-security-token:{}", security_token);
    let resource = format!("{}{}", canonicalized_resource, query_string);

    let string_to_sign = format!(
        "{}\n\n{}\n{}\n{}\n{}",
        method, content_type, date, canonicalized_headers, resource
    );

    let mut mac = HmacSha1::new_from_slice(access_key_secret.as_bytes()).expect("HMAC key length");
    mac.update(string_to_sign.as_bytes());
    let result = mac.finalize();
    let signature = base64::engine::general_purpose::STANDARD.encode(result.into_bytes());

    format!("OSS {}:{}", access_key_id, signature)
}

fn httpdate_now() -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let secs = now.as_secs();

    let days = secs / 86400;
    let time_of_day = secs % 86400;
    let hours = time_of_day / 3600;
    let minutes = (time_of_day % 3600) / 60;
    let seconds = time_of_day % 60;

    let (year, month, day) = days_to_ymd(days);

    let wday = ((days + 4) % 7) as usize;
    let wday_names = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
    let month_names = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];

    format!(
        "{}, {:02} {} {:04} {:02}:{:02}:{:02} GMT",
        wday_names[wday],
        day,
        month_names[(month - 1) as usize],
        year,
        hours,
        minutes,
        seconds
    )
}

fn days_to_ymd(days: u64) -> (u64, u64, u64) {
    let mut y = 1970;
    let mut remaining = days;

    loop {
        let days_in_year = if is_leap(y) { 366 } else { 365 };
        if remaining < days_in_year {
            break;
        }
        remaining -= days_in_year;
        y += 1;
    }

    let month_days = if is_leap(y) {
        [31, 29, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31]
    } else {
        [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31]
    };

    let mut m = 0;
    for (i, &md) in month_days.iter().enumerate() {
        if remaining < md {
            m = i;
            break;
        }
        remaining -= md;
    }

    (y, (m + 1) as u64, remaining + 1)
}

fn is_leap(y: u64) -> bool {
    (y.is_multiple_of(4) && !y.is_multiple_of(100)) || y.is_multiple_of(400)
}

fn extract_xml_tag(xml: &str, tag: &str) -> Option<String> {
    let open = format!("<{}>", tag);
    let close = format!("</{}>", tag);
    let start = xml.find(&open)? + open.len();
    let end = xml[start..].find(&close)? + start;
    Some(xml[start..end].to_string())
}

pub(super) struct OssArgs {
    pub(super) object_url: String,
    pub(super) access_key_id: String,
    pub(super) access_key_secret: String,
    pub(super) security_token: String,
    pub(super) bucket: String,
    pub(super) key: String,
}

#[derive(Debug, Deserialize)]
pub(super) struct UploadInitResponse {
    pub(super) file: UploadFileInfo,
    #[serde(default)]
    pub(super) resumable: Option<ResumableContext>,
}

#[derive(Debug, Deserialize)]
pub(super) struct UploadFileInfo {
    #[serde(default)]
    pub(super) id: Option<String>,
    #[serde(default)]
    pub(super) phase: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(super) struct ResumableContext {
    #[serde(default)]
    pub(super) params: ResumableParams,
}

#[derive(Debug, Default, Deserialize)]
pub(super) struct ResumableParams {
    #[serde(default)]
    pub(super) endpoint: Option<String>,
    #[serde(default)]
    pub(super) access_key_id: Option<String>,
    #[serde(default)]
    pub(super) access_key_secret: Option<String>,
    #[serde(default)]
    pub(super) security_token: Option<String>,
    #[serde(default)]
    pub(super) bucket: Option<String>,
    #[serde(default)]
    pub(super) key: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pikpak::SessionToken;
    use std::io::Write as _;
    use std::net::TcpListener;
    use std::sync::Mutex;

    fn temp_dir(label: &str) -> std::path::PathBuf {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "pikpaktui-upload-{label}-{}-{unique}",
            std::process::id()
        ));
        fs::create_dir_all(&path).unwrap();
        path
    }

    #[test]
    fn hashing_reports_progress_and_acknowledges_cancellation_between_blocks() {
        use std::sync::Arc;
        let root = temp_dir("cancel-hash");
        let path = root.join("large.bin");
        fs::File::create(&path)
            .unwrap()
            .set_len(64 * 1024 * 1024)
            .unwrap();
        let control = Arc::new(UploadControl::default());
        let worker_control = Arc::clone(&control);
        let worker_path = path.clone();
        let worker =
            std::thread::spawn(move || pikpak_hash_controlled(&worker_path, Some(&worker_control)));
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        while control.snapshot().bytes == 0 && std::time::Instant::now() < deadline {
            std::thread::yield_now();
        }
        let progress = control.snapshot();
        assert_eq!(progress.stage, "Hashing");
        assert_eq!(progress.total, 64 * 1024 * 1024);
        assert!(progress.bytes > 0);
        control.cancel();
        let error = worker.join().unwrap().unwrap_err();
        assert!(error.to_string().contains("cancelled"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn controlled_upload_reports_confirmed_dedup_completion() {
        let root = temp_dir("controlled-dedup");
        let path = root.join("file.txt");
        let content = b"upload fixture";
        fs::write(&path, content).unwrap();
        let (base, server) = start_upload_captcha_server(true);
        let client = upload_test_client(base, &root.join("session.json"));
        let control = UploadControl::default();
        let message = client
            .upload_path_controlled("parent", &path, &control)
            .unwrap();
        assert!(message.contains("instant, dedup"));
        let progress = control.snapshot();
        assert_eq!(progress.stage, "Instant upload");
        assert_eq!((progress.bytes, progress.total), (0, content.len() as u64));
        assert_eq!((progress.completed, progress.failed), (1, 0));
        server.join().unwrap();
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn part_reader_counts_only_the_bytes_supplied_before_cancellation() {
        let control = UploadControl::default();
        control.update("test", "Uploading", 12, 22);
        let mut reader = UploadPartReader {
            data: Arc::new(vec![1; 10]),
            position: 0,
            part_start: 12,
            control: control.clone(),
        };
        let mut buf = [0; 3];
        for offset in [15, 18] {
            reader.read_exact(&mut buf).unwrap();
            assert_eq!(control.snapshot().bytes, offset);
        }
        control.cancel();
        assert!(reader.read(&mut buf).is_err());
        assert_eq!(control.snapshot().bytes, 18);
    }

    #[test]
    fn empty_part_sends_zero_bytes_and_preserves_a_permanent_rejection() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/empty", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            drop(listener);
            let request = crate::pikpak::read_test_http_request(&mut socket).unwrap();
            assert!(request.starts_with("PUT /empty "));
            assert!(request.ends_with("\r\n\r\n"));
            write_response(&mut socket, 403, "Forbidden", b"");
        });
        let http = reqwest::blocking::Client::builder()
            .no_proxy()
            .build()
            .unwrap();
        let control = UploadControl::default();
        control.update("empty", "Uploading", 0, 0);
        let response = send_upload_part(|| http.put(&url), Vec::new(), 0, Some(&control)).unwrap();
        assert_eq!(response.status(), 403);
        let progress = control.snapshot();
        assert_eq!(
            (progress.bytes, progress.total, progress.completed),
            (0, 0, 0)
        );
        server.join().unwrap();
    }

    #[test]
    fn put_streams_progress_before_ack_and_replays_only_the_failed_part() {
        use std::io::{BufRead, BufReader};
        use std::time::Duration;

        const LEN: usize = 10 * 1024 * 1024;
        let total = 2 * LEN as u64;
        let root = temp_dir("multipart-progress");
        let path = root.join("file.bin");
        fs::write(
            &path,
            (0..total).map(|i| (i % 251) as u8).collect::<Vec<_>>(),
        )
        .unwrap();
        let control = UploadControl::default();
        let observer = control.clone();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let oss = OssArgs {
            object_url: format!("http://{}/key", listener.local_addr().unwrap()),
            key: "key".into(),
            bucket: "bucket".into(),
            access_key_id: "test".into(),
            access_key_secret: "test".into(),
            security_token: "test".into(),
        };
        let server = std::thread::spawn(move || {
            for (part, reject) in [(1, false), (2, true), (2, false)] {
                let part_start = (part - 1) * LEN;
                let part_end = (part * LEN) as u64;
                let (mut socket, _) = listener.accept().unwrap();
                socket
                    .set_read_timeout(Some(Duration::from_secs(10)))
                    .unwrap();
                let mut reader = BufReader::new(&socket);
                let mut headers = String::new();
                while !headers.ends_with("\r\n\r\n") {
                    assert_ne!(reader.read_line(&mut headers).unwrap(), 0);
                }
                assert!(headers.starts_with(&format!("PUT /key?partNumber={part}&uploadId=test ")));
                assert!(
                    headers
                        .to_ascii_lowercase()
                        .contains(&format!("\r\ncontent-length: {LEN}\r\n"))
                );
                let mut saw_partial = false;
                let mut buf = [0; 32 * 1024];
                for start in (0..LEN).step_by(buf.len()) {
                    reader.read_exact(&mut buf).unwrap();
                    let progress = observer.snapshot();
                    assert_eq!(progress.stage, "Uploading");
                    assert_eq!(progress.total, total);
                    assert_eq!(progress.completed, 0);
                    assert!(
                        ((part_start + start + buf.len()) as u64..=part_end)
                            .contains(&progress.bytes)
                    );
                    saw_partial |= progress.bytes < part_end;
                    assert!(
                        buf.iter()
                            .enumerate()
                            .all(|(i, &b)| b == ((part_start + start + i) % 251) as u8)
                    );
                }
                assert!(
                    saw_partial,
                    "expected a byte count within part {part} before its response"
                );
                assert_eq!(observer.snapshot().bytes, part_end);
                if reject {
                    write_response(&mut socket, 503, "Service Unavailable", b"");
                } else {
                    write!(socket, "HTTP/1.1 200 OK\r\nETag: part-{part}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
                }
            }
        });
        let mut client = PikPak::with_session_path(root.join("session.json")).unwrap();
        client.http = reqwest::blocking::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(10))
            .build()
            .unwrap();
        let etags = client
            .oss_upload_chunks(&oss, "test", &path, total, Some(&control))
            .unwrap();
        assert_eq!(etags, ["part-1", "part-2"]);
        fs::remove_dir_all(root).unwrap();
        server.join().unwrap();
    }

    fn upload_test_client(base_url: String, session_path: &Path) -> PikPak {
        let mut client = PikPak::with_session_path(session_path.to_path_buf()).unwrap();
        client.drive_base_url = base_url.clone();
        client.auth_base_url = base_url;
        client.session_path = session_path.to_path_buf();
        client.device_id = "test-device".into();
        client.user_id = "test-user".into();
        client.captcha_token = Mutex::new("stale-captcha".into());
        let captcha_expires_at_unix = crate::pikpak::now_unix() + 300;
        client.captcha_expires_at_unix = Mutex::new(captcha_expires_at_unix);
        client
            .save_session(&SessionToken {
                access_token: "test-access".into(),
                refresh_token: "test-refresh".into(),
                expires_at_unix: crate::pikpak::now_unix() + 3600,
                device_id: "test-device".into(),
                user_id: "test-user".into(),
                captcha_token: "stale-captcha".into(),
                captcha_expires_at_unix,
            })
            .unwrap();
        client
    }

    fn write_response(stream: &mut std::net::TcpStream, code: u16, reason: &str, body: &[u8]) {
        let header = format!(
            "HTTP/1.1 {code} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        );
        stream.write_all(header.as_bytes()).unwrap();
        stream.write_all(body).unwrap();
    }

    fn start_upload_captcha_server(
        refresh_succeeds: bool,
    ) -> (String, std::thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let base_url = format!("http://{}", listener.local_addr().unwrap());

        let handle = std::thread::spawn(move || {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
            let mut request_index = 0usize;
            while std::time::Instant::now() < deadline {
                let mut stream = match crate::pikpak::accept_test_connection(&listener) {
                    Ok(stream) => stream,
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(std::time::Duration::from_millis(5));
                        continue;
                    }
                    Err(e) => panic!("accept failed: {e}"),
                };
                let request =
                    crate::pikpak::read_test_http_request(&mut stream).unwrap_or_default();
                request_index += 1;

                match request_index {
                    1 => {
                        assert!(request.starts_with("POST /drive/v1/files "));
                        write_response(
                            &mut stream,
                            400,
                            "Bad Request",
                            br#"{"error_code":9,"error":"riskLimited"}"#,
                        );
                    }
                    2 => {
                        assert!(request.starts_with("POST /v1/shield/captcha/init?"));
                        assert!(
                            request.contains(r#""action":"POST:/drive/v1/files""#),
                            "wrong captcha action: {request}"
                        );
                        if refresh_succeeds {
                            write_response(
                                &mut stream,
                                200,
                                "OK",
                                br#"{"captcha_token":"fresh-captcha","expires_in":300}"#,
                            );
                        } else {
                            write_response(
                                &mut stream,
                                500,
                                "Internal Server Error",
                                br#"{"error":"refresh failed"}"#,
                            );
                            break;
                        }
                    }
                    3 => {
                        assert!(request.starts_with("POST /drive/v1/files "));
                        assert!(
                            request
                                .to_ascii_lowercase()
                                .contains("x-captcha-token: fresh-captcha"),
                            "retry did not use refreshed captcha: {request}"
                        );
                        write_response(
                            &mut stream,
                            200,
                            "OK",
                            br#"{"file":{"phase":"PHASE_TYPE_COMPLETE"}}"#,
                        );
                        break;
                    }
                    _ => panic!("unexpected request: {request}"),
                }
            }
        });

        (base_url, handle)
    }

    #[cfg(unix)]
    #[test]
    fn count_files_does_not_follow_directory_symlinks() {
        use std::os::unix::fs::symlink;

        let root = temp_dir("count-symlink");
        let outside = temp_dir("count-symlink-outside");
        fs::write(root.join("inside.txt"), b"inside").unwrap();
        fs::write(outside.join("outside.txt"), b"outside").unwrap();
        symlink(&outside, root.join("escape")).unwrap();

        assert_eq!(PikPak::count_files_in(&root), 1);

        fs::remove_dir_all(root).unwrap();
        fs::remove_dir_all(outside).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn directory_upload_rejects_symlink_root_before_remote_request() {
        use std::os::unix::fs::symlink;

        let root = temp_dir("root-symlink");
        let target = root.join("target");
        fs::create_dir(&target).unwrap();
        let link = root.join("link");
        symlink(&target, &link).unwrap();

        let client = PikPak::with_session_path(root.join("missing-session.json")).unwrap();
        let err = client
            .upload_dir_controlled("parent", &link, None)
            .unwrap_err();

        assert!(
            err.to_string().contains("symbolic link"),
            "unexpected error: {err:#}"
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn file_upload_rejects_symlink_before_remote_request() {
        use std::os::unix::fs::symlink;

        let root = temp_dir("file-symlink");
        let target = root.join("target.txt");
        fs::write(&target, b"secret").unwrap();
        let link = root.join("link.txt");
        symlink(&target, &link).unwrap();

        let client = PikPak::with_session_path(root.join("missing-session.json")).unwrap();
        let err = client.upload_file(Some("parent"), &link).unwrap_err();

        assert!(
            err.to_string().contains("symbolic link"),
            "unexpected error: {err:#}"
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn directory_upload_skips_symlink_entry_as_one_failure() {
        use std::os::unix::fs::symlink;

        let root = temp_dir("entry-symlink");
        let outside = temp_dir("entry-symlink-outside");
        fs::write(outside.join("one.txt"), b"one").unwrap();
        fs::write(outside.join("two.txt"), b"two").unwrap();
        symlink(&outside, root.join("escape")).unwrap();

        let client = PikPak::with_session_path(root.join("missing-session.json")).unwrap();
        let result = client.upload_dir_inner("parent", &root, None).unwrap();

        assert_eq!(result, (0, 1));
        fs::remove_dir_all(root).unwrap();
        fs::remove_dir_all(outside).unwrap();
    }

    #[test]
    fn upload_init_refreshes_captcha_code_nine_once_and_retries() {
        let dir = temp_dir("captcha-retry");
        let file = dir.join("file.txt");
        fs::write(&file, b"hello").unwrap();
        let (base_url, handle) = start_upload_captcha_server(true);
        let client = upload_test_client(base_url, &dir.join("session.json"));

        let result = client.upload_file(Some("parent"), &file);

        handle.join().unwrap();
        fs::remove_dir_all(dir).unwrap();
        assert_eq!(result.unwrap(), ("file.txt".into(), true));
    }

    #[test]
    fn upload_init_surfaces_captcha_refresh_failure() {
        let dir = temp_dir("captcha-refresh-failure");
        let file = dir.join("file.txt");
        fs::write(&file, b"hello").unwrap();
        let (base_url, handle) = start_upload_captcha_server(false);
        let client = upload_test_client(base_url, &dir.join("session.json"));

        let result = client.upload_file(Some("parent"), &file);

        handle.join().unwrap();
        fs::remove_dir_all(dir).unwrap();
        let err = result.unwrap_err();
        assert!(
            format!("{err:#}").contains("captcha refresh failed"),
            "unexpected error: {err:#}"
        );
    }
}

#[cfg(test)]
mod gcid_parity_tests {
    use super::*;

    #[test]
    fn gcid_matches_independent_official_wasm_fixtures() {
        let dir = std::env::temp_dir().join(format!(
            "pikpak-gcid-parity-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("fixture.bin");
        // Values obtained from the official GCID WASM, not this implementation.
        for (size, expected) in [
            (0, "DA39A3EE5E6B4B0D3255BFEF95601890AFD80709"),
            (1, "8AACFDE27B33A25EA9797815353FA580F744B3CB"),
            (19, "CF0E686EBD77BC4A32FC73BE5FFD20F9C90CB3BD"),
            (262143, "2C0647A6C3B97A4A97920F5C7921161676FC0A6A"),
            (262144, "96C09F7EDBDED8C0081C3CA005ED0FE2A12074C6"),
            (262145, "BEA4CDB9F63971DD6F4E5359E6C508ED23DD6C53"),
            (1048576, "3B5A30EBED6DD19DB7C53ECFF5653AF945E54046"),
            (3145747, "E4F281E01743ECECF2DE8F2899FB099513A58CC1"),
        ] {
            let data: Vec<u8> = (0..size).map(|i| ((i * 31 + 7) % 256) as u8).collect();
            fs::write(&file, data).unwrap();
            assert_eq!(pikpak_hash(&file).unwrap(), expected, "{size} bytes");
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn gcid_thresholds_include_the_exact_boundary() {
        for (boundary, before, after) in [
            (128u64 << 20, 256 << 10, 512 << 10),
            (256 << 20, 512 << 10, 1 << 20),
            (512 << 20, 1 << 20, 2 << 20),
        ] {
            assert_eq!(gcid_block_size(boundary - 1), before);
            assert_eq!(gcid_block_size(boundary), before);
            assert_eq!(gcid_block_size(boundary + 1), after);
        }
    }
}
