// Route only styled human output here. JSON, completion scripts and
// file contents must pass through untouched.
macro_rules! styledln {
    ($($args:tt)*) => {
        println!("{}", crate::cmd::output::styled(&format!($($args)*)))
    }
}

pub mod archive;
pub mod cat;
pub mod complete_path;
pub mod completions;
pub mod cp;
pub mod download;
pub mod empty;
pub mod events;
pub mod hash;
pub mod help;
pub mod info;
pub mod link;
pub mod login;
pub mod ls;
pub mod mkdir;
pub mod mv;
pub mod offline;
pub mod output;
pub mod play;
pub mod quota;
pub mod rename;
pub mod rm;
pub mod search;
pub mod share;
mod share_manage;
pub mod star;
pub mod starred;
pub mod stats;
pub mod tasks;
pub mod trash;
pub mod unstar;
pub mod untrash;
pub mod update;
pub mod upload;
pub mod vip;
pub mod whoami;

use crate::config::AppConfig;
use crate::pikpak::{self, PikPak};
use anyhow::{Result, anyhow};

const G: &str = "\x1b[32m"; // green
const D: &str = "\x1b[2m"; // dim
const B: &str = "\x1b[1m"; // bold
const R: &str = "\x1b[0m"; // reset

/// Single source of truth for command grouping. Used by both global --help
/// and per-command --help.
pub const COMMAND_GROUPS: &[(&str, &[&str])] = &[
    (
        "File Management",
        &[
            "ls", "search", "stats", "mv", "cp", "rename", "rm", "mkdir", "info", "link", "cat",
        ],
    ),
    ("Playback", &["play"]),
    ("Transfer", &["download", "archive", "upload", "share"]),
    ("Cloud Download", &["offline", "tasks"]),
    ("Trash", &["trash", "untrash", "empty"]),
    (
        "Starred & Activity",
        &["star", "unstar", "starred", "events"],
    ),
    ("Auth", &["login"]),
    ("Account", &["quota", "vip", "whoami"]),
    ("Utility", &["hash", "update", "completions"]),
];

/// Returns true if the arg slice contains `-h` or `--help`.
pub fn wants_help(args: &[String]) -> bool {
    args.iter().any(|a| a == "-h" || a == "--help")
}

/// Print per-command help. Returns `Ok(())` so it can be used as an early return.
pub fn print_command_help(cmd: &str) -> Result<()> {
    if !COMMAND_GROUPS
        .iter()
        .any(|(_, commands)| commands.contains(&cmd))
    {
        return Err(anyhow!(
            "unknown command: {cmd}\nRun `pikpaktui --help` for usage."
        ));
    }
    help::command(cmd)
}

