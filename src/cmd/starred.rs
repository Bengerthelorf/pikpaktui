use anyhow::Result;

pub fn run(args: &[String]) -> Result<()> {
    let client = super::cli_client()?;
    let config = super::cli_config();
    let nerd_font = config.cli_nerd_font;

    let mut long = false;
    let mut json = false;
    let mut limit = 100u32;

    for arg in args {
        match arg.as_str() {
            "-l" | "--long" => long = true,
            "-J" | "--json" => json = true,
            other => {
                limit = other.parse::<u32>().map_err(|_| {
                    anyhow::anyhow!(
                        "unknown starred argument: {other}\nUsage: pikpaktui starred [-l] [-J] [limit]"
                    )
                })?;
            }
        }
    }

    let entries = client.starred_list(limit)?;

    if json {
        return super::print_entries_json(&entries);
    }

    if entries.is_empty() && super::output::stdout_terminal() {
        println!("No starred items");
        return Ok(());
    }

    if long {
        super::print_entries_long(&entries, nerd_font)?;
    } else {
        super::print_entries_short(&entries, nerd_font, false)?;
    }

    Ok(())
}
