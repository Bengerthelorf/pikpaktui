use crate::pikpak::PikPak;
use anyhow::{Context, Result, bail};
use unicode_width::UnicodeWidthStr;

fn player_hook(args: &[String]) -> Result<()> {
    // Hooks must use the saved session. Interactive CLI sign-in could replace it
    // using a different account's configured credentials before checking owner.
    let client = PikPak::new()?;
    match args {
        [cmd] if cmd == "owner" => println!("{}", client.playback_owner()?),
        [cmd, id, flag, owner] if cmd == "progress" && flag == "--owner" => {
            let progress = client.playback_progress(owner, id)?;
            println!("{}", serde_json::to_string(&progress)?);
        }
        [cmd, id, position, duration, flag, owner] if cmd == "report" && flag == "--owner" => {
            client.report_playback(
                owner,
                id,
                position.parse().context("invalid POSITION_MS")?,
                duration.parse().context("invalid DURATION_MS")?,
            )?;
            println!("true");
        }
        _ => bail!(
            "Use events owner, events progress FILE_ID --owner OWNER, or events report FILE_ID POSITION_MS DURATION_MS --owner OWNER"
        ),
    }
    Ok(())
}

pub fn run(args: &[String]) -> Result<()> {
    if matches!(
        args.first().map(String::as_str),
        Some("owner" | "progress" | "report")
    ) {
        return player_hook(args);
    }
    let client = super::cli_client()?;
    let config = super::cli_config();
    let nerd_font = config.cli_nerd_font && super::output::stdout_terminal();

    let mut playback = false;
    let mut json = false;
    let mut limit = 20u32;

    for arg in args {
        match arg.as_str() {
            "--play" => playback = true,
            "-J" | "--json" => json = true,
            other => {
                limit = other.parse::<u32>().map_err(|_| {
                    anyhow::anyhow!(
                        "unknown events argument: {other}\nUsage: pikpaktui events [-J] [limit]"
                    )
                })?;
            }
        }
    }

    let spinner = (!json).then(|| super::Spinner::new("Fetching events..."));
    let resp = if playback {
        client.with_player_owner(|| client.list_events(limit, true))?
    } else {
        client.events(limit)?
    };
    drop(spinner);

    if json {
        let out = serde_json::to_string_pretty(&resp.events).unwrap_or_else(|_| "[]".into());
        println!("{}", out);
        return Ok(());
    }

    if resp.events.is_empty() {
        println!("No recent events");
        return Ok(());
    }

    struct Row {
        event: String,
        event_color: &'static str,
        name: String,
        kind_icon: &'static str,
        date: String,
    }

    let rows: Vec<Row> = resp
        .events
        .iter()
        .map(|ev| {
            // API returns "TYPE_RESTORE", "TYPE_DELETE", etc. — use type_name for display
            let raw_type = ev.event_type.as_deref().unwrap_or("");
            let display = ev.type_name.as_deref().unwrap_or(raw_type);
            let event = if display.is_empty() {
                raw_type.to_string()
            } else {
                display.to_string()
            };
            let event_color = match raw_type {
                t if t.contains("CREATE") || t.contains("UPLOAD") || t.contains("RESTORE") => "32",
                t if t.contains("DELETE") || t.contains("TRASH") => "31",
                t if t.contains("RENAME") || t.contains("MOVE") || t.contains("COPY") => "33",
                _ => "33",
            };
            let (name, time) = if playback {
                (ev.playback_name().unwrap_or("?"), ev.playback_updated_at())
            } else {
                (ev.display_name(), ev.created_time.as_deref())
            };
            let mut name = name.to_owned();
            if playback && let Some(position) = ev.playback_position() {
                name.push_str(&format!("  [{position}]"));
            }
            let is_folder = ev
                .reference_resource
                .as_ref()
                .and_then(|r| r.kind.as_deref())
                .is_some_and(|k| k.contains("folder"));
            let kind_icon = if is_folder {
                if nerd_font { "\u{f07b} " } else { "[D]" }
            } else if nerd_font {
                "\u{f15b} "
            } else {
                "[F]"
            };
            let date = super::format_date(time.unwrap_or(""));
            Row {
                event,
                event_color,
                name,
                kind_icon,
                date,
            }
        })
        .collect();

    // Display width, not bytes: a localized event name would skew the column.
    let w_event = rows
        .iter()
        .map(|r| UnicodeWidthStr::width(r.event.as_str()))
        .max()
        .unwrap_or(5)
        .max(5);
    let w_icon = rows
        .iter()
        .map(|r| UnicodeWidthStr::width(r.kind_icon))
        .max()
        .unwrap_or(3)
        .max(3);
    let w_name = rows
        .iter()
        .map(|r| UnicodeWidthStr::width(r.name.as_str()))
        .max()
        .unwrap_or(4)
        .max(4);
    let w_date = rows.iter().map(|r| r.date.len()).max().unwrap_or(7).max(7);

    let term_width = super::output::table_width();
    let fixed = w_event + 2 + w_icon + 2 + w_date + 8;
    if super::output::stdout_terminal() && term_width < fixed + 12 {
        for r in &rows {
            let label = crate::display::fit_name(&r.event, term_width / 3);
            let name =
                crate::display::fit_name(&r.name, term_width.saturating_sub(label.width() + 2));
            styledln!("\x1b[{}m{}\x1b[0m  {name}", r.event_color, label);
            styledln!("  \x1b[2m{}\x1b[0m", r.date);
        }
        return Ok(());
    }
    let w_name = w_name.min(term_width.saturating_sub(fixed).max(12));

    styledln!(
        "\x1b[2m{:<w_event$}  {:<w_icon$}  {:<w_name$}  TIME\x1b[0m",
        "EVENT",
        "",
        "NAME",
    );

    for r in &rows {
        let name = super::output::cell(&r.name, w_name);
        styledln!(
            "\x1b[{ec}m{event}\x1b[0m  {icon}  {name}  {date}",
            ec = r.event_color,
            event = super::output::cell(&r.event, w_event),
            icon = super::output::cell(r.kind_icon, w_icon),
            name = name,
            date = r.date,
        );
    }

    Ok(())
}