/// Returns (usage_line, short_description, detailed_body) for a command.
/// This is the **single source of truth** — both `pikpaktui --help` and
/// `pikpaktui <cmd> --help` read from here.
pub fn command_help_text(cmd: &str) -> (&'static str, &'static str, String) {
    match cmd {
        "search" => ("search [name] [--cached] [--in /folder] [--type file|folder] [--min-size bytes] [--max-size bytes] [--limit N] [-J]", "Search filenames in the synchronized account index", "--cached uses the last synchronized snapshot offline. Directory sizes include their descendants. The default result limit is 100.\n".into()),
        "hash" => (
            "hash [-J|--json] [--] <local-file>",
            "Compute a local file's PikPak GCID (offline)",
            format!(
                "{B}OPTIONS:{R}\n\
                 {G}  -J, --json       {D}Output path, algorithm, and hash as JSON{R}\n\
                 {G}  --               {D}Treat following arguments as file paths{R}\n\
                 \nReads one local regular file; no login or network access.\n\
                 Default output is the uppercase GCID followed by a newline.\n\
                 \n{B}EXAMPLES:{R}\n\
                 {D}  pikpaktui hash ./movie.mkv{R}\n\
                 {D}  pikpaktui hash -J ./movie.mkv{R}\n\
                 {D}  pikpaktui hash -- -local-file{R}\n"
            ),
        ),
        "stats" => (
            "stats [-J|--json] [--cached|--refresh] [--folder-id ID | PATH]",
            "Query recursive folder size and latest file modification",
            format!(
                "The default target is the drive root. Ordinary queries sync changes and use\n\
                 normal folder traversal if the service cannot supply an index.\n\n\
                 {G}  --folder-id ID   {D}Query a folder by its PikPak ID{R}\n\
                 {G}  --cached         {D}Read the saved index offline. Supply an ID or the root{R}\n\
                 {G}  --refresh        {D}Rebuild the full account index before reading{R}\n\
                 {G}  -J, --json       {D}Print total_size_bytes, latest_modified_time and is_empty{R}\n\n\
                 {B}EXAMPLES:{R}\n\
                 {D}  pikpaktui stats /Movies{R}\n\
                 {D}  pikpaktui stats --cached --folder-id ID -J{R}\n"
            ),
        ),
        "ls" => (
            "ls [options] [path]",
            "List files and folders",
            format!(
                "{B}OPTIONS:{R}\n\
                 {opt}  -1, --one-per-line {d}One name per line (pipe default, excludes -l, -J and --tree){R}\n\
                 {opt}  -l, --long       {d}Long format (id, size, date, name){R}\n\
                 {opt}  -J, --json       {d}Output as JSON{R}\n\
                 {opt}  -s, --sort=FIELD {d}Sort by name, size, created, modified, content-modified, type, extension or none{R}\n\
                 {opt}  --folder-stats   {d}Use recursive sizes and content times (-l or JSON). Implied by content-modified{R}\n\
                 {opt}  --no-folder-stats {d}Override cli_folder_stats for this call. Conflicts with content-modified{R}\n\
                 {opt}  -r, --reverse    {d}Reverse sort order{R}\n\
                 {opt}  --tree           {d}Tree view (incompatible with JSON){R}\n\
                 {opt}  --depth=N        {d}Max tree depth (positive integer){R}\n\
                 \n{B}EXAMPLES:{R}\n\
                 {ex}  pikpaktui ls{R}\n\
                 {ex}  pikpaktui ls -l --folder-stats --sort=size /Movies{R}\n\
                 {ex}  pikpaktui ls --tree --depth=2 /{R}\n",
                opt = G,
                d = D,
                ex = D,
            ),
        ),
        "mv" => (
            "mv [options] <src> <dst>",
            "Move (rename) files or folders",
            format!(
                "{B}OPTIONS:{R}\n\
                 {opt}  -n, --dry-run    {d}Preview without executing{R}\n\
                 {opt}  -t <dst>         {d}Batch mode: move multiple <src> into <dst>{R}\n\
                 \n{B}EXAMPLES:{R}\n\
                 {ex}  pikpaktui mv /file.txt /Archive/{R}\n\
                 {ex}  pikpaktui mv -t /Dest /a.txt /b.txt{R}\n",
                opt = G,
                d = D,
                ex = D,
            ),
        ),
        "cp" => (
            "cp [options] <src> <dst>",
            "Copy files or folders",
            format!(
                "{B}OPTIONS:{R}\n\
                 {opt}  -n, --dry-run    {d}Preview without executing{R}\n\
                 {opt}  -t <dst>         {d}Batch mode: copy multiple <src> into <dst>{R}\n\
                 \n{B}EXAMPLES:{R}\n\
                 {ex}  pikpaktui cp /file.txt /Backup/{R}\n\
                 {ex}  pikpaktui cp -t /Dest /a.txt /b.txt{R}\n",
                opt = G,
                d = D,
                ex = D,
            ),
        ),
        "rename" => (
            "rename [options] <path> <new_name>",
            "Rename a file or folder",
            format!(
                "{B}OPTIONS:{R}\n\
                 {opt}  -n, --dry-run    {d}Preview without executing{R}\n\
                 \n{B}EXAMPLES:{R}\n\
                 {ex}  pikpaktui rename /old.txt new.txt{R}\n",
                opt = G,
                d = D,
                ex = D,
            ),
        ),
        "rm" => (
            "rm [options] <path...>",
            "Remove files or folders",
            format!(
                "{B}OPTIONS:{R}\n\
                 {opt}  -r, --recursive  {d}Remove folders recursively{R}\n\
                 {opt}  -f, --force      {d}Permanently delete (skip trash){R}\n\
                 \n{B}EXAMPLES:{R}\n\
                 {ex}  pikpaktui rm /file.txt{R}\n\
                 {ex}  pikpaktui rm -rf /old-folder{R}\n",
                opt = G,
                d = D,
                ex = D,
            ),
        ),
        "mkdir" => (
            "mkdir [options] <parent> <name>",
            "Create a new folder",
            format!(
                "{B}OPTIONS:{R}\n\
                 {opt}  -n, --dry-run    {d}Preview without executing{R}\n\
                 {opt}  -p               {d}Create intermediate directories{R}\n\
                 \n{B}EXAMPLES:{R}\n\
                 {ex}  pikpaktui mkdir / NewFolder{R}\n\
                 {ex}  pikpaktui mkdir -p /path/to/deep/folder{R}\n",
                opt = G,
                d = D,
                ex = D,
            ),
        ),
        "archive" => (
            "archive <list|extract|progress> [options]",
            "Browse or extract a cloud archive",
            "archive list <cloud-file> [--at <member-directory>] [--password-stdin] [-J]\narchive extract <cloud-file> (--all | --member <path>...) [--at <member-directory>] [--password-stdin] [-J]\narchive progress <task-id> [-J]\n\nUse paths from archive list. Repeat --member for each selection. Extraction uses PikPak’s default cloud destination.".into(),
        ),
        "download" => (
            "download [options] [--] <path> [output]",
            "Download files or folders",
            format!(
                "{B}OPTIONS:{R}\n\
                 {opt}  -o, --output <file> {d}Output file name{R}\n\
                 {opt}  -t <local_dir>      {d}Download multiple paths into a directory{R}\n\
                 {opt}  -j, --jobs <n>      {d}Concurrent downloads (default: 1){R}\n\
                 {opt}  -J, --json          {d}Print per-file results and verification status{R}\n\
                 {opt}  --verify            {d}Verify downloaded bytes against the file GCID{R}\n\
                 {opt}  -n, --dry-run       {d}Preview without downloading{R}\n\
                 \n{B}EXAMPLES:{R}\n\
                 {ex}  pikpaktui download /movie.mkv{R}\n\
                 {ex}  pikpaktui download -j 4 -t ./local /Movies{R}\n",
                opt = G,
                d = D,
                ex = D,
            ),
        ),
        "upload" => (
            "upload [options] [--] <local_path> [remote_dir]",
            "Upload files to PikPak",
            format!(
                "{B}OPTIONS:{R}\n\
                 {opt}  -t <remote_dir>  {d}Upload multiple files into a directory{R}\n\
                 {opt}  -n, --dry-run    {d}Preview without uploading{R}\n\
                 \n{B}EXAMPLES:{R}\n\
                 {ex}  pikpaktui upload file.txt{R}\n\
                 {ex}  pikpaktui upload -t /Remote a.txt b.txt{R}\n",
                opt = G,
                d = D,
                ex = D,
            ),
        ),
        "share" => (
            "share [options] <path...>",
            "Create, list, save, or delete share links",
            format!(
                "{B}MODES:{R}\n\
                 {opt}  share <path...>        {d}Create a share link{R}\n\
                 {opt}  share --manage help    {d}Edit links, resolve codes, follow shares and save updates{R}\n\
                 {opt}  share -l               {d}List your shares{R}\n\
                 {opt}  share -S <url>         {d}Save a share to your drive{R}\n\
                 {opt}  share -b <url> [path]  {d}Browse folders inside a share{R}\n\
                 {opt}  share --preview --file-id <id> <url>  {d}Show file details and stream availability{R}\n\
                 {opt}  share -D <id...>       {d}Delete share(s){R}\n\
                 \n{B}OPTIONS (create):{R}\n\
                 {opt}  -p, --password   {d}Protect with a password{R}\n\
                 {opt}  --separate       {d}Create one link per path (default: group all paths){R}\n\
                 {opt}  --view / --order {d}Set the default layout and sort order in the URL{R}\n\
                 {opt}  -d, --days <n>   {d}Expiry in days (-1 = permanent){R}\n\
                 {opt}  -o <file>        {d}Write share URL to file{R}\n\
                 {opt}  -J, --json       {d}Output as JSON{R}\n\
                 \n{B}OPTIONS (browse/save):{R}\n\
                 {opt}  -p <code>        {d}Pass code for protected shares{R}\n\
                 {opt}  --parent-id <id> {d}Source folder ID (defaults to the folder in the URL){R}\n\
                 {opt}  -J, --json       {d}Output as JSON, including save previews{R}\n\
                 \n{B}OPTIONS (save):{R}\n\
                 {opt}  --file-id <id>   {d}Save only this entry in the source folder (repeatable){R}\n\
                 {opt}  -t, --to <path>  {d}Destination folder{R}\n\
                 {opt}  -n, --dry-run    {d}Preview without saving{R}\n\
                 \nPaste a root or nested folder URL. Every folder in the link is verified.\n\
                 Without --file-id, save includes all entries in the source folder.\n\
                 \n{B}EXAMPLES:{R}\n\
                 {ex}  pikpaktui share /movie.mkv{R}\n\
                 {ex}  pikpaktui share -p -d 7 /folder{R}\n\
                 {ex}  pikpaktui share -l{R}\n\
                 {ex}  pikpaktui share -S https://mypikpak.com/s/abc123{R}\n\
                 {ex}  pikpaktui share -b -J --parent-id folder_id https://mypikpak.com/s/abc123{R}\n\
                 {ex}  pikpaktui share -S --parent-id folder_id --file-id file_id -n -J https://mypikpak.com/s/abc123{R}\n\
                 {ex}  pikpaktui share -D abc123{R}\n",
                opt = G,
                d = D,
                ex = D,
            ),
        ),
        "offline" => (
            "offline [options] <url...> | --stdin",
            "Cloud download a URL or magnet link",
            format!(
                "{B}OPTIONS:{R}\n\
                 {opt}  -t, --to <path>  {d}Destination folder in PikPak{R}\n\
                 {opt}  --stdin          {d}Read one URL per line{R}\n\
                 {opt}  -J, --json       {d}Output one result per input URL as a JSON array{R}\n\
                 {opt}  --name <name>    {d}Custom name for a single task{R}\n\
                 {opt}  -p, --preview    {d}Show what the URL/magnet contains, without adding{R}\n\
                 {opt}  -n, --dry-run    {d}Preview without creating task{R}\n\
                 \n{B}EXAMPLES:{R}\n\
                 {ex}  pikpaktui offline https://example.com/file.zip{R}\n\
                 {ex}  pikpaktui offline magnet:?xt=... --to /Downloads{R}\n\
                 {ex}  pikpaktui offline -p magnet:?xt=...{R}\n",
                opt = G,
                d = D,
                ex = D,
            ),
        ),
        "tasks" => (
            "tasks [subcommand] [options]",
            "Manage offline download tasks",
            format!(
                "{B}SUBCOMMANDS:{R}\n\
                 {opt}  list, ls         {d}List tasks (default){R}\n\
                 {opt}  statuses <id>    {d}List individual task statuses across pages{R}\n\
                 {opt}  show <id>        {d}Poll one task's fresh state{R}\n\
                 {opt}  retry <id>       {d}Retry a failed task{R}\n\
                 {opt}  delete, rm <id...> {d}Delete task(s){R}\n\
                 \n{B}OPTIONS:{R}\n\
                 {opt}  -J, --json       {d}Output as JSON{R}\n\
                 {opt}  -n, --dry-run    {d}Preview without executing{R}\n\
                 {opt}  <number>         {d}Limit results (default: 50){R}\n\
                 \n{B}EXAMPLES:{R}\n\
                 {ex}  pikpaktui tasks{R}\n\
                 {ex}  pikpaktui tasks list 10{R}\n\
                 {ex}  pikpaktui tasks retry abc12345{R}\n\
                 {ex}  pikpaktui tasks delete abc12345{R}\n",
                opt = G,
                d = D,
                ex = D,
            ),
        ),
        "info" => (
            "info [options] <path>",
            "Show detailed file or folder info",
            format!(
                "{B}OPTIONS:{R}\n\
                 {opt}  -J, --json       {d}Output as JSON{R}\n\
                 \n{B}EXAMPLES:{R}\n\
                 {ex}  pikpaktui info /movie.mkv{R}\n",
                opt = G,
                d = D,
                ex = D,
            ),
        ),
        "link" => (
            "link [options] <path>",
            "Get direct download URL",
            format!(
                "{B}OPTIONS:{R}\n\
                 {opt}  -m, --media      {d}Show media stream URLs{R}\n\
                 {opt}  -c, --copy       {d}Copy URL to clipboard{R}\n\
                 {opt}  -J, --json       {d}Output as JSON{R}\n\
                 \n{B}EXAMPLES:{R}\n\
                 {ex}  pikpaktui link /movie.mkv{R}\n\
                 {ex}  pikpaktui link -m -c /movie.mkv{R}\n",
                opt = G,
                d = D,
                ex = D,
            ),
        ),
        "cat" => (
            "cat <path>",
            "Preview text file contents",
            format!(
                "{B}EXAMPLES:{R}\n\
                 {ex}  pikpaktui cat /notes.txt{R}\n",
                ex = D,
            ),
        ),
        "play" => (
            "play <path> [quality]",
            "Play video with external player",
            format!(
                "{B}ARGUMENTS:{R}\n\
                 {opt}  quality          {d}Stream quality (e.g. 720, 1080, original){R}\n\
                 \n{B}EXAMPLES:{R}\n\
                 {ex}  pikpaktui play /movie.mkv{R}\n\
                 {ex}  pikpaktui play /movie.mkv 1080{R}\n",
                opt = G,
                d = D,
                ex = D,
            ),
        ),
        "quota" => (
            "quota [options]",
            "Show storage quota and bandwidth",
            format!(
                "{B}OPTIONS:{R}\n\
                 {opt}  -J, --json       {d}Output as JSON{R}\n\
                 \n{B}EXAMPLES:{R}\n\
                 {ex}  pikpaktui quota{R}\n",
                opt = G,
                d = D,
                ex = D,
            ),
        ),
        "events" => (
            "events [--play] [-J] [limit] | owner | progress FILE_ID --owner OWNER | report FILE_ID POSITION_MS DURATION_MS --owner OWNER",
            "List recent activity or read and report cloud playback progress",
            format!(
                "{B}OPTIONS:{R}\n\
                 {opt}  -J, --json       {d}Output as JSON{R}\n\
                 {opt}  --play           {d}List cloud playback history{R}\n\
                 {opt}  <number>         {d}Limit results (default: 20){R}\n\
                 \n{B}EXAMPLES:{R}\n\
                 {ex}  pikpaktui events{R}\n\
                 {ex}  pikpaktui events --play 50{R}\n\
                 {ex}  pikpaktui events owner{R}\n\
                 {ex}  pikpaktui events progress FILE_ID --owner OWNER{R}\n\
                 {ex}  pikpaktui events report FILE_ID 115000 162000 --owner OWNER{R}\n",
                opt = G,
                d = D,
                ex = D,
            ),
        ),
        "trash" => (
            "trash [limit]",
            "List trashed files",
            format!(
                "{B}EXAMPLES:{R}\n\
                 {ex}  pikpaktui trash{R}\n\
                 {ex}  pikpaktui trash 50{R}\n",
                ex = D,
            ),
        ),
        "untrash" => (
            "untrash <name...>",
            "Restore files from trash",
            format!(
                "{B}EXAMPLES:{R}\n\
                 {ex}  pikpaktui untrash file.txt{R}\n",
                ex = D,
            ),
        ),
        "empty" => (
            "empty [-n] [-f] <name...> | --all",
            "Permanently delete items from trash",
            format!(
                "{B}OPTIONS:{R}\n\
                 {opt}  --all, -r /     {d}Empty the entire trash{R}\n\
                 {opt}  -f, --force     {d}Skip the confirmation prompt (with --all){R}\n\
                 {opt}  -n, --dry-run   {d}Preview without deleting{R}\n\
                 \n{B}EXAMPLES:{R}\n\
                 {ex}  pikpaktui empty \"old movie.mkv\" report.pdf{R}\n\
                 {ex}  pikpaktui empty --all{R}\n\
                 {ex}  pikpaktui empty -n --all{R}\n",
                opt = G,
                d = D,
                ex = D,
            ),
        ),
        "star" => (
            "star <path...>",
            "Star files",
            format!(
                "{B}EXAMPLES:{R}\n\
                 {ex}  pikpaktui star /movie.mkv /photo.jpg{R}\n",
                ex = D,
            ),
        ),
        "unstar" => (
            "unstar <path...>",
            "Unstar files",
            format!(
                "{B}EXAMPLES:{R}\n\
                 {ex}  pikpaktui unstar /movie.mkv{R}\n",
                ex = D,
            ),
        ),
        "starred" => (
            "starred [limit]",
            "List starred files",
            format!(
                "{B}EXAMPLES:{R}\n\
                 {ex}  pikpaktui starred{R}\n\
                 {ex}  pikpaktui starred 50{R}\n",
                ex = D,
            ),
        ),
        "login" => (
            "login [options]",
            "Log in to PikPak and save credentials",
            format!(
                "{B}OPTIONS:{R}\n\
                 {opt}  -u, --user <email>     {d}PikPak account email{R}\n\
                 {opt}  -p, --password <pass>  {d}PikPak account password{R}\n\
                 \n{B}ENVIRONMENT:{R}\n\
                 {opt}  PIKPAK_USER            {d}Account email (fallback){R}\n\
                 {opt}  PIKPAK_PASS            {d}Account password (fallback){R}\n\
                 \n{B}PRIORITY:{R}\n\
                 {d}  CLI flags take precedence over environment variables.{R}\n\
                 \n{B}EXAMPLES:{R}\n\
                 {ex}  pikpaktui login -u user@example.com -p mypassword{R}\n\
                 {ex}  PIKPAK_USER=user@example.com PIKPAK_PASS=pass pikpaktui login{R}\n",
                opt = G,
                d = D,
                ex = D,
            ),
        ),
        "vip" => ("vip", "Show VIP and account info", String::new()),
        "whoami" => (
            "whoami [options]",
            "Show the logged-in account identity",
            format!(
                "{B}OPTIONS:{R}\n\
                 {opt}  -J, --json       {d}Output as JSON{R}\n",
                opt = G,
                d = D,
            ),
        ),
        "update" => ("update", "Check for updates and self-update", String::new()),
        "completions" => (
            "completions <shell>",
            "Generate shell completions",
            format!(
                "{B}SUPPORTED SHELLS:{R}\n\
                 {opt}  bash{R}\n\
                 {opt}  zsh{R}\n\
                 {opt}  fish{R}\n\
                 {opt}  powershell{R}\n\
                 \n{B}EXAMPLES:{R}\n\
                 {ex}  pikpaktui completions zsh > ~/.zfunc/_pikpaktui{R}\n\
                 {ex}  pikpaktui completions bash > /etc/bash_completion.d/pikpaktui{R}\n\
                 {ex}  pikpaktui completions fish > ~/.config/fish/completions/pikpaktui.fish{R}\n\
                 {ex}  pikpaktui completions powershell | Out-String | Invoke-Expression{R}\n",
                opt = G,
                ex = D,
            ),
        ),
        _ => (
            "<command>",
            "Unknown command",
            format!("Run {G}pikpaktui --help{R} for a list of all commands.\n"),
        ),
    }
}

