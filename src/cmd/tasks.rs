use anyhow::Result;
use unicode_width::UnicodeWidthStr;

pub fn run(args: &[String]) -> Result<()> {
    let client = super::cli_client()?;

    // `tasks -J` / `tasks 20` are documented list invocations: only a known
    // sub-command word consumes the first argument.
    let (sub, rest) = match args.first().map(|s| s.as_str()) {
        Some(s @ ("list" | "ls" | "retry" | "delete" | "rm" | "show" | "statuses")) => {
            (s, &args[1..])
        }
        Some(_) => ("list", args),
        None => ("list", &[][..]),
    };

    match sub {
        "list" | "ls" => {
            let mut limit = 50u32;
            let mut json = false;
            for a in rest {
                match a.as_str() {
                    "-J" | "--json" => json = true,
                    other => {
                        limit = other.parse::<u32>().map_err(|_| {
                            anyhow::anyhow!(
                                "unknown tasks argument: {other}\nUsage: pikpaktui tasks [list|retry|delete] [-J] [limit]"
                            )
                        })?;
                    }
                }
            }

            let phases = crate::pikpak::OFFLINE_TASK_PHASES;

            let spinner = (!json).then(|| super::Spinner::new("Fetching tasks..."));
            let resp = client.offline_list(limit, phases)?;
            drop(spinner);

            if json {
                let out = serde_json::to_string_pretty(&resp.tasks).unwrap_or_else(|_| "[]".into());
                println!("{}", out);
                return Ok(());
            }

            if resp.tasks.is_empty() {
                println!("No offline tasks");
                return Ok(());
            }

            struct Row {
                icon: &'static str,
                color: &'static str,
                progress: String,
                name: String,
                size: String,
                id: String,
                last: String,
            }

            let rows: Vec<Row> = resp
                .tasks
                .iter()
                .map(|t| {
                    let (icon, color) = match t.phase.as_str() {
                        "PHASE_TYPE_COMPLETE" => ("✓", "32"),
                        "PHASE_TYPE_RUNNING" => ("↓", "36"),
                        "PHASE_TYPE_PENDING" => ("…", "2;37"),
                        "PHASE_TYPE_PAUSED" => ("Ⅱ", "33"),
                        "PHASE_TYPE_UNKNOW" => ("?", "2;37"),
                        "PHASE_TYPE_ERROR" => ("✗", "31"),
                        _ => ("?", "33"),
                    };
                    let progress = if t.phase == "PHASE_TYPE_RUNNING" {
                        format!("{}%", t.progress)
                    } else {
                        String::new()
                    };
                    let size = t
                        .file_size
                        .as_deref()
                        .and_then(|s| s.parse::<u64>().ok())
                        .map(super::format_size)
                        .unwrap_or_default();
                    // Show the full id: `tasks retry`/`delete` take it verbatim,
                    // so a truncated id wouldn't round-trip.
                    let id = crate::display::one_line(&t.id).into_owned();
                    let last = if t.phase == "PHASE_TYPE_ERROR" {
                        crate::display::one_line(t.message.as_deref().unwrap_or("")).into_owned()
                    } else {
                        super::format_date(t.created_time.as_deref().unwrap_or(""))
                    };
                    Row {
                        icon,
                        color,
                        progress,
                        name: t.name.clone(),
                        size,
                        id,
                        last,
                    }
                })
                .collect();

            let w_name = rows
                .iter()
                .map(|r| UnicodeWidthStr::width(r.name.as_str()))
                .max()
                .unwrap_or(4)
                .max(4);
            let w_prog = rows
                .iter()
                .map(|r| r.progress.len())
                .max()
                .unwrap_or(0)
                .max("PROGRESS".len());
            let w_size = rows.iter().map(|r| r.size.len()).max().unwrap_or(4).max(4);
            let w_id = rows.iter().map(|r| r.id.len()).max().unwrap_or(2).max(2);
            let w_last = rows
                .iter()
                .map(|r| UnicodeWidthStr::width(r.last.as_str()))
                .max()
                .unwrap_or(7)
                .max(7);

            let term_width = super::output::table_width();
            let fixed = 8 + w_prog + 2 + w_size + 2 + w_id + 2 + w_last + 8;
            if super::output::stdout_terminal() && term_width < fixed + 12 {
                for r in &rows {
                    let label = format!("{} {}", r.icon, r.progress);
                    let label = label.trim_end();
                    let name = crate::display::fit_name(
                        &r.name,
                        term_width.saturating_sub(label.width() + 2),
                    );
                    styledln!("\x1b[{}m{label}\x1b[0m  {name}", r.color);
                    styledln!("  \x1b[2m{}  {}\x1b[0m", r.size, r.last);
                    // Keep the identifier intact for retry/delete.
                    println!("  ID  {}", r.id);
                }
                return Ok(());
            }
            let w_name = w_name.min(term_width.saturating_sub(fixed).max(12));

            styledln!(
                "\x1b[2mSTATUS  {:<w_prog$}  {:<w_name$}  {:>w_size$}  {:>w_id$}  CREATED\x1b[0m",
                "PROGRESS",
                "NAME",
                "SIZE",
                "ID",
            );

            for r in &rows {
                let name = super::output::cell(&r.name, w_name);
                styledln!(
                    "\x1b[{color}m{icon}\x1b[0m       {:<w_prog$}  {}  {:>w_size$}  {:>w_id$}  {}",
                    r.progress,
                    name,
                    r.size,
                    r.id,
                    r.last,
                    color = r.color,
                    icon = r.icon,
                );
            }

            Ok(())
        }
        "retry" => {
            let mut dry_run = false;
            let mut rest_args: Vec<&str> = Vec::new();
            for a in rest {
                match a.as_str() {
                    "-n" | "--dry-run" => dry_run = true,
                    _ => rest_args.push(a),
                }
            }
            let task_id = rest_args
                .first()
                .copied()
                .ok_or_else(|| anyhow::anyhow!("Usage: pikpaktui tasks retry [-n] <task_id>"))?;
            if dry_run {
                println!("[dry-run] Would retry task '{}'", task_id);
                return Ok(());
            }
            client.offline_task_retry(task_id)?;
            println!("Task {} retried", task_id);
            Ok(())
        }
        "statuses" => {
            let mut id = None;
            let mut json = false;
            for arg in rest {
                match arg.as_str() {
                    "-J" | "--json" => json = true,
                    other if !other.starts_with('-') && id.is_none() => id = Some(other),
                    _ => anyhow::bail!("Usage: pikpaktui tasks statuses <task-id> [-J]"),
                }
            }
            let id = id.ok_or_else(|| anyhow::anyhow!("missing task ID"))?;
            let mut entries = Vec::new();
            let mut token = None;
            let mut seen = std::collections::HashSet::new();
            loop {
                let (page, next) = client.task_status_page(id, token.as_deref())?;
                entries.extend(page);
                token = next;
                let Some(t) = &token else { break };
                anyhow::ensure!(seen.insert(t.clone()), "repeated status page token");
            }
            if json {
                println!("{}", serde_json::to_string_pretty(&entries)?);
            } else if entries.is_empty() {
                println!("No individual task statuses");
            } else {
                for item in entries {
                    println!(
                        "{}  {}",
                        item["phase"].as_str().unwrap_or(""),
                        item["name"]
                            .as_str()
                            .or(item["file_name"].as_str())
                            .unwrap_or("?")
                    );
                }
            }
            Ok(())
        }
        "show" => {
            let json = rest.iter().any(|a| a == "-J" || a == "--json");
            let task_id = rest
                .iter()
                .find(|a| !a.starts_with('-'))
                .ok_or_else(|| anyhow::anyhow!("Usage: pikpaktui tasks show [-J] <task_id>"))?;

            let spinner = (!json).then(|| super::Spinner::new("Polling task..."));
            let task = client.offline_task(task_id)?;
            drop(spinner);

            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&task).unwrap_or_else(|_| "{}".into())
                );
                return Ok(());
            }

            println!("Name:     {}", task.name);
            println!("ID:       {}", task.id);
            println!("Phase:    {}", task.phase);
            println!("Progress: {}%", task.progress);
            if let Some(size) = task
                .file_size
                .as_deref()
                .and_then(|s| s.parse::<u64>().ok())
            {
                println!("Size:     {}", super::format_size(size));
            }
            if let Some(fid) = &task.file_id
                && !fid.is_empty()
            {
                println!("File:     {}", fid);
            }
            if let Some(msg) = &task.message
                && !msg.is_empty()
            {
                println!("Message:  {}", msg);
            }
            Ok(())
        }
        "delete" | "rm" => {
            let mut dry_run = false;
            let mut ids: Vec<&str> = Vec::new();
            for a in rest {
                match a.as_str() {
                    "-n" | "--dry-run" => dry_run = true,
                    _ => ids.push(a),
                }
            }
            if ids.is_empty() {
                return Err(anyhow::anyhow!(
                    "Usage: pikpaktui tasks delete [-n] <task_id...>"
                ));
            }
            if dry_run {
                println!("[dry-run] Would delete {} task(s):", ids.len());
                for id in &ids {
                    println!("  {}", id);
                }
                return Ok(());
            }
            client.delete_tasks(&ids, false)?;
            println!("Deleted {} task(s)", ids.len());
            Ok(())
        }
        _ => Err(anyhow::anyhow!(
            "unknown tasks sub-command: {sub}\nUsage: pikpaktui tasks [list|show|retry|delete]"
        )),
    }
}
