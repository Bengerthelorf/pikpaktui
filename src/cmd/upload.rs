use anyhow::{Context, Result, anyhow, ensure};
use std::path::Path;

use super::{format_size, progress::LiveLine};
use crate::{display::one_line, pikpak::UploadControl};

const USAGE: &str = "Usage: pikpaktui upload [-n] [--] <local> [remote]\n       pikpaktui upload [-n] -t <remote> [--] <local...>";

pub fn run(args: &[String]) -> Result<()> {
    let mut target = None;
    let mut dry_run = false;
    let mut paths = Vec::new();
    let mut iter = args.iter().map(String::as_str);

    while let Some(arg) = iter.next() {
        match arg {
            "--" => {
                paths.extend(iter);
                break;
            }
            "-n" | "--dry-run" => dry_run = true,
            "-t" => {
                ensure!(target.is_none(), "only one -t destination is allowed");
                target = Some(iter.next().context("-t requires a remote path")?);
            }
            s if s.starts_with('-') && s != "-" => {
                return Err(anyhow!("unknown option: {s}\n{USAGE}"));
            }
            _ => paths.push(arg),
        }
    }

    ensure!(!paths.is_empty(), "{USAGE}");
    if target.is_none() {
        ensure!(
            paths.len() <= 2,
            "too many arguments: use -t <remote> for multiple files\n{USAGE}"
        );
        if paths.len() == 2 {
            target = paths.pop();
        }
    }

    // Validate the whole batch before logging in or uploading the first file.
    // The controlled uploader checks again at the time it opens each file.
    let files = paths
        .into_iter()
        .map(|arg| {
            let path = Path::new(arg);
            let meta = path
                .symlink_metadata()
                .with_context(|| format!("cannot inspect '{}'", path.display()))?;
            ensure!(meta.is_file(), "'{}' is not a regular file", path.display());
            Ok((path, meta.len()))
        })
        .collect::<Result<Vec<_>>>()?;

    let client = super::cli_client()?;
    let parent = target.map(|dest| client.resolve_path(dest)).transpose()?;
    for (path, size) in files {
        let file_name = path.file_name().unwrap_or_default().to_string_lossy();
        if dry_run {
            let id = parent
                .as_ref()
                .map(|id| format!(" (parent id: {id})"))
                .unwrap_or_default();
            println!(
                "[dry-run] Would upload '{}' ({}) -> '{}'{id}",
                one_line(&file_name),
                format_size(size),
                one_line(target.unwrap_or("/"))
            );
            continue;
        }
        let control = UploadControl::default();
        let monitor = control.clone();
        let live = LiveLine::transfer(file_name.to_string(), move || {
            let p = monitor.snapshot();
            (p.stage, p.bytes, p.total)
        });
        if live.is_none() {
            eprintln!(
                "{} ({}) uploading...",
                one_line(&file_name),
                format_size(size)
            );
        }
        let (name, dedup) = client.upload_file_controlled(
            parent.as_deref(),
            path,
            live.as_ref().map(|_| &control),
        )?;
        drop(live);
        println!(
            "{} - {}",
            one_line(&name),
            if dedup { "complete (dedup)" } else { "done" }
        );
    }
    Ok(())
}