pub fn cli_config() -> crate::config::TuiConfig {
    crate::config::TuiConfig::load()
}

pub fn cli_client() -> Result<PikPak> {
    let mut client = PikPak::new()?;
    client.set_thumbnail_size(cli_config().thumbnail_size.as_api_str());

    if client.has_valid_session() {
        return Ok(client);
    }

    let cfg = AppConfig::load()?;
    match (cfg.username, cfg.password) {
        (Some(u), Some(p)) if !u.is_empty() && !p.is_empty() => {
            client.login(&u, &p)?;
            Ok(client)
        }
        _ => Err(anyhow!(
            "not logged in. Run `pikpaktui` (TUI) to login first, or set credentials in login.toml"
        )),
    }
}

pub fn split_parent_name(path: &str) -> Result<(String, String)> {
    let path = path.trim().trim_end_matches('/');
    if path.is_empty() || path == "/" {
        return Err(anyhow!("invalid path: cannot operate on root"));
    }
    match path.rsplit_once('/') {
        Some(("", name)) => Ok(("/".to_string(), name.to_string())),
        Some((parent, name)) => Ok((parent.to_string(), name.to_string())),
        None => Ok(("/".to_string(), path.to_string())),
    }
}

pub fn find_entry(client: &PikPak, parent_id: &str, name: &str) -> Result<pikpak::Entry> {
    let entries = client.ls_cached(parent_id)?;
    // PikPak allows duplicate names in a folder; first-match would silently
    // pick whichever the API lists first — possibly not the one the user saw.
    let mut matches: Vec<pikpak::Entry> = entries.into_iter().filter(|e| e.name == name).collect();
    match matches.len() {
        0 => Err(anyhow!("'{}' not found", name)),
        1 => Ok(matches.remove(0)),
        n => {
            let ids: Vec<String> = matches.iter().map(|e| format!("  id: {}", e.id)).collect();
            Err(anyhow!(
                "'{}' is ambiguous: {} entries share this name:\n{}\nrename one first (or operate on it in the TUI)",
                name,
                n,
                ids.join("\n")
            ))
        }
    }
}

/// Shared body for the star/unstar commands: parse `[-n] <path...>`, resolve
/// each path to an id, then apply `action`. `verb` is the lowercase op word
/// ("star"/"unstar"); `past` is the success-message verb ("Starred").
pub fn run_star_toggle(
    args: &[String],
    verb: &str,
    past: &str,
    action: impl Fn(&PikPak, &[&str]) -> Result<()>,
) -> Result<()> {
    let usage = || anyhow!("Usage: pikpaktui {verb} [-n] <path...>");
    if args.is_empty() {
        return Err(usage());
    }

    let mut dry_run = false;
    let mut paths: Vec<&str> = Vec::new();
    for arg in args {
        match arg.as_str() {
            "-n" | "--dry-run" => dry_run = true,
            _ => paths.push(arg),
        }
    }
    if paths.is_empty() {
        return Err(usage());
    }

    let client = cli_client()?;
    let mut resolved: Vec<(&str, String)> = Vec::new();
    for path in &paths {
        let (parent_path, name) = split_parent_name(path)?;
        let parent_id = client.resolve_path(&parent_path)?;
        let entry = find_entry(&client, &parent_id, &name)?;
        resolved.push((path, entry.id));
    }

    if dry_run {
        println!("[dry-run] Would {} {} item(s):", verb, resolved.len());
        for (path, id) in &resolved {
            println!("  {} (id: {})", path, id);
        }
        return Ok(());
    }

    let id_refs: Vec<&str> = resolved.iter().map(|(_, id)| id.as_str()).collect();
    action(&client, &id_refs)?;
    println!("{} {} item(s)", past, resolved.len());
    Ok(())
}

/// Shared body for the mv/cp commands (single `<src> <dst>` and batch
/// `-t <dst> <src...>` forms). `cmd` is the command name for usage text,
/// `action`/`past` are the lowercase/past-tense verbs, and `apply` is the
/// client method (mv or cp).
pub fn run_transfer(
    args: &[String],
    cmd: &str,
    action: &str,
    past: &str,
    apply: impl Fn(&PikPak, &[&str], &str) -> Result<()>,
) -> Result<()> {
    if args.len() < 2 {
        return Err(anyhow!(
            "Usage: pikpaktui {cmd} [-n] <src> <dst>\n       pikpaktui {cmd} [-n] -t <dst> <src...>"
        ));
    }

    let mut target: Option<&str> = None;
    let mut dry_run = false;
    let mut paths: Vec<&str> = Vec::new();
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "-n" | "--dry-run" => dry_run = true,
            "-t" => {
                target = Some(
                    iter.next()
                        .ok_or_else(|| anyhow!("-t requires a destination path"))?
                        .as_str(),
                );
            }
            s if s.starts_with('-') && s != "-" => {
                return Err(anyhow!("unknown option: {s}"));
            }
            _ => paths.push(arg),
        }
    }

    let client = cli_client()?;

    if let Some(dst) = target {
        if paths.is_empty() {
            return Err(anyhow!("Usage: pikpaktui {cmd} [-n] -t <dst> <src...>"));
        }
        let dest_id = client.resolve_folder(dst)?;
        let mut ids: Vec<String> = Vec::new();
        for path in &paths {
            let (parent, name) = split_parent_name(path)?;
            let parent_id = client.resolve_path(&parent)?;
            let entry = find_entry(&client, &parent_id, &name)?;
            ids.push(entry.id);
        }

        if dry_run {
            println!(
                "[dry-run] Would {} {} item(s) -> '{}':",
                action,
                paths.len(),
                dst
            );
            for (path, id) in paths.iter().zip(ids.iter()) {
                println!("  {} (id: {})", path, id);
            }
            return Ok(());
        }

        let id_refs: Vec<&str> = ids.iter().map(|s| s.as_str()).collect();
        apply(&client, &id_refs, &dest_id)?;
        println!("{} {} item(s) -> '{}'", past, paths.len(), dst);
    } else {
        if paths.len() != 2 {
            return Err(anyhow!(
                "Usage: pikpaktui {cmd} [-n] <src> <dst>  (use -t <dst> for multiple sources)"
            ));
        }
        let (src_parent, src_name) = split_parent_name(paths[0])?;
        let src_parent_id = client.resolve_path(&src_parent)?;
        let entry = find_entry(&client, &src_parent_id, &src_name)?;
        // The destination becomes batchMove/batchCopy's to.parent_id, so it
        // must be a folder — resolving `mv /a.txt /b.txt` (rename intent) to
        // b.txt's file id would hand the server a nonsense parent.
        let dest_id = client.resolve_folder(paths[1])?;

        if dry_run {
            println!(
                "[dry-run] Would {} '{}' -> '{}' (id: {})",
                action, paths[0], paths[1], entry.id
            );
            return Ok(());
        }

        apply(&client, &[entry.id.as_str()], &dest_id)?;
        println!("{} '{}' -> '{}'", past, paths[0], paths[1]);
    }
    Ok(())
}

/// Measure each column independently so a long name doesn't force every
/// other column to reserve the same space.
fn grid(widths: &[usize], width: usize) -> (usize, Vec<usize>) {
    for count in (2..=widths.len().min(6)).rev() {
        let rows = widths.len().div_ceil(count);
        let columns: Vec<_> = widths
            .chunks(rows)
            .map(|column| column.iter().copied().max().unwrap_or(0))
            .collect();
        if columns.iter().sum::<usize>() + 2 * (columns.len() - 1) <= width {
            return (rows, columns);
        }
    }
    (widths.len(), vec![width])
}

pub fn print_entries_short(entries: &[pikpak::Entry], nerd_font: bool, one: bool) -> Result<()> {
    use crate::display::{fit_name, one_line};
    use crate::theme;
    use unicode_width::UnicodeWidthStr;

    let mut out = String::new();
    if one || !output::stdout_terminal() {
        for e in entries {
            out.push_str(&one_line(&e.name));
            out.push('\n');
        }
        return Ok(output::write_stdout(out.as_bytes())?);
    }

    let width = output::columns();
    let items: Vec<_> = entries
        .iter()
        .map(|entry| {
            let cat = theme::categorize(entry);
            let icon = theme::cli_icon(cat, nerd_font);
            let name = fit_name(&entry.name, width.saturating_sub(icon.width()));
            (cat, format!("{icon}{name}"))
        })
        .collect();
    let widths: Vec<_> = items.iter().map(|(_, name)| name.width()).collect();
    let (rows, columns) = grid(&widths, width);
    for row in 0..rows {
        for (col, &cells) in columns.iter().enumerate() {
            let idx = col * rows + row;
            let Some((cat, name)) = items.get(idx) else {
                break;
            };
            out.push_str(&theme::cli_colored(name, *cat));
            if idx + rows < entries.len() {
                out.push_str(&" ".repeat(cells + 2 - widths[idx]));
            }
        }
        out.push('\n');
    }
    Ok(output::write_stdout(out.as_bytes())?)
}

/// Returns the colored `id  size  date  ` prefix used in long-format output.
/// Shared between `print_entries_long` and tree long mode.
pub fn long_entry_prefix(e: &pikpak::Entry) -> String {
    long_prefix(
        e,
        (e.kind == pikpak::EntryKind::File).then_some(e.size),
        &e.created_time,
    )
}

fn long_prefix(e: &pikpak::Entry, size: Option<u64>, stamp: &str) -> String {
    let size_str = format!("{:>9}", size.map_or_else(|| "-".into(), format_size));
    let date = format_date(stamp);
    let id = crate::display::one_line(&e.id);
    if !output::stdout_color() {
        return format!("{id}  {size_str}  {date:16}  ");
    }
    let colored_id = format!("\x1b[2m{id}\x1b[0m");
    let colored_size = format!("\x1b[1;32m{}\x1b[0m", size_str);
    let colored_date = format!("\x1b[34m{:16}\x1b[0m", date);
    format!("{}  {}  {}  ", colored_id, colored_size, colored_date)
}

/// eza-style long format output: id, size, date, icon+name.
pub fn print_entries_long(entries: &[pikpak::Entry], nerd_font: bool) -> Result<()> {
    print_entries_with_prefix(entries, nerd_font, long_entry_prefix)
}

fn print_entries_with_prefix(
    entries: &[pikpak::Entry],
    nerd_font: bool,
    prefix: impl Fn(&pikpak::Entry) -> String,
) -> Result<()> {
    use crate::{
        display::{fit_name, one_line},
        theme,
    };
    use unicode_width::UnicodeWidthStr;

    let tty = output::stdout_terminal();
    let width = tty.then(output::columns);
    let mut out = String::new();
    for e in entries {
        let cat = theme::categorize(e);
        let icon = theme::cli_icon(cat, nerd_font && tty);
        let meta = prefix(e);
        let name = if let Some(width) = width {
            let left = width.saturating_sub(console::measure_text_width(&meta) + icon.width());
            if left < 16 {
                out.push_str(meta.trim_end());
                out.push_str("\n  ");
                fit_name(&e.name, width.saturating_sub(2 + icon.width()))
            } else {
                out.push_str(&meta);
                fit_name(&e.name, left)
            }
        } else {
            out.push_str(&meta);
            one_line(&e.name).into_owned()
        };
        out.push_str(&theme::cli_colored(&format!("{icon}{name}"), cat));
        out.push('\n');
    }
    Ok(output::write_stdout(out.as_bytes())?)
}

pub fn print_entries_json(entries: &[impl serde::Serialize]) -> Result<()> {
    let mut json = serde_json::to_vec_pretty(entries)?;
    json.push(b'\n');
    Ok(output::write_stdout(&json)?)
}

pub fn format_date(iso: &str) -> String {
    if iso.is_empty() {
        return "-".to_string();
    }
    let stamp = crate::display::one_line(iso);
    stamp
        .get(..16)
        .map_or_else(|| stamp.to_string(), |date| date.replace('T', " "))
}

mod progress;
use progress::LiveLine as Spinner;

pub fn format_size(bytes: u64) -> String {
    const KB: u64 = 1024;
    const MB: u64 = 1024 * KB;
    const GB: u64 = 1024 * MB;
    const TB: u64 = 1024 * GB;

    if bytes >= TB {
        format!("{:.1} TB", bytes as f64 / TB as f64)
    } else if bytes >= GB {
        format!("{:.1} GB", bytes as f64 / GB as f64)
    } else if bytes >= MB {
        format!("{:.1} MB", bytes as f64 / MB as f64)
    } else if bytes >= KB {
        format!("{:.1} KB", bytes as f64 / KB as f64)
    } else {
        format!("{} B", bytes)
    }
}

#[cfg(test)]
mod layout_tests {
    use super::grid;

    #[test]
    fn listings_share_spare_width_between_real_columns() {
        assert_eq!(grid(&[24, 10, 2, 3], 29), (2, vec![24, 3]));
        assert_eq!(grid(&[24, 10, 2, 3], 28), (4, vec![28]));
        assert!(grid(&[2; 48], 400).1.len() <= 6);
        assert_eq!(grid(&[], 60).0, 0);
    }
}
