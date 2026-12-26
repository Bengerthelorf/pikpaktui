mod archive;
#[cfg(test)]
mod behavior_tests;
mod browser;
mod completion;
pub(crate) mod download;
mod download_plan;
mod download_view;
mod draw;
mod find;
mod folder_stats;
mod handler;
mod image_render;
mod incoming_share;
mod library;
mod local_completion;
mod operations;
mod playback;
mod share_views;
mod task_views;
mod thumbnail_placeholder;
mod widgets;

pub use download_view::{DownloadViewMode, NetworkStats};

use crate::config::{AppConfig, TuiConfig};
use crate::pikpak::{Entry, EntryKind, FileInfoResponse, PikPak};
use crate::player::PlayContext;
use crate::theme;
use anyhow::Result;
use crossterm::event::{
    self, DisableMouseCapture, EnableMouseCapture, Event, KeyCode, KeyEventKind, KeyModifiers,
};
use crossterm::execute;
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use ratatui::DefaultTerminal;
use ratatui::layout::{Constraint, Direction, Layout};
use std::cell::{Cell, RefCell};
use std::collections::{HashSet, VecDeque};
use std::io;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use completion::PathInput;
use download::DownloadState;
use local_completion::LocalPathInput;

pub type Credentials = (String, String);

const SPINNER_FRAMES: &[&str] = &["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];

pub fn run(client: PikPak, config: TuiConfig) -> Result<()> {
    run_terminal(App::new_authed(client, config))
}

pub fn run_with_credentials(
    client: PikPak,
    credentials: Option<Credentials>,
    config: TuiConfig,
) -> Result<()> {
    run_terminal(App::new_login(client, credentials, config))
}

fn restore_terminal() {
    let _ = disable_raw_mode();
    let _ = execute!(
        io::stdout(),
        LeaveAlternateScreen,
        DisableMouseCapture,
        event::DisableBracketedPaste
    );
}

/// A capability query reads stdin. In a detached tmux pane there is no
/// terminal to answer it, and a timed-out reader can steal the first key.
/// Respect disabled passthrough rather than enabling it behind the user's back.
fn probe_images(config: &TuiConfig) -> bool {
    if config.current_image_protocol() != crate::config::ImageProtocol::Auto {
        return true;
    }
    if std::env::var("TERM_PROGRAM").as_deref() == Ok("Apple_Terminal")
        || matches!(
            std::env::var("TERM").as_deref(),
            Ok("dumb" | "linux" | "unknown")
        )
    {
        return false;
    }
    if let Ok(pane) = std::env::var("TMUX_PANE") {
        return std::process::Command::new("tmux")
            .args([
                "display-message",
                "-p",
                "-t",
                &pane,
                "#{session_attached} #{allow-passthrough}",
            ])
            .stdin(std::process::Stdio::null())
            .output()
            .is_ok_and(|output| {
                output.status.success()
                    && String::from_utf8_lossy(&output.stdout)
                        .trim()
                        .split_once(' ')
                        .is_some_and(|(attached, passthrough)| {
                            attached != "0" && matches!(passthrough, "on" | "all")
                        })
            });
    }
    true
}

fn run_terminal(mut app: App) -> Result<()> {
    let original_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        restore_terminal();
        original_hook(info);
    }));

    enable_raw_mode()?;
    execute!(io::stdout(), EnterAlternateScreen, EnableMouseCapture)?;
    let backend = ratatui::backend::CrosstermBackend::new(io::stdout());
    let mut terminal = ratatui::Terminal::new(backend)?;
    let res = app.run(&mut terminal);
    restore_terminal();
    res
}

#[derive(Clone)]
enum LoginField {
    Email,
    Password,
}

#[allow(clippy::large_enum_variant)]
enum PreviewState {
    Empty,
    Loading,
    FolderListing(Vec<Entry>),
    FileBasicInfo,
    FileDetailedInfo(FileInfoResponse),
    FileTextPreview {
        name: String,
        lines: Vec<ratatui::text::Line<'static>>,
        size: u64,
        truncated: bool,
    },
    ThumbnailImage {
        image: Arc<image::DynamicImage>,
    },
}

pub(crate) use crate::pikpak::PlayOption;

#[derive(Clone, Copy)]
struct ActionItem {
    key: KeyCode,
    shortcut: &'static str,
    label: &'static str,
}

const NORMAL_ACTIONS: &[ActionItem] = &[
    ActionItem {
        key: KeyCode::Char('Z'),
        shortcut: "Z",
        label: "Browse or extract archive",
    },
    ActionItem {
        key: KeyCode::Char('/'),
        shortcut: "/",
        label: "Search filenames",
    },
    ActionItem {
        key: KeyCode::Char('F'),
        shortcut: "F",
        label: "Browse starred files",
    },
    ActionItem {
        key: KeyCode::Char('H'),
        shortcut: "H",
        label: "Browse recent activity",
    },
    ActionItem {
        key: KeyCode::Char('P'),
        shortcut: "P",
        label: "Browse recently watched",
    },
    ActionItem {
        key: KeyCode::Enter,
        shortcut: "Enter",
        label: "Open folder / play video",
    },
    ActionItem {
        key: KeyCode::Char(' '),
        shortcut: "Space",
        label: "Show file or folder information",
    },
    ActionItem {
        key: KeyCode::Char('p'),
        shortcut: "p",
        label: "Preview selected file",
    },
    ActionItem {
        key: KeyCode::Char('-'),
        shortcut: "-",
        label: "Fewer browser columns",
    },
    ActionItem {
        key: KeyCode::Char('+'),
        shortcut: "+ / =",
        label: "More browser columns",
    },
    ActionItem {
        key: KeyCode::Char('0'),
        shortcut: "0",
        label: "Automatic browser columns",
    },
    ActionItem {
        key: KeyCode::Char('v'),
        shortcut: "v",
        label: "Toggle inline image thumbnails",
    },
    ActionItem {
        key: KeyCode::Char('['),
        shortcut: "[",
        label: "Smaller inline thumbnails",
    },
    ActionItem {
        key: KeyCode::Char(']'),
        shortcut: "]",
        label: "Larger inline thumbnails",
    },
    ActionItem {
        key: KeyCode::Char('w'),
        shortcut: "w",
        label: "Choose playback stream",
    },
    ActionItem {
        key: KeyCode::Char('a'),
        shortcut: "a",
        label: "Add or remove selected item from cart",
    },
    ActionItem {
        key: KeyCode::Char('A'),
        shortcut: "A",
        label: "Open cart",
    },
    ActionItem {
        key: KeyCode::Char('D'),
        shortcut: "D",
        label: "Open downloads",
    },
    ActionItem {
        key: KeyCode::Char('I'),
        shortcut: "I",
        label: "Open a share link",
    },
    ActionItem {
        key: KeyCode::Char('M'),
        shortcut: "M",
        label: "Open my shares",
    },
    ActionItem {
        key: KeyCode::Char('m'),
        shortcut: "m",
        label: "Move selected item",
    },
    ActionItem {
        key: KeyCode::Char('c'),
        shortcut: "c",
        label: "Copy selected item",
    },
    ActionItem {
        key: KeyCode::Char('n'),
        shortcut: "n",
        label: "Rename selected item",
    },
    ActionItem {
        key: KeyCode::Char('d'),
        shortcut: "d",
        label: "Delete selected item",
    },
    ActionItem {
        key: KeyCode::Char('f'),
        shortcut: "f",
        label: "Create folder",
    },
    ActionItem {
        key: KeyCode::Char('s'),
        shortcut: "s",
        label: "Star or unstar selected item",
    },
    ActionItem {
        key: KeyCode::Char('Y'),
        shortcut: "Y",
        label: "Show sharing status of selected item",
    },
    ActionItem {
        key: KeyCode::Char('y'),
        shortcut: "y",
        label: "Copy download link",
    },
    ActionItem {
        key: KeyCode::Char('u'),
        shortcut: "u",
        label: "Upload file or folder",
    },
    ActionItem {
        key: KeyCode::Char('o'),
        shortcut: "o",
        label: "Create cloud download",
    },
    ActionItem {
        key: KeyCode::Char('O'),
        shortcut: "O",
        label: "Open offline tasks",
    },
    ActionItem {
        key: KeyCode::Char('t'),
        shortcut: "t",
        label: "Open trash",
    },
    ActionItem {
        key: KeyCode::Char(','),
        shortcut: ",",
        label: "Open settings",
    },
    ActionItem {
        key: KeyCode::Char('l'),
        shortcut: "l",
        label: "Toggle logs",
    },
    ActionItem {
        key: KeyCode::Char('r'),
        shortcut: "r",
        label: "Refresh current folder",
    },
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AsyncRequestKind {
    Library,
    Info,
    FolderPreview,
    FilePreview,
    OfflineTasks,
    OfflineOp,
    Trash,
    TrashOp,
    MyShares,
    SharePage,
    ShareCreate,
    Play,
    PlayPicker,
    GotoPath,
    ParentListing,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct AsyncRequest {
    id: u64,
    kind: AsyncRequestKind,
    target: String,
    playback_context: Option<PlayContext>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StatusKind {
    Info,
    Warning,
    Error,
}

struct StatusMessage {
    text: String,
    kind: StatusKind,
    expires_at: Instant,
}

enum OpResult {
    Library(AsyncRequest, Result<library::ResultView>),
    CartDownload(Result<download_plan::CartPlan>),
    Browser(browser::BrowserRequest, Result<browser::BrowserPayload>),
    FolderStats(String, folder_stats::ScanResult),
    DriveStats(folder_stats::DriveScanResult),
    FolderIndex(Arc<AtomicBool>, folder_stats::IndexUpdate),
    /// Main-pane folder listing. Folder and request ids prevent a delayed
    /// reply from replacing a newer listing, including A -> B -> A navigation.
    Ls(u64, String, Result<Vec<Entry>>),
    Mutation(operations::MutationReport),
    Info(AsyncRequest, Result<FileInfoResponse>, Option<String>),
    ParentLs(AsyncRequest, Result<Vec<Entry>>),
    PreviewLs(AsyncRequest, Result<Vec<Entry>>),
    PreviewInfo(AsyncRequest, Result<FileInfoResponse>),
    PreviewText(AsyncRequest, Result<PreparedTextPreview>),
    PreviewThumbnail(AsyncRequest, Result<PreparedThumbnail>),
    OfflineTasks(AsyncRequest, Result<crate::pikpak::OfflineListResponse>),
    PlayInfo(AsyncRequest, Result<FileInfoResponse>),
    PlayPickerInfo(AsyncRequest, Result<(FileInfoResponse, Vec<PlayOption>)>),
    TrashList(AsyncRequest, Result<Vec<Entry>>),
    TrashOp(AsyncRequest, Result<String>),
    OfflineOp(AsyncRequest, Result<String>),
    InfoThumbnail(AsyncRequest, Result<image::DynamicImage>),
    GotoPath(AsyncRequest, Result<(String, Vec<(String, String)>)>),
    Quota(Result<crate::pikpak::QuotaInfo>),
    Upload(Result<String>),
    Clipboard(Result<String>),
    ShareCreated(
        AsyncRequest,
        String,
        Result<crate::pikpak::CreateShareResponse>,
    ),
    IncomingSaved(Result<String>),
    SharePage(
        AsyncRequest,
        Option<&'static str>,
        Result<Vec<serde_json::Value>>,
    ),
    MyShares(AsyncRequest, Result<Vec<crate::pikpak::MyShare>>),
    UpdateAvailable(Option<String>),
    /// Folder listing for the move/copy picker; request and folder ids guard
    /// against replies from both older navigation and cancelled dialogs.
    PickerLs(u64, String, Result<Vec<Entry>>),
    /// Tab-completion candidates computed off-thread; `value` is the input
    /// text they were computed for.
    PathCandidates {
        request_id: u64,
        value: String,
        folder_context: String,
        parent: String,
        matches: Vec<String>,
    },
    LoginDone {
        email: String,
        password: String,
        result: std::result::Result<(), String>,
    },
}

#[derive(Default)]
struct PickerState {
    folder_id: String,
    listing_request_id: u64,
    breadcrumb: Vec<(String, String)>,
    entries: Vec<Entry>,
    selected: usize,
    loading: bool,
}

enum InputMode {
    Archive(Box<archive::Archive>),
    SearchInput(library::SearchForm),
    Library(library::Page),
    LibraryPending,
    IncomingShare(Box<incoming_share::IncomingShare>),
    Login {
        field: LoginField,
        email: String,
        password: String,
        error: Option<String>,
        logging_in: bool,
    },
    Normal,
    Find(find::Find),
    ActionMenu {
        selected: usize,
    },
    Rename {
        value: String,
    },
    Mkdir {
        value: String,
    },
    ConfirmDelete,
    ConfirmPermanentDelete {
        value: String,
    },
    MoveInput {
        source: Entry,
        input: PathInput,
    },
    CopyInput {
        source: Entry,
        input: PathInput,
    },
    MovePicker {
        source: Entry,
        picker: PickerState,
    },
    CopyPicker {
        source: Entry,
        picker: PickerState,
    },
    CartView,
    CartMoveInput {
        input: PathInput,
    },
    CartCopyInput {
        input: PathInput,
    },
    CartMovePicker {
        picker: PickerState,
    },
    CartCopyPicker {
        picker: PickerState,
    },
    ConfirmCartDelete,
    DownloadInput {
        input: LocalPathInput,
    },
    UploadInput {
        input: LocalPathInput,
    },
    DownloadView,
    UploadView,
    OfflineInput {
        value: String,
    },
    OfflineTasksView {
        tasks: Vec<crate::pikpak::OfflineTask>,
        selected: usize,
    },
    InfoLoading,
    InfoView {
        request_id: u64,
        target_id: String,
        info: FileInfoResponse,
        image: Option<Arc<image::DynamicImage>>,
        has_thumbnail: bool,
    },
    InfoFolderView {
        name: String,
        entries: Vec<Entry>,
    },
    TextPreviewView {
        name: String,
        lines: Vec<ratatui::text::Line<'static>>,
        truncated: bool,
        scroll: usize,
    },
    ConfirmPlay {
        dialog: playback::PlaybackDialog,
    },
    PlayPicker {
        name: String,
        context: PlayContext,
        medias: Vec<PlayOption>,
        selected: usize,
    },
    PlayerInput {
        value: String,
        pending_url: String,
        context: PlayContext,
    },
    TrashView {
        entries: Vec<Entry>,
        selected: usize,
        expanded: bool,
    },
    SharePrompt {
        grouped: bool,
        days: String,
    },
    ShareEdit {
        field: share_views::ShareField,
        value: String,
    },
    SharePage {
        page: share_views::SharePage,
        rows: Vec<serde_json::Value>,
        selected: usize,
        marked: std::collections::BTreeSet<usize>,
    },
    ShareCreatedView {
        shares: Vec<(String, String, String)>, // (title, url, pass_code)
    },
    MySharesView {
        shares: Vec<crate::pikpak::MyShare>,
        selected: usize,
        confirm_delete: Option<String>, // share_id pending delete confirmation
    },
    ConfirmQuit,
    GotoPath {
        query: String,
    },
    Settings {
        selected: usize,
        editing: bool,
        draft: TuiConfig,
        modified: bool,
    },
    ConfirmDiscardSettings {
        selected: usize,
        draft: TuiConfig,
    },
    CustomColorSettings {
        selected: usize,
        draft: TuiConfig,
        modified: bool,
        editing_rgb: bool,
        rgb_input: String,
        rgb_component: usize, // 0=R, 1=G, 2=B
    },
    ImageProtocolSettings {
        selected: usize,
        draft: TuiConfig,
        modified: bool,
        current_terminal: String,
        terminals: Vec<String>,
    },
}

struct App {
    browser: browser::BrowserState,
    folder_stats: folder_stats::FolderStatsState,
    settings_number_input: String,
    client: Arc<PikPak>,
    config: TuiConfig,
    current_folder_id: String,
    main_listing_request_id: u64,
    main_listing_loading: bool,
    main_listing_error: Option<String>,
    async_request_generation: u64,
    modal_request: Option<AsyncRequest>,
    offline_refresh_at: Option<Instant>,
    offline_selected_id: Option<String>,
    preview_request: Option<AsyncRequest>,
    parent_listing_request: Option<AsyncRequest>,
    path_completion_in_flight: Option<u64>,
    breadcrumb: Vec<(String, String)>,
    entries: Vec<Entry>,
    selected: usize,
    logs: VecDeque<String>,
    status_message: Option<StatusMessage>,
    input: InputMode,
    cursor_visible: bool,
    /// UTF-8 byte offset for the active text field. `usize::MAX` means end.
    text_cursor: usize,
    last_blink: Instant,
    loading: bool,
    spinner_idx: usize,
    last_spinner: Instant,
    show_help_sheet: bool,
    help_scroll: usize,
    help_scroll_max: Cell<usize>,
    result_rx: Receiver<OpResult>,
    result_tx: Sender<OpResult>,
    parent_entries: Vec<Entry>,
    parent_selected: usize,
    preview_state: PreviewState,
    preview_target_id: Option<String>,
    preview_target_name: Option<String>,
    show_logs_overlay: bool,
    last_cursor_move: Instant,
    cart: Vec<Entry>,
    cart_ids: HashSet<String>,
    cart_mutation_in_flight: bool,
    file_mutations_pending: usize,
    background_writes: Arc<std::sync::atomic::AtomicUsize>,
    cart_selected: usize,
    download_state: DownloadState,
    active_upload: Option<Arc<crate::pikpak::UploadControl>>,
    download_view_mode: DownloadViewMode,
    network_stats: NetworkStats,
    last_network_update: Instant,
    current_pane_area: Cell<ratatui::layout::Rect>,
    parent_pane_area: Cell<ratatui::layout::Rect>,
    preview_pane_area: Cell<ratatui::layout::Rect>,
    scroll_offset: Cell<usize>,
    parent_scroll_offset: Cell<usize>,
    list_area_height: Cell<u16>,
    last_click_time: Instant,
    last_click_pos: (u16, u16),
    preview_scroll: usize,
    text_preview_page: Cell<usize>,
    /// `None` = auto-follow bottom; `Some(y)` = pinned at absolute scroll-from-top offset
    logs_scroll: Option<usize>,
    logs_overlay_area: Cell<ratatui::layout::Rect>,
    settings_area: Cell<ratatui::layout::Rect>,
    play_quality_area: Cell<ratatui::layout::Rect>,
    mouse_list_area: Cell<ratatui::layout::Rect>,
    mouse_list_first_row: Cell<u16>,
    mouse_list_offset: Cell<usize>,
    mouse_list_visible: Cell<usize>,
    trash_entries: Vec<Entry>,
    trash_selected: usize,
    trash_expanded: bool,
    loading_label: Option<String>,
    quota_used: Option<u64>,
    quota_limit: Option<u64>,
    share_creations_pending: usize,
    update_available: Option<String>,
    /// Terminal image-protocol picker, queried once at startup. Querying reads
    /// stdin, so it must NOT happen during draw — that races with key input.
    image_picker: Option<ratatui_image::picker::Picker>,
    image_render_cache: RefCell<image_render::RenderCache>,
}

impl App {
    fn new_authed(client: PikPak, config: TuiConfig) -> Self {
        let (tx, rx) = mpsc::channel();
        let mut dl_state = DownloadState::new(config.download_jobs);
        dl_state.load_tasks(download::load_download_state());
        let mut app = Self {
            browser: browser::BrowserState::default(),
            folder_stats: folder_stats::FolderStatsState::default(),
            settings_number_input: String::new(),
            client: Arc::new(client),
            config,
            current_folder_id: String::new(),
            main_listing_request_id: 0,
            main_listing_loading: false,
            main_listing_error: None,
            async_request_generation: 0,
            modal_request: None,
            offline_refresh_at: None,
            offline_selected_id: None,
            preview_request: None,
            parent_listing_request: None,
            path_completion_in_flight: None,
            breadcrumb: Vec::new(),
            entries: Vec::new(),
            selected: 0,
            logs: VecDeque::new(),
            status_message: None,
            input: InputMode::Normal,
            cursor_visible: true,
            text_cursor: usize::MAX,
            last_blink: Instant::now(),
            loading: false,
            spinner_idx: 0,
            last_spinner: Instant::now(),
            show_help_sheet: false,
            help_scroll: 0,
            help_scroll_max: Cell::new(0),
            result_rx: rx,
            result_tx: tx,
            parent_entries: Vec::new(),
            parent_selected: 0,
            preview_state: PreviewState::Empty,
            preview_target_id: None,
            preview_target_name: None,
            show_logs_overlay: false,
            last_cursor_move: Instant::now(),
            cart: Vec::new(),
            cart_ids: HashSet::new(),
            cart_mutation_in_flight: false,
            file_mutations_pending: 0,
            background_writes: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
            cart_selected: 0,
            download_state: dl_state,
            active_upload: None,
            download_view_mode: DownloadViewMode::Collapsed,
            network_stats: NetworkStats::new(),
            last_network_update: Instant::now(),
            current_pane_area: Cell::new(ratatui::layout::Rect::default()),
            parent_pane_area: Cell::new(ratatui::layout::Rect::default()),
            preview_pane_area: Cell::new(ratatui::layout::Rect::default()),
            scroll_offset: Cell::new(0),
            parent_scroll_offset: Cell::new(0),
            list_area_height: Cell::new(0),
            last_click_time: Instant::now(),
            last_click_pos: (0, 0),
            preview_scroll: 0,
            text_preview_page: Cell::new(1),
            logs_scroll: None,
            logs_overlay_area: Cell::new(ratatui::layout::Rect::default()),
            settings_area: Cell::new(ratatui::layout::Rect::default()),
            play_quality_area: Cell::new(ratatui::layout::Rect::default()),
            mouse_list_area: Cell::new(ratatui::layout::Rect::default()),
            mouse_list_first_row: Cell::new(0),
            mouse_list_offset: Cell::new(0),
            mouse_list_visible: Cell::new(0),
            trash_entries: Vec::new(),
            trash_selected: 0,
            trash_expanded: false,
            loading_label: None,
            quota_used: None,
            quota_limit: None,
            share_creations_pending: 0,
            update_available: None,
            image_picker: None,
            image_render_cache: RefCell::default(),
        };
        app.refresh();
        app.check_for_update_async();
        app
    }

    fn new_login(client: PikPak, credentials: Option<Credentials>, config: TuiConfig) -> Self {
        let input = match credentials {
            Some((email, password)) => InputMode::Login {
                field: LoginField::Email,
                email,
                password,
                error: None,
                logging_in: true,
            },
            None => InputMode::Login {
                field: LoginField::Email,
                email: String::new(),
                password: String::new(),
                error: None,
                logging_in: false,
            },
        };

        let (tx, rx) = mpsc::channel();
        let download_jobs = config.download_jobs;
        Self {
            browser: browser::BrowserState::default(),
            folder_stats: folder_stats::FolderStatsState::default(),
            settings_number_input: String::new(),
            client: Arc::new(client),
            config,
            current_folder_id: String::new(),
            main_listing_request_id: 0,
            main_listing_loading: false,
            main_listing_error: None,
            async_request_generation: 0,
            modal_request: None,
            offline_refresh_at: None,
            offline_selected_id: None,
            preview_request: None,
            parent_listing_request: None,
            path_completion_in_flight: None,
            breadcrumb: Vec::new(),
            entries: Vec::new(),
            selected: 0,
            logs: VecDeque::new(),
            status_message: None,
            input,
            cursor_visible: true,
            text_cursor: usize::MAX,
            last_blink: Instant::now(),
            loading: false,
            spinner_idx: 0,
            last_spinner: Instant::now(),
            show_help_sheet: false,
            help_scroll: 0,
            help_scroll_max: Cell::new(0),
            result_rx: rx,
            result_tx: tx,
            parent_entries: Vec::new(),
            parent_selected: 0,
            preview_state: PreviewState::Empty,
            preview_target_id: None,
            preview_target_name: None,
            show_logs_overlay: false,
            last_cursor_move: Instant::now(),
            cart: Vec::new(),
            cart_ids: HashSet::new(),
            cart_mutation_in_flight: false,
            file_mutations_pending: 0,
            background_writes: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
            cart_selected: 0,
            download_state: DownloadState::new(download_jobs),
            active_upload: None,
            download_view_mode: DownloadViewMode::Collapsed,
            network_stats: NetworkStats::new(),
            last_network_update: Instant::now(),
            current_pane_area: Cell::new(ratatui::layout::Rect::default()),
            parent_pane_area: Cell::new(ratatui::layout::Rect::default()),
            preview_pane_area: Cell::new(ratatui::layout::Rect::default()),
            scroll_offset: Cell::new(0),
            parent_scroll_offset: Cell::new(0),
            list_area_height: Cell::new(0),
            last_click_time: Instant::now(),
            last_click_pos: (0, 0),
            preview_scroll: 0,
            text_preview_page: Cell::new(1),
            logs_scroll: None,
            logs_overlay_area: Cell::new(ratatui::layout::Rect::default()),
            settings_area: Cell::new(ratatui::layout::Rect::default()),
            play_quality_area: Cell::new(ratatui::layout::Rect::default()),
            mouse_list_area: Cell::new(ratatui::layout::Rect::default()),
            mouse_list_first_row: Cell::new(0),
            mouse_list_offset: Cell::new(0),
            mouse_list_visible: Cell::new(0),
            trash_entries: Vec::new(),
            trash_selected: 0,
            trash_expanded: false,
            loading_label: None,
            quota_used: None,
            quota_limit: None,
            share_creations_pending: 0,
            update_available: None,
            image_picker: None,
            image_render_cache: RefCell::default(),
        }
    }

    fn copy_to_clipboard(&self, url: String) {
        let tx = self.result_tx.clone();
        std::thread::spawn(move || {
            let result = handler::write_clipboard(&url).map(|()| url);
            let _ = tx.send(OpResult::Clipboard(result));
        });
    }

    fn has_active_work(&self) -> bool {
        self.download_state.has_active()
            || !self.download_state.active_ids.is_empty()
            || self.active_upload.is_some()
            || self.file_mutations_pending > 0
            || self
                .background_writes
                .load(std::sync::atomic::Ordering::Relaxed)
                > 0
    }

    fn run(&mut self, terminal: &mut DefaultTerminal) -> Result<()> {
        if let InputMode::Login {
            logging_in: true,
            ref email,
            ref password,
            ..
        } = self.input
        {
            let email = email.clone();
            let password = password.clone();
            self.attempt_login(&email, &password);
        }

        // Query the terminal's image protocol and font size ONCE, before the
        // input loop. Doing it during draw reads stdin every frame and steals
        // keypresses — a race with event::read().
        if probe_images(&self.config) {
            self.image_picker = ratatui_image::picker::Picker::from_query_stdio().ok();
        }

        let tmux = std::env::var_os("TMUX").is_some();
        let mut redraw = true;
        let mut wait_for_cursor = false;
        let mut bracketed_paste = false;
        loop {
            if self.last_blink.elapsed() >= Duration::from_millis(500) {
                self.cursor_visible = !self.cursor_visible;
                self.last_blink = Instant::now();
                redraw |= matches!(self.input, InputMode::Find(_));
            }
            if self.last_spinner.elapsed() >= Duration::from_millis(80) {
                self.spinner_idx = (self.spinner_idx + 1) % SPINNER_FRAMES.len();
                self.last_spinner = Instant::now();
            }
            redraw |= self.poll_results();
            self.schedule_offline_refresh();
            if self
                .status_message
                .as_ref()
                .is_some_and(|s| s.expires_at < Instant::now())
            {
                self.status_message = None;
                redraw = true;
            }
            // Keep polling workers, but leave the screen alone when the
            // browser is idle. A settled cursor triggers one preview pass.
            if redraw || self.browser_animating() || (wait_for_cursor && self.cursor_settled()) {
                terminal.draw(|f| {
                    self.draw(f);
                    if tmux {
                        draw::protect_tmux_emoji_cells(f.buffer_mut());
                    }
                })?;
                wait_for_cursor = !self.cursor_settled();
                self.schedule_browser_loads();
                redraw = false;
            }

            // Consume a bounded burst before redrawing. Rendering every single
            // repeat/wheel event made queued input lag behind image encoding.
            let mut input_started = Instant::now();
            let mut quit = false;
            for index in 0..64 {
                let want_paste = matches!(
                    self.input,
                    InputMode::OfflineInput { .. } | InputMode::Find(_)
                );
                if want_paste != bracketed_paste {
                    if want_paste {
                        execute!(io::stdout(), event::EnableBracketedPaste)?;
                    } else {
                        execute!(io::stdout(), event::DisableBracketedPaste)?;
                    }
                    bracketed_paste = want_paste;
                }
                if !event::poll(if index == 0 {
                    Duration::from_millis(50)
                } else {
                    Duration::ZERO
                })? {
                    break;
                }
                if index == 0 {
                    input_started = Instant::now();
                }
                match event::read()? {
                    Event::Resize(..) => {
                        // draw() re-reads the actual size. Refresh hit boxes
                        // before accepting a mouse click in the new layout.
                        redraw = true;
                        break;
                    }
                    Event::Paste(text) => {
                        if let InputMode::OfflineInput { value }
                        | InputMode::Find(find::Find { query: value, .. }) = &mut self.input
                        {
                            let mut pos = self.text_cursor.min(value.len());
                            while !value.is_char_boundary(pos) {
                                pos -= 1;
                            }
                            let flat: String = text
                                .chars()
                                .map(|c| if c.is_whitespace() { ' ' } else { c })
                                .filter(|c| !c.is_control())
                                .collect();
                            value.insert_str(pos, &flat);
                            self.text_cursor = pos + flat.len();
                            self.refresh_find();
                            redraw = true;
                        }
                    }
                    Event::Key(key) => {
                        if key.kind != KeyEventKind::Press {
                            continue;
                        }
                        redraw = true;
                        self.cursor_visible = true;
                        self.last_blink = Instant::now();
                        if self.handle_key(key.code, key.modifiers)? {
                            quit = true;
                            break;
                        }
                    }
                    Event::Mouse(mouse) if mouse.kind != event::MouseEventKind::Moved => {
                        redraw = true;
                        self.handle_mouse(mouse);
                    }
                    Event::FocusGained => redraw = true,
                    _ => {}
                }
                if input_started.elapsed() >= Duration::from_millis(8) {
                    break;
                }
            }
            if quit {
                break;
            }
        }
        download::save_download_state(&self.download_state.tasks);
        Ok(())
    }

    fn poll_results(&mut self) -> bool {
        let mut changed = false;
        if let InputMode::Archive(page) = &mut self.input {
            page.poll(&self.client);
        }
        if let InputMode::IncomingShare(share) = &mut self.input {
            share.poll();
        }
        if let InputMode::UploadInput { input } | InputMode::DownloadInput { input } =
            &mut self.input
        {
            input.poll_candidates();
        }
        let started = Instant::now();
        for _ in 0..32 {
            if started.elapsed() >= Duration::from_millis(4) {
                break;
            }
            let Ok(result) = self.result_rx.try_recv() else {
                break;
            };
            changed = true;
            match result {
                OpResult::IncomingSaved(result) => match result {
                    Ok(msg) => {
                        self.push_log(msg);
                        self.refresh();
                    }
                    Err(error) => {
                        if self.report_mutation_error("Save share", &error) {
                            self.refresh();
                        }
                    }
                },
                OpResult::Browser(request, result) => self.apply_browser_result(request, result),
                OpResult::FolderStats(id, result) => {
                    if self.folder_stats.finish(id, result) {
                        self.folder_stats.mark_sort_dirty();
                    }
                }
                OpResult::DriveStats(result) => {
                    if self.folder_stats.finish_drive(result, &self.entries) {
                        self.resort_folder_stats();
                    }
                }
                OpResult::FolderIndex(token, update) => self.apply_folder_index(&token, update),
                OpResult::Ls(request_id, requested_folder_id, Ok(mut entries)) => {
                    if !folder_listing_matches(
                        &self.current_folder_id,
                        self.main_listing_request_id,
                        requested_folder_id.as_str(),
                        request_id,
                    ) {
                        continue;
                    }
                    self.main_listing_loading = false;
                    self.main_listing_error = None;
                    self.finish_background_loading();
                    if self.config.folder_stats {
                        self.folder_stats.restore(&entries);
                    }
                    self.folder_stats.sort_listing(&mut entries, &self.config);
                    // Keep the cursor on the same entry across a refresh — a
                    // re-sort or insert/delete shifts indices, so a fixed index
                    // would jump to a different file. Fall back to a clamp.
                    let prev_id = self.entries.get(self.selected).map(|e| e.id.clone());
                    let restored_id = self
                        .browser
                        .take_restored_selection(&self.current_folder_id);
                    let prev_id = prev_id.or(restored_id);
                    self.entries = entries;
                    self.selected = prev_id
                        .and_then(|id| self.entries.iter().position(|e| e.id == id))
                        .unwrap_or_else(|| self.selected.min(self.entries.len().saturating_sub(1)));
                    self.refresh_find();
                    self.cache_main_directory();
                    self.record_log(format!("Refreshed {}", self.current_path_display()));
                    self.on_cursor_move();
                }
                OpResult::Ls(request_id, requested_folder_id, Err(e)) => {
                    if !folder_listing_matches(
                        &self.current_folder_id,
                        self.main_listing_request_id,
                        requested_folder_id.as_str(),
                        request_id,
                    ) {
                        continue;
                    }
                    self.main_listing_loading = false;
                    self.main_listing_error = Some(format!("Listing failed: {e:#}"));
                    self.finish_background_loading();
                    self.push_log(format!("Refresh failed: {e:#}"));
                }
                OpResult::Mutation(report) => {
                    if self.record_mutation_result(report) {
                        self.refresh();
                    }
                }
                OpResult::Info(request, Ok(info), thumb_fallback) => {
                    if !self.modal_request_matches(&request)
                        || !matches!(self.input, InputMode::InfoLoading)
                    {
                        continue;
                    }
                    self.finish_loading();
                    let thumb_url = info
                        .thumbnail_link
                        .clone()
                        .filter(|u| !u.is_empty())
                        .or_else(|| thumb_fallback.filter(|u| !u.is_empty()));
                    let has_thumbnail = thumb_url.is_some();
                    self.input = InputMode::InfoView {
                        request_id: request.id,
                        target_id: request.target.clone(),
                        info,
                        image: None,
                        has_thumbnail,
                    };
                    if let Some(url) = thumb_url {
                        let thumbnail_request = request.clone();
                        self.spawn_thumbnail_fetch(url, move |result| {
                            OpResult::InfoThumbnail(thumbnail_request, result)
                        });
                    } else {
                        self.modal_request = None;
                    }
                }
                OpResult::Info(request, Err(e), _) => {
                    if !self.modal_request_matches(&request)
                        || !matches!(self.input, InputMode::InfoLoading)
                    {
                        continue;
                    }
                    self.modal_request = None;
                    self.finish_loading();
                    self.input = InputMode::Normal;
                    self.push_log(format!("File info failed: {e:#}"));
                }
                OpResult::ParentLs(request, Ok(mut entries)) => {
                    let expected = self.breadcrumb.last().map(|(id, _)| id.as_str());
                    if self.parent_listing_request.as_ref() == Some(&request)
                        && expected == Some(request.target.as_str())
                    {
                        self.parent_listing_request = None;
                        self.folder_stats.sort_listing(&mut entries, &self.config);
                        self.parent_entries = entries;
                        if let Some(pos) = self
                            .parent_entries
                            .iter()
                            .position(|e| e.id == self.current_folder_id)
                        {
                            self.parent_selected = pos;
                        }
                        self.cache_parent_directory();
                    }
                }
                OpResult::ParentLs(request, Err(e)) => {
                    let expected = self.breadcrumb.last().map(|(id, _)| id.as_str());
                    if self.parent_listing_request.as_ref() == Some(&request)
                        && expected == Some(request.target.as_str())
                    {
                        self.parent_listing_request = None;
                        self.push_log(format!("Parent listing failed: {e:#}"));
                    }
                }
                OpResult::PreviewLs(request, Ok(mut children)) => {
                    let is_modal = self.modal_request_matches(&request)
                        && matches!(self.input, InputMode::InfoLoading);
                    let is_preview = self.preview_request_matches(&request);
                    if !is_modal && !is_preview {
                        continue;
                    }
                    self.folder_stats.sort_listing(&mut children, &self.config);
                    self.browser
                        .cache_directory(request.target.clone(), children.clone());
                    if is_modal {
                        self.modal_request = None;
                        self.finish_loading();
                        let name = self.preview_target_name.take().unwrap_or_default();
                        self.preview_state = PreviewState::FolderListing(children.clone());
                        self.preview_target_id = Some(request.target);
                        self.input = InputMode::InfoFolderView {
                            name,
                            entries: children,
                        };
                    } else {
                        self.preview_request = None;
                        self.preview_state = PreviewState::FolderListing(children);
                    }
                }
                OpResult::PreviewLs(request, Err(e)) => {
                    let is_modal = self.modal_request_matches(&request)
                        && matches!(self.input, InputMode::InfoLoading);
                    let is_preview = self.preview_request_matches(&request);
                    if !is_modal && !is_preview {
                        continue;
                    }
                    if is_modal {
                        self.modal_request = None;
                        self.finish_loading();
                        self.input = InputMode::Normal;
                    } else {
                        self.preview_request = None;
                        self.preview_state = PreviewState::Empty;
                    }
                    self.push_log(format!("Folder listing failed: {e:#}"));
                }
                OpResult::PreviewInfo(request, Ok(info)) => {
                    if !self.preview_request_matches(&request) {
                        continue;
                    }
                    self.preview_request = None;
                    self.preview_state = PreviewState::FileDetailedInfo(info);
                }
                OpResult::PreviewInfo(request, Err(e)) => {
                    if !self.preview_request_matches(&request) {
                        continue;
                    }
                    self.preview_request = None;
                    self.preview_state = PreviewState::Empty;
                    self.push_log(format!("Preview info failed: {e:#}"));
                }
                OpResult::PreviewText(
                    request,
                    Ok(PreparedTextPreview {
                        name,
                        lines,
                        size,
                        truncated,
                    }),
                ) => {
                    let is_modal = self.modal_request_matches(&request)
                        && matches!(self.input, InputMode::InfoLoading);
                    let is_preview = self.preview_request_matches(&request);
                    if !is_modal && !is_preview {
                        continue;
                    }
                    if is_modal {
                        self.modal_request = None;
                        self.finish_loading();
                        self.input = InputMode::TextPreviewView {
                            name: name.clone(),
                            lines: lines.clone(),
                            truncated,
                            scroll: 0,
                        };
                        self.preview_state = PreviewState::FileTextPreview {
                            name,
                            lines,
                            size,
                            truncated,
                        };
                        self.preview_target_id = Some(request.target);
                    } else {
                        self.preview_request = None;
                        self.preview_state = PreviewState::FileTextPreview {
                            name,
                            lines,
                            size,
                            truncated,
                        };
                    }
                }
                OpResult::PreviewText(request, Err(e)) => {
                    let is_modal = self.modal_request_matches(&request)
                        && matches!(self.input, InputMode::InfoLoading);
                    let is_preview = self.preview_request_matches(&request);
                    if !is_modal && !is_preview {
                        continue;
                    }
                    if is_modal {
                        self.modal_request = None;
                        self.finish_loading();
                        self.input = InputMode::Normal;
                    } else {
                        self.preview_request = None;
                        self.preview_state = PreviewState::FileBasicInfo;
                    }
                    self.push_log(format!("Text preview failed: {e:#}"));
                }
                OpResult::PreviewThumbnail(request, Ok(image)) => {
                    if !self.preview_request_matches(&request) {
                        continue;
                    }
                    self.preview_request = None;
                    self.browser
                        .failed
                        .remove(&browser::LoadKey::File(request.target.clone()));
                    self.browser.file_previews.insert(
                        request.target.clone(),
                        browser::Cached {
                            value: PreviewState::ThumbnailImage {
                                image: Arc::clone(&image.preview),
                            },
                            touched: Instant::now(),
                        },
                    );
                    if let Some(entry) = self.current_entry()
                        && let Some(url) = browser::inline_thumbnail_url(entry).map(str::to_owned)
                    {
                        self.browser
                            .failed
                            .remove(&browser::LoadKey::InlineImage(url.clone()));
                        self.browser.inline_images.insert(
                            url.clone(),
                            browser::Cached {
                                value: Arc::clone(&image.inline),
                                touched: Instant::now(),
                            },
                        );
                        self.browser.thumbnail_previews.insert(
                            url,
                            browser::Cached {
                                value: PreviewState::ThumbnailImage {
                                    image: Arc::clone(&image.preview),
                                },
                                touched: Instant::now(),
                            },
                        );
                    }
                    self.preview_state = PreviewState::ThumbnailImage {
                        image: image.preview,
                    };
                }
                OpResult::PreviewThumbnail(request, Err(e)) => {
                    if !self.preview_request_matches(&request) {
                        continue;
                    }
                    self.preview_request = None;
                    self.preview_state = PreviewState::FileBasicInfo;
                    self.push_log(format!("Thumbnail preview failed: {e:#}"));
                }
                OpResult::OfflineTasks(request, result) => {
                    self.apply_offline_tasks(request, result)
                }
                OpResult::PlayInfo(request, Ok(info)) => {
                    if !self.modal_request_matches(&request)
                        || !matches!(self.input, InputMode::Normal)
                    {
                        continue;
                    }
                    self.modal_request = None;
                    self.finish_loading();
                    let medias = info.play_options();
                    if medias.is_empty() {
                        self.push_log(
                            "No playback streams available; refresh file details to retry".into(),
                        );
                    } else {
                        self.input = InputMode::ConfirmPlay {
                            dialog: playback::PlaybackDialog::new(
                                request.playback_context.unwrap_or(PlayContext {
                                    name: info.name,
                                    path: String::new(),
                                    id: request.target,
                                    owner: None,
                                }),
                                medias,
                                self.config.playback_quality,
                            ),
                        };
                    }
                }
                OpResult::PlayInfo(request, Err(e)) => {
                    if !self.modal_request_matches(&request)
                        || !matches!(self.input, InputMode::Normal)
                    {
                        continue;
                    }
                    self.modal_request = None;
                    self.finish_loading();
                    self.push_log(format!("Play info failed: {e:#}"));
                }
                OpResult::PlayPickerInfo(request, Ok((info, medias))) => {
                    if !self.modal_request_matches(&request)
                        || !matches!(self.input, InputMode::Normal)
                    {
                        continue;
                    }
                    self.modal_request = None;
                    self.finish_loading();
                    if medias.is_empty() {
                        self.push_log("No playback streams available".into());
                    } else {
                        let first_avail = PlayOption::preferred_index(
                            &medias,
                            self.config.playback_quality.height(),
                        )
                        .unwrap_or(0);
                        self.input = InputMode::PlayPicker {
                            name: request
                                .playback_context
                                .as_ref()
                                .map_or_else(|| info.name.clone(), |c| c.name.clone()),
                            context: request.playback_context.unwrap_or(PlayContext {
                                name: info.name,
                                path: String::new(),
                                id: request.target,
                                owner: None,
                            }),
                            medias,
                            selected: first_avail,
                        };
                    }
                }
                OpResult::PlayPickerInfo(request, Err(e)) => {
                    if !self.modal_request_matches(&request)
                        || !matches!(self.input, InputMode::Normal)
                    {
                        continue;
                    }
                    self.modal_request = None;
                    self.finish_loading();
                    self.push_log(format!("Play picker info failed: {e:#}"));
                }
                OpResult::TrashList(request, result) => self.apply_trash_list(request, result),
                OpResult::TrashOp(request, result) => {
                    self.apply_task_operation(request, result, true)
                }
                OpResult::OfflineOp(request, result) => {
                    self.apply_task_operation(request, result, false)
                }
                OpResult::InfoThumbnail(request, Ok(img)) => {
                    if !self.modal_request_matches(&request) {
                        continue;
                    }
                    let InputMode::InfoView {
                        request_id,
                        target_id,
                        image,
                        ..
                    } = &mut self.input
                    else {
                        continue;
                    };
                    if *request_id != request.id || target_id != &request.target {
                        continue;
                    }
                    *image = Some(Arc::new(img));
                    self.modal_request = None;
                }
                OpResult::InfoThumbnail(request, Err(e)) => {
                    if !self.modal_request_matches(&request) {
                        continue;
                    }
                    let matches_view = matches!(
                        &self.input,
                        InputMode::InfoView {
                            request_id,
                            target_id,
                            ..
                        } if *request_id == request.id && target_id == &request.target
                    );
                    if !matches_view {
                        continue;
                    }
                    self.modal_request = None;
                    self.push_log(format!("Info thumbnail failed: {e:#}"));
                }
                OpResult::GotoPath(request, Ok((folder_id, new_breadcrumb))) => {
                    if !self.modal_request_matches(&request)
                        || !matches!(self.input, InputMode::Normal)
                    {
                        continue;
                    }
                    self.modal_request = None;
                    self.finish_loading();
                    self.jump_to_folder(folder_id, new_breadcrumb);
                }
                OpResult::GotoPath(request, Err(e)) => {
                    if !self.modal_request_matches(&request)
                        || !matches!(self.input, InputMode::Normal)
                    {
                        continue;
                    }
                    self.modal_request = None;
                    self.finish_loading();
                    self.push_log(format!("Go to path failed: {e:#}"));
                }
                OpResult::Library(request, result) => {
                    if let Ok(library::ResultView::Submitted(page)) = &result {
                        for row in &page.rows {
                            self.push_log(row.label.clone());
                        }
                        self.request_main_listing(self.current_folder_id.clone());
                    }
                    if !self.modal_request_matches(&request)
                        || !matches!(self.input, InputMode::LibraryPending)
                    {
                        continue;
                    }
                    self.modal_request = None;
                    self.finish_loading();
                    match result {
                        Ok(
                            library::ResultView::Page(page) | library::ResultView::Submitted(page),
                        ) => self.input = InputMode::Library(page),
                        Ok(library::ResultView::Location(folder, crumbs, selected)) => {
                            self.input = InputMode::Normal;
                            self.browser.select_on_load(folder.clone(), selected);
                            self.jump_to_folder(folder, crumbs);
                        }
                        Err(e) => {
                            self.input = InputMode::Normal;
                            self.push_log(format!("{e:#}"));
                        }
                    }
                }
                OpResult::Quota(Ok(info)) => {
                    if let Some(detail) = info.quota {
                        self.quota_used = detail.usage.as_deref().and_then(|s| s.parse().ok());
                        self.quota_limit = detail.limit.as_deref().and_then(|s| s.parse().ok());
                    }
                }
                OpResult::Quota(Err(e)) => {
                    self.push_log(format!("Quota fetch failed: {e:#}"));
                }
                OpResult::CartDownload(result) => self.finish_cart_download(result),
                OpResult::Upload(Ok(msg)) => {
                    self.active_upload = None;
                    if matches!(self.input, InputMode::UploadView) {
                        self.input = InputMode::Normal;
                    }
                    self.push_log(msg);
                    self.refresh();
                }
                OpResult::Upload(Err(e)) => {
                    self.active_upload = None;
                    if matches!(self.input, InputMode::UploadView) {
                        self.input = InputMode::Normal;
                    }
                    self.report_mutation_error("Upload", &e);
                    // A cancelled/failed folder may already contain completed
                    // files or an accepted upload initialization.
                    self.refresh();
                }
                OpResult::ShareCreated(request, title, result) => {
                    if let Some(url) = self.record_share_created(request, title, result) {
                        self.copy_to_clipboard(url);
                    }
                }
                OpResult::Clipboard(result) => match result {
                    Ok(url) => self.push_log(format!("Copied URL: {url}")),
                    Err(error) => self.push_log(format!("Clipboard failed: {error:#}")),
                },
                OpResult::SharePage(request, notice, result) => {
                    self.apply_share_page(request, notice, result)
                }
                OpResult::MyShares(request, result) => self.apply_my_shares(request, result),
                OpResult::UpdateAvailable(Some(version)) => {
                    self.push_log(format!(
                        "Update available: v{} → v{} (run `pikpaktui update`)",
                        env!("CARGO_PKG_VERSION"),
                        version
                    ));
                    self.update_available = Some(version);
                }
                OpResult::UpdateAvailable(None) => {}
                OpResult::PickerLs(request_id, folder_id, result) => {
                    let picker = match &mut self.input {
                        InputMode::MovePicker { picker, .. }
                        | InputMode::CopyPicker { picker, .. }
                        | InputMode::CartMovePicker { picker }
                        | InputMode::CartCopyPicker { picker } => Some(picker),
                        _ => None,
                    };
                    let mut log = None;
                    if let Some(p) = picker
                        && p.folder_id == folder_id
                        && p.listing_request_id == request_id
                    {
                        match result {
                            Ok(mut entries) => {
                                self.folder_stats.sort_listing(&mut entries, &self.config);
                                p.entries = entries;
                            }
                            Err(e) => log = Some(format!("Picker load failed: {e:#}")),
                        }
                        p.loading = false;
                    }
                    if let Some(msg) = log {
                        self.push_log(msg);
                    }
                }
                OpResult::PathCandidates {
                    request_id,
                    value,
                    folder_context,
                    parent,
                    matches,
                } => {
                    if self.path_completion_in_flight != Some(request_id) {
                        continue;
                    }
                    self.path_completion_in_flight = None;
                    let current_folder_id = self.current_folder_id.clone();
                    let input = match &mut self.input {
                        InputMode::MoveInput { input, .. }
                        | InputMode::CopyInput { input, .. }
                        | InputMode::CartMoveInput { input }
                        | InputMode::CartCopyInput { input } => Some(input),
                        _ => None,
                    };
                    // Request identity protects a newly opened dialog from an
                    // old dialog's response; value and folder protect edits
                    // and navigation within the same dialog.
                    if let Some(inp) = input
                        && completion::path_candidate_result_matches(
                            inp,
                            request_id,
                            value.as_str(),
                            current_folder_id.as_str(),
                            folder_context.as_str(),
                        )
                        && !matches.is_empty()
                    {
                        completion::apply_path_candidates(inp, parent, matches);
                        self.text_cursor = usize::MAX;
                    }
                }
                OpResult::LoginDone {
                    email,
                    password,
                    result,
                } => match result {
                    Ok(()) => {
                        if let Err(e) = AppConfig::save_credentials(&email, &password) {
                            self.push_log(format!("Warning: failed to save config: {e:#}"));
                        }
                        // Adopt the session (and device identity) the login
                        // client just wrote.
                        match PikPak::new() {
                            Ok(fresh) => {
                                self.folder_stats.change_account();
                                self.client = Arc::new(fresh);
                            }
                            Err(e) => self.push_log(format!("client rebuild failed: {e:#}")),
                        }
                        self.input = InputMode::Normal;
                        self.refresh();
                        self.push_log("Login successful".to_string());
                    }
                    Err(e) => {
                        self.input = InputMode::Login {
                            field: LoginField::Email,
                            email,
                            password,
                            error: Some(format!("Login failed: {e}")),
                            logging_in: false,
                        };
                    }
                },
            }
        }

        if self.folder_stats.take_due_sort() {
            self.resort_folder_stats();
            changed = true;
        }
        let logs = self.download_state.poll(&self.client);
        changed |= !logs.is_empty();
        for msg in logs {
            self.push_log(msg);
        }

        if self.last_network_update.elapsed() >= Duration::from_millis(500) {
            let current_speed: f64 = self
                .download_state
                .tasks
                .iter()
                .filter(|t| t.status == download::TaskStatus::Downloading)
                .map(|t| t.speed / 1_048_576.0) // Convert to MB/s
                .sum();
            self.network_stats.update(current_speed);
            self.last_network_update = Instant::now();
        }
        changed
    }

    /// Log in on a worker thread so the "Logging in..." frame actually
    /// renders (the event loop used to block inside the HTTP calls). A fresh
    /// client does the signin — it writes the same session file — and the
    /// result comes back through poll_results as LoginDone.
    fn attempt_login(&mut self, email: &str, password: &str) {
        let email = email.to_string();
        let password = password.to_string();
        let tx = self.result_tx.clone();
        std::thread::spawn(move || {
            let result = PikPak::new()
                .and_then(|mut fresh| fresh.login(&email, &password))
                .map_err(|e| format!("{e:#}"));
            let _ = tx.send(OpResult::LoginDone {
                email,
                password,
                result,
            });
        });
    }

    fn current_path_display(&self) -> String {
        if self.breadcrumb.is_empty() {
            "/".to_string()
        } else {
            let path: Vec<&str> = self.breadcrumb.iter().map(|(_, n)| n.as_str()).collect();
            format!("/{}", path.join("/"))
        }
    }

    fn picker_path_display(picker: &PickerState) -> String {
        if picker.breadcrumb.is_empty() {
            "/".to_string()
        } else {
            let path: Vec<&str> = picker.breadcrumb.iter().map(|(_, n)| n.as_str()).collect();
            format!("/{}", path.join("/"))
        }
    }

    fn current_entry(&self) -> Option<&Entry> {
        self.entries.get(self.selected)
    }

    fn finish_loading(&mut self) {
        self.loading = false;
        self.loading_label = None;
    }

    fn finish_background_loading(&mut self) {
        if self.modal_request.is_none() {
            self.finish_loading();
        }
    }

    /// Apply saved preferences; the caller refreshes listings if API image size changed.
    fn apply_settings(&mut self, config: TuiConfig) -> bool {
        let thumbnail_size_changed = self.config.thumbnail_size != config.thumbnail_size;
        let stats_changed = self.config.folder_stats != config.folder_stats;
        let sort_changed = self.config.sort_field != config.sort_field
            || self.config.sort_reverse != config.sort_reverse
            || (stats_changed && config.sort_field == crate::config::SortField::Size);
        if stats_changed {
            self.folder_stats.invalidate();
        }
        self.client
            .set_thumbnail_size(config.thumbnail_size.as_api_str());
        if self.config.columns != config.columns {
            self.browser.column_override = None;
        }
        self.config = config;
        if sort_changed {
            self.resort_entries();
        } else {
            self.on_cursor_move();
        }
        self.download_state.max_concurrent = self.config.download_jobs.max(1);
        self.download_state.start_next(&self.client);
        thumbnail_size_changed
    }

    fn push_log(&mut self, msg: String) {
        let lower = msg.to_ascii_lowercase();
        let kind = if [
            "failed",
            "error",
            "invalid",
            "not found",
            "cannot",
            "unavailable",
        ]
        .iter()
        .any(|needle| lower.contains(needle))
        {
            StatusKind::Error
        } else if lower.contains("cancelled")
            || lower.starts_with("no ")
            || lower.contains("warning")
        {
            StatusKind::Warning
        } else {
            StatusKind::Info
        };
        self.push_status_log(msg, kind);
    }

    fn push_status_log(&mut self, msg: String, kind: StatusKind) {
        self.status_message = Some(StatusMessage {
            text: msg.clone(),
            kind,
            expires_at: Instant::now() + Duration::from_secs(4),
        });
        self.record_log(msg);
    }

    fn record_log(&mut self, msg: String) {
        self.logs.push_back(msg);
        if self.logs.len() > 500 {
            self.logs.pop_front();
        }
    }

    fn check_for_update_async(&self) {
        if self.config.update_check == crate::config::UpdateCheck::Off {
            return;
        }
        let tx = self.result_tx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(OpResult::UpdateAvailable(
                crate::cmd::update::check_for_update(),
            ));
        });
    }

    fn fetch_quota(&mut self) {
        let client = Arc::clone(&self.client);
        let tx = self.result_tx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(OpResult::Quota(client.quota()));
        });
    }

    fn refresh(&mut self) {
        self.folder_stats.invalidate();
        self.image_render_cache.borrow_mut().clear();
        self.browser.invalidate();
        self.clear_preview();
        self.loading = true;
        let fid = self.current_folder_id.clone();
        self.request_main_listing(fid);
        self.refresh_parent();
        self.fetch_quota();
    }

    fn request_main_listing(&mut self, folder_id: String) {
        self.browser.cancel_directory_loads(&folder_id);
        self.invalidate_main_listing();
        self.main_listing_loading = true;
        self.main_listing_error = None;
        let request_id = self.main_listing_request_id;
        let list = self.folder_lister();
        let tx = self.result_tx.clone();
        std::thread::spawn(move || {
            let result = crate::pikpak::interactive::with_deadline(Duration::from_secs(15), || {
                list(&folder_id)
            });
            let _ = tx.send(OpResult::Ls(request_id, folder_id, result));
        });
    }

    fn jump_to_folder(&mut self, folder_id: String, new_breadcrumb: Vec<(String, String)>) {
        self.cache_current_directory();
        self.breadcrumb = new_breadcrumb;
        self.current_folder_id = folder_id.clone();
        self.selected = 0;
        self.entries.clear();
        self.scroll_offset.set(0);
        self.parent_entries.clear();
        self.parent_selected = 0;
        // Fill the parent pane like normal navigation does — goto
        // otherwise leaves it blank until the next move.
        self.refresh_parent();
        self.clear_preview();
        self.loading = true;
        self.request_main_listing(folder_id);
    }

    fn invalidate_main_listing(&mut self) {
        self.folder_stats.leave_listing();
        self.main_listing_loading = false;
        self.main_listing_error = None;
        self.main_listing_request_id = self.main_listing_request_id.wrapping_add(1);
    }

    fn next_async_request_id(&mut self) -> u64 {
        self.async_request_generation = self.async_request_generation.wrapping_add(1);
        self.async_request_generation
    }

    fn new_async_request(
        &mut self,
        kind: AsyncRequestKind,
        target: impl Into<String>,
    ) -> AsyncRequest {
        AsyncRequest {
            id: self.next_async_request_id(),
            kind,
            target: target.into(),
            playback_context: None,
        }
    }

    fn begin_modal_request(
        &mut self,
        kind: AsyncRequestKind,
        target: impl Into<String>,
    ) -> AsyncRequest {
        let mut request = self.new_async_request(kind, target);
        if matches!(kind, AsyncRequestKind::Play | AsyncRequestKind::PlayPicker) {
            request.playback_context = self.playback_context(&request.target);
        }
        self.modal_request = Some(request.clone());
        request
    }

    fn begin_preview_request(
        &mut self,
        kind: AsyncRequestKind,
        target: impl Into<String>,
    ) -> AsyncRequest {
        let request = self.new_async_request(kind, target);
        self.preview_request = Some(request.clone());
        request
    }

    fn modal_request_matches(&self, request: &AsyncRequest) -> bool {
        self.modal_request.as_ref() == Some(request)
    }

    fn preview_request_matches(&self, request: &AsyncRequest) -> bool {
        self.preview_request.as_ref() == Some(request)
            && self.preview_target_id.as_deref() == Some(request.target.as_str())
    }

    fn modal_request_survives_input(&self) -> bool {
        matches!(
            self.input,
            InputMode::InfoLoading | InputMode::LibraryPending
        ) || self
            .modal_request
            .as_ref()
            .is_some_and(|request| match &self.input {
                InputMode::OfflineTasksView { .. } => {
                    request.kind == AsyncRequestKind::OfflineTasks
                }
                InputMode::TrashView { .. } => matches!(
                    request.kind,
                    AsyncRequestKind::Trash | AsyncRequestKind::TrashOp
                ),
                InputMode::SharePage { .. } => request.kind == AsyncRequestKind::SharePage,
                InputMode::MySharesView { .. } => request.kind == AsyncRequestKind::MyShares,
                InputMode::ShareCreatedView { .. } => request.kind == AsyncRequestKind::ShareCreate,
                _ => false,
            })
    }

    fn invalidate_modal_request(&mut self) {
        let request_owned_loading = self.modal_request.as_ref().is_some_and(|request| {
            matches!(
                request.kind,
                AsyncRequestKind::Library
                    | AsyncRequestKind::Play
                    | AsyncRequestKind::PlayPicker
                    | AsyncRequestKind::GotoPath
                    | AsyncRequestKind::ShareCreate
            )
        });
        self.modal_request = None;
        if request_owned_loading {
            self.finish_loading();
        }
    }

    fn refresh_parent(&mut self) {
        let width = self
            .browser
            .hits
            .borrow()
            .iter()
            .map(|pane| pane.area.width as usize)
            .sum::<usize>()
            .min(u16::MAX as usize) as u16;
        let visible = self.breadcrumb.len().checked_sub(1).is_some_and(|depth| {
            self.browser_pane_plan(width)
                .panes
                .contains(&browser::PaneKind::Ancestor(depth))
        });
        if !visible {
            self.parent_listing_request = None;
            return;
        }
        if let Some(parent_id) = self.breadcrumb.last().map(|(id, _)| id.clone()) {
            let request =
                self.new_async_request(AsyncRequestKind::ParentListing, parent_id.clone());
            self.parent_listing_request = Some(request.clone());
            let list = self.folder_lister();
            let tx = self.result_tx.clone();
            let pid = parent_id;
            std::thread::spawn(move || {
                let _ = tx.send(OpResult::ParentLs(request, list(&pid)));
            });
        } else {
            self.parent_listing_request = None;
            self.parent_entries.clear();
            self.parent_selected = 0;
        }
    }

    fn clear_preview(&mut self) {
        self.preview_state = PreviewState::Empty;
        self.preview_target_id = None;
        self.preview_target_name = None;
        self.preview_request = None;
        self.preview_scroll = 0;
    }

    fn on_cursor_move(&mut self) {
        self.preview_scroll = 0;
        self.preview_request = None;
        self.last_cursor_move = Instant::now();
        if !self.config.show_preview {
            return;
        }
        if let Some(entry) = self.entries.get(self.selected) {
            match entry.kind {
                EntryKind::File => {
                    self.preview_state = PreviewState::FileBasicInfo;
                    self.preview_target_id = Some(entry.id.clone());
                }
                EntryKind::Folder => {
                    self.preview_state = PreviewState::Empty;
                    self.preview_target_id = Some(entry.id.clone());
                }
            }
        } else {
            self.clear_preview();
        }
    }

    fn spawn_thumbnail_fetch<F>(&self, url: String, make_result: F)
    where
        F: FnOnce(Result<image::DynamicImage>) -> OpResult + Send + 'static,
    {
        let client = Arc::clone(&self.client);
        let tx = self.result_tx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(make_result(fetch_and_render_thumbnail(&url, &client)));
        });
    }

    fn fetch_preview_for_selected(&mut self) {
        let entry = match self.entries.get(self.selected) {
            Some(e) => e.clone(),
            None => return,
        };
        if self
            .preview_request
            .as_ref()
            .is_some_and(|request| request.target == entry.id)
        {
            return;
        }
        self.preview_target_id = Some(entry.id.clone());
        self.preview_state = PreviewState::Loading;
        let client = Arc::clone(&self.client);
        let tx = self.result_tx.clone();
        let eid = entry.id.clone();
        match entry.kind {
            EntryKind::Folder => {
                self.browser.cancel_directory_loads(&eid);
                let list = self.folder_lister();
                let request =
                    self.begin_preview_request(AsyncRequestKind::FolderPreview, eid.clone());
                // Folders always show content listing, never thumbnails
                std::thread::spawn(move || {
                    let _ = tx.send(OpResult::PreviewLs(
                        request,
                        crate::pikpak::interactive::with_deadline(Duration::from_secs(15), || {
                            list(&eid)
                        }),
                    ));
                });
            }
            EntryKind::File => {
                if browser::inline_thumbnail_url(&entry).is_some()
                    || theme::categorize(&entry) == theme::FileCategory::Image
                {
                    let request =
                        self.begin_preview_request(AsyncRequestKind::FilePreview, eid.clone());
                    std::thread::spawn(move || {
                        let _ = tx.send(OpResult::PreviewThumbnail(
                            request,
                            crate::pikpak::interactive::with_deadline(
                                Duration::from_secs(5),
                                || {
                                    fetch_entry_thumbnail(&entry, &client)
                                        .map(PreparedThumbnail::new)
                                },
                            ),
                        ));
                    });
                    return;
                }
                if theme::is_text_previewable(&entry) {
                    let request =
                        self.begin_preview_request(AsyncRequestKind::FilePreview, eid.clone());
                    let max_bytes = self.config.preview_max_size;
                    std::thread::spawn(move || {
                        let _ = tx.send(OpResult::PreviewText(
                            request,
                            prepare_text_preview(&client, &eid, max_bytes),
                        ));
                    });
                } else {
                    let request =
                        self.begin_preview_request(AsyncRequestKind::FilePreview, eid.clone());
                    std::thread::spawn(move || {
                        let _ = tx.send(OpResult::PreviewInfo(
                            request,
                            crate::pikpak::interactive::with_deadline(
                                Duration::from_secs(5),
                                || client.file_info(&eid),
                            ),
                        ));
                    });
                }
            }
        }
    }

    fn resort_folder_stats(&mut self) {
        use crate::config::SortField;
        if !self.config.folder_stats
            || !matches!(
                self.config.sort_field,
                SortField::Size | SortField::ContentModified
            )
        {
            return;
        }
        self.folder_stats.sort_preserving_selection(
            &mut self.entries,
            &mut self.selected,
            &self.config,
        );
        self.refresh_find();
        if let Some(snapshot) = self.browser.directories.get_mut(&self.current_folder_id) {
            self.folder_stats.sort_preserving_selection(
                &mut snapshot.entries,
                &mut snapshot.selected,
                &self.config,
            );
        }
    }

    fn resort_entries(&mut self) {
        self.folder_stats.sort_preserving_selection(
            &mut self.entries,
            &mut self.selected,
            &self.config,
        );
        self.folder_stats.sort_preserving_selection(
            &mut self.parent_entries,
            &mut self.parent_selected,
            &self.config,
        );
        self.browser.resort(&self.folder_stats, &self.config);
        self.refresh_find();
        self.on_cursor_move();
        let arrow = if self.config.sort_reverse {
            "\u{2193}"
        } else {
            "\u{2191}"
        };
        self.push_log(format!(
            "Sort: {} {}",
            self.config.sort_field.as_str(),
            arrow
        ));
    }
}

static SYNTAX_SET: LazyLock<syntect::parsing::SyntaxSet> =
    LazyLock::new(syntect::parsing::SyntaxSet::load_defaults_newlines);
static THEME_SET: LazyLock<syntect::highlighting::ThemeSet> =
    LazyLock::new(syntect::highlighting::ThemeSet::load_defaults);

struct PreparedThumbnail {
    preview: Arc<image::DynamicImage>,
    inline: Arc<image::DynamicImage>,
}
impl PreparedThumbnail {
    fn new(image: image::DynamicImage) -> Self {
        let inline = Arc::new(image.thumbnail(96, 96));
        let preview = Arc::new(if image.width() > 512 || image.height() > 512 {
            image.thumbnail(512, 512)
        } else {
            image
        });
        Self { preview, inline }
    }
}

struct PreparedTextPreview {
    name: String,
    lines: Vec<ratatui::text::Line<'static>>,
    size: u64,
    truncated: bool,
}

fn prepare_text_preview(client: &PikPak, id: &str, max_bytes: u64) -> Result<PreparedTextPreview> {
    crate::pikpak::interactive::with_deadline(Duration::from_secs(5), || {
        client
            .fetch_text_preview(id, max_bytes)
            .map(|(name, content, size, truncated)| {
                let lines = highlight_content(&name, &content);
                PreparedTextPreview {
                    name,
                    lines,
                    size,
                    truncated,
                }
            })
    })
}

fn highlight_content(name: &str, content: &str) -> Vec<ratatui::text::Line<'static>> {
    use ratatui::style::{Color, Style};
    use ratatui::text::{Line, Span};
    use syntect::easy::HighlightLines;

    let ext = name.rsplit('.').next().unwrap_or("");
    let syntax = SYNTAX_SET
        .find_syntax_by_extension(ext)
        .unwrap_or_else(|| SYNTAX_SET.find_syntax_plain_text());
    let theme = &THEME_SET.themes["base16-ocean.dark"];
    let mut h = HighlightLines::new(syntax, theme);

    content
        .lines()
        .enumerate()
        .map(|(i, line)| {
            let mut spans = vec![Span::styled(
                format!("{:>4} ", i + 1),
                Style::default().fg(Color::DarkGray),
            )];
            match h.highlight_line(line, &SYNTAX_SET) {
                Ok(ranges) => {
                    for (style, text) in ranges {
                        let fg = style.foreground;
                        spans.push(Span::styled(
                            text.to_string(),
                            Style::default().fg(Color::Rgb(fg.r, fg.g, fg.b)),
                        ));
                    }
                }
                Err(_) => {
                    spans.push(Span::styled(
                        line.to_string(),
                        Style::default().fg(Color::White),
                    ));
                }
            }
            Line::from(spans)
        })
        .collect()
}

fn format_size(bytes: u64) -> String {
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

fn truncate_name(name: &str, max_width: usize) -> String {
    use unicode_width::UnicodeWidthStr;
    if UnicodeWidthStr::width(name) <= max_width {
        name.to_string()
    } else if max_width < 3 {
        ".".repeat(max_width)
    } else {
        let mut w = 0;
        let mut out = String::new();
        for ch in name.chars() {
            let cw = unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0);
            if w + cw + 3 > max_width {
                break;
            }
            out.push(ch);
            w += cw;
        }
        out.push_str("...");
        out
    }
}

fn folder_listing_matches(
    current_folder_id: &str,
    current_request_id: u64,
    requested_folder_id: &str,
    request_id: u64,
) -> bool {
    current_folder_id == requested_folder_id && current_request_id == request_id
}

#[cfg(test)]
mod folder_listing_result_tests {
    use super::{
        App, AsyncRequest, AsyncRequestKind, InputMode, NORMAL_ACTIONS, OpResult, PreviewState,
        StatusKind, folder_listing_matches,
    };
    use crate::config::TuiConfig;
    use crate::pikpak::{Entry, EntryKind, FileInfoResponse, PikPak};
    use crossterm::event::{KeyCode, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

    fn test_app() -> App {
        App::new_login(PikPak::new().unwrap(), None, TuiConfig::default())
    }

    fn info(id: &str, name: &str) -> FileInfoResponse {
        FileInfoResponse {
            parent_id: None,
            id: Some(id.to_string()),
            name: name.to_string(),
            kind: Some("drive#file".to_string()),
            size: None,
            hash: None,
            mime_type: None,
            created_time: None,
            modified_time: None,
            web_content_link: Some("https://example.invalid/video".to_string()),
            thumbnail_link: None,
            phase: None,
            audit: None,
            links: None,
            medias: None,
        }
    }

    fn folder(id: &str, name: &str) -> Entry {
        Entry {
            id: id.to_string(),
            name: name.to_string(),
            kind: EntryKind::Folder,
            size: 0,
            created_time: String::new(),
            modified_time: String::new(),
            starred: false,
            thumbnail_link: None,
            phase: None,
            audit: None,
        }
    }

    fn request(id: u64, kind: AsyncRequestKind, target: &str) -> AsyncRequest {
        AsyncRequest {
            id,
            kind,
            target: target.to_string(),
            playback_context: None,
        }
    }

    #[test]
    fn main_listing_result_is_bound_to_its_requested_folder() {
        let result = OpResult::Ls(7, "folder-a".to_string(), Ok(Vec::new()));
        let OpResult::Ls(request_id, requested_folder_id, _) = result else {
            panic!("expected a main folder listing result");
        };

        assert!(folder_listing_matches(
            "folder-a",
            7,
            requested_folder_id.as_str(),
            request_id,
        ));
        assert!(!folder_listing_matches(
            "folder-b",
            7,
            requested_folder_id.as_str(),
            request_id,
        ));
    }

    #[test]
    fn older_listing_for_same_folder_cannot_replace_newer_listing() {
        assert!(!folder_listing_matches("folder-a", 8, "folder-a", 7));
        assert!(folder_listing_matches("folder-a", 8, "folder-a", 8));
    }

    #[test]
    fn older_parent_listing_for_the_same_parent_cannot_replace_a_newer_one() {
        let mut app = test_app();
        app.breadcrumb = vec![("parent".to_string(), "child".to_string())];
        let old_request = request(1, AsyncRequestKind::ParentListing, "parent");
        let new_request = request(2, AsyncRequestKind::ParentListing, "parent");
        app.parent_listing_request = Some(new_request.clone());
        app.result_tx
            .send(OpResult::ParentLs(
                new_request,
                Ok(vec![folder("new", "new")]),
            ))
            .unwrap();
        app.result_tx
            .send(OpResult::ParentLs(
                old_request,
                Ok(vec![folder("old", "old")]),
            ))
            .unwrap();

        app.poll_results();

        assert_eq!(app.parent_entries[0].id, "new");
    }

    #[test]
    fn older_picker_listing_for_same_folder_cannot_replace_newer_dialog_result() {
        let mut app = test_app();
        app.input = InputMode::CopyPicker {
            source: folder("source", "source"),
            picker: super::PickerState {
                folder_id: "folder-a".to_string(),
                listing_request_id: 2,
                breadcrumb: Vec::new(),
                entries: Vec::new(),
                selected: 0,
                loading: true,
            },
        };
        // The current dialog's response lands first, then the older request
        // from a cancelled dialog returns for the same folder.
        app.result_tx
            .send(OpResult::PickerLs(
                2,
                "folder-a".to_string(),
                Ok(vec![folder("new", "new")]),
            ))
            .unwrap();
        app.result_tx
            .send(OpResult::PickerLs(
                1,
                "folder-a".to_string(),
                Ok(vec![folder("old", "old")]),
            ))
            .unwrap();

        app.poll_results();

        let InputMode::CopyPicker { picker, .. } = app.input else {
            panic!("picker unexpectedly closed");
        };
        assert_eq!(picker.entries[0].id, "new");
    }

    #[test]
    fn cached_child_navigation_finishes_the_invalidated_network_loading_state() {
        let mut app = test_app();
        app.input = InputMode::Normal;
        app.entries = vec![folder("child", "child")];
        app.selected = 0;
        app.preview_target_id = Some("child".to_string());
        app.preview_state = PreviewState::FolderListing(Vec::new());
        app.loading = true;

        app.handle_key(KeyCode::Enter, KeyModifiers::NONE).unwrap();

        assert!(!app.loading);
    }

    #[test]
    fn cached_parent_navigation_finishes_the_invalidated_network_loading_state() {
        let mut app = test_app();
        app.input = InputMode::Normal;
        app.current_folder_id = "child".to_string();
        app.breadcrumb = vec![("parent".to_string(), "child".to_string())];
        app.parent_entries = vec![folder("sibling", "sibling")];
        app.loading = true;

        app.handle_key(KeyCode::Backspace, KeyModifiers::NONE)
            .unwrap();

        assert!(!app.loading);
    }

    #[test]
    fn stale_info_result_cannot_replace_a_newer_loading_target() {
        let mut app = test_app();
        app.input = InputMode::InfoLoading;
        app.modal_request = Some(request(2, AsyncRequestKind::Info, "new-target"));
        app.result_tx
            .send(OpResult::Info(
                request(1, AsyncRequestKind::Info, "old-target"),
                Ok(info("old-target", "old")),
                None,
            ))
            .unwrap();

        app.poll_results();

        assert!(matches!(app.input, InputMode::InfoLoading));
    }

    #[test]
    fn stale_folder_preview_cannot_replace_a_newer_loading_target() {
        let mut app = test_app();
        app.input = InputMode::InfoLoading;
        app.preview_target_id = Some("new-target".to_string());
        app.preview_target_name = Some("new".to_string());
        app.modal_request = Some(request(2, AsyncRequestKind::FolderPreview, "new-target"));
        app.result_tx
            .send(OpResult::PreviewLs(
                request(1, AsyncRequestKind::FolderPreview, "old-target"),
                Ok(Vec::new()),
            ))
            .unwrap();

        app.poll_results();

        assert!(matches!(app.input, InputMode::InfoLoading));
    }

    #[test]
    fn stale_thumbnail_cannot_land_on_a_different_info_view() {
        let mut app = test_app();
        app.modal_request = Some(request(2, AsyncRequestKind::Info, "new-target"));
        app.input = InputMode::InfoView {
            request_id: 2,
            target_id: "new-target".to_string(),
            info: info("new-target", "new"),
            image: None,
            has_thumbnail: true,
        };
        app.result_tx
            .send(OpResult::InfoThumbnail(
                request(1, AsyncRequestKind::Info, "old-target"),
                Ok(image::DynamicImage::new_rgb8(1, 1)),
            ))
            .unwrap();

        app.poll_results();

        let InputMode::InfoView { image, .. } = app.input else {
            panic!("info view was unexpectedly replaced");
        };
        assert!(image.is_none());
    }

    #[test]
    fn delayed_play_result_cannot_replace_a_later_modal() {
        let mut app = test_app();
        app.input = InputMode::Settings {
            selected: 0,
            editing: false,
            draft: TuiConfig::default(),
            modified: false,
        };
        app.modal_request = Some(request(1, AsyncRequestKind::Play, "old-target"));
        app.result_tx
            .send(OpResult::PlayInfo(
                request(1, AsyncRequestKind::Play, "old-target"),
                Ok(info("old-target", "old")),
            ))
            .unwrap();

        app.poll_results();

        assert!(matches!(app.input, InputMode::Settings { .. }));
    }

    #[test]
    fn keyboard_invalidation_of_pending_interactive_request_finishes_its_loading_state() {
        for kind in [
            AsyncRequestKind::Play,
            AsyncRequestKind::PlayPicker,
            AsyncRequestKind::GotoPath,
        ] {
            let mut app = test_app();
            app.input = InputMode::Normal;
            app.loading = true;
            app.modal_request = Some(request(1, kind, "target"));

            app.handle_key(KeyCode::Down, KeyModifiers::NONE).unwrap();

            assert!(app.modal_request.is_none(), "{kind:?}");
            assert!(!app.loading, "{kind:?}");
        }
    }

    #[test]
    fn mouse_invalidation_of_pending_play_finishes_its_loading_state() {
        let mut app = test_app();
        app.input = InputMode::Normal;
        app.loading = true;
        app.modal_request = Some(request(1, AsyncRequestKind::Play, "video"));

        app.handle_mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: 0,
            row: 0,
            modifiers: KeyModifiers::NONE,
        });

        assert!(app.modal_request.is_none());
        assert!(!app.loading);
    }

    #[test]
    fn delayed_goto_result_cannot_navigate_after_a_later_modal_opened() {
        let mut app = test_app();
        app.current_folder_id = "before".to_string();
        app.input = InputMode::Settings {
            selected: 0,
            editing: false,
            draft: TuiConfig::default(),
            modified: false,
        };
        app.modal_request = Some(request(1, AsyncRequestKind::GotoPath, "/after"));
        app.result_tx
            .send(OpResult::GotoPath(
                request(1, AsyncRequestKind::GotoPath, "/after"),
                Ok((
                    "after".to_string(),
                    vec![("".to_string(), "after".to_string())],
                )),
            ))
            .unwrap();

        app.poll_results();

        assert_eq!(app.current_folder_id, "before");
        assert!(matches!(app.input, InputMode::Settings { .. }));
    }

    #[test]
    fn unsaved_settings_require_explicit_discard_confirmation() {
        let mut app = test_app();
        app.input = InputMode::Settings {
            selected: 4,
            editing: false,
            draft: TuiConfig::default(),
            modified: true,
        };

        app.handle_key(KeyCode::Esc, KeyModifiers::NONE).unwrap();
        assert!(matches!(
            app.input,
            InputMode::ConfirmDiscardSettings { selected: 4, .. }
        ));

        app.handle_key(KeyCode::Esc, KeyModifiers::NONE).unwrap();
        assert!(matches!(
            app.input,
            InputMode::Settings {
                selected: 4,
                modified: true,
                ..
            }
        ));
    }

    #[test]
    fn settings_subpages_return_focus_to_their_origin_rows() {
        let mut app = test_app();
        app.input = InputMode::CustomColorSettings {
            selected: 0,
            draft: TuiConfig::default(),
            modified: false,
            editing_rgb: false,
            rgb_input: String::new(),
            rgb_component: 0,
        };
        app.handle_key(KeyCode::Esc, KeyModifiers::NONE).unwrap();
        assert!(matches!(app.input, InputMode::Settings { selected: 2, .. }));

        app.input = InputMode::ImageProtocolSettings {
            selected: 0,
            draft: TuiConfig::default(),
            modified: false,
            current_terminal: "test".to_string(),
            terminals: vec!["test".to_string()],
        };
        app.handle_key(KeyCode::Esc, KeyModifiers::NONE).unwrap();
        assert!(matches!(app.input, InputMode::Settings { selected: 9, .. }));
    }

    #[test]
    fn log_messages_also_create_visible_typed_status() {
        let mut app = test_app();

        app.push_log("Upload failed: network timeout".to_string());
        let status = app.status_message.as_ref().unwrap();
        assert_eq!(status.kind, StatusKind::Error);
        assert_eq!(status.text, "Upload failed: network timeout");

        app.push_log("Download cancelled".to_string());
        assert_eq!(
            app.status_message.as_ref().unwrap().kind,
            StatusKind::Warning
        );

        app.push_log("Uploaded file".to_string());
        assert_eq!(app.status_message.as_ref().unwrap().kind, StatusKind::Info);
    }

    #[test]
    fn action_menu_runs_the_selected_normal_mode_action() {
        let mut app = test_app();
        app.input = InputMode::Normal;
        app.handle_key(KeyCode::Char('?'), KeyModifiers::NONE)
            .unwrap();
        assert!(matches!(app.input, InputMode::ActionMenu { selected: 0 }));

        let settings_index = NORMAL_ACTIONS
            .iter()
            .position(|action| action.key == KeyCode::Char(','))
            .unwrap();
        app.input = InputMode::ActionMenu {
            selected: settings_index,
        };
        app.handle_key(KeyCode::Enter, KeyModifiers::NONE).unwrap();
        assert!(matches!(app.input, InputMode::Settings { .. }));
    }
}

/// Truncate and pad to an exact number of display columns. `format!("{:<w$}")`
/// pads by char count and never truncates, so it misaligns columns whenever
/// content is wide (CJK) or longer than the column — this is the safe
/// replacement for hand-rolled column padding.
pub(crate) fn pad_to_width(s: &str, width: usize) -> String {
    use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};
    let w = UnicodeWidthStr::width(s);
    if w <= width {
        return format!("{}{}", s, " ".repeat(width - w));
    }
    if width < 4 {
        // No room for an ellipsis; hard-cut by display width.
        let mut out = String::new();
        let mut used = 0;
        for ch in s.chars() {
            let cw = UnicodeWidthChar::width(ch).unwrap_or(0);
            if used + cw > width {
                break;
            }
            out.push(ch);
            used += cw;
        }
        return format!("{}{}", out, " ".repeat(width - used));
    }
    let t = truncate_name(s, width);
    let tw = UnicodeWidthStr::width(t.as_str());
    format!("{}{}", t, " ".repeat(width.saturating_sub(tw)))
}

#[cfg(test)]
mod pad_tests {
    use super::pad_to_width;
    use unicode_width::UnicodeWidthStr;

    #[test]
    fn pads_short_ascii() {
        assert_eq!(pad_to_width("abc", 5), "abc  ");
    }

    #[test]
    fn exact_width_untouched() {
        assert_eq!(pad_to_width("abcde", 5), "abcde");
    }

    #[test]
    fn truncates_overflow_with_ellipsis() {
        let out = pad_to_width("abcdefghij", 7);
        assert_eq!(UnicodeWidthStr::width(out.as_str()), 7);
        assert!(out.ends_with("..."));
    }

    #[test]
    fn cjk_pads_by_display_width() {
        // 3 CJK chars = 6 columns; pad to 8 needs 2 spaces
        assert_eq!(pad_to_width("三上悠", 8), "三上悠  ");
    }

    #[test]
    fn cjk_truncates_by_display_width() {
        let out = pad_to_width("三上悠亚三上悠亚", 9);
        assert_eq!(UnicodeWidthStr::width(out.as_str()), 9);
    }

    #[test]
    fn tiny_width_hard_cuts() {
        assert_eq!(pad_to_width("abcdef", 2), "ab");
        // A double-width char that doesn't fit in 1 column becomes padding
        assert_eq!(pad_to_width("三", 1), " ");
    }
}

fn centered_rect(
    percent_x: u16,
    percent_y: u16,
    area: ratatui::layout::Rect,
) -> ratatui::layout::Rect {
    let v = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Percentage((100 - percent_y) / 2),
            Constraint::Percentage(percent_y),
            Constraint::Percentage((100 - percent_y) / 2),
        ])
        .split(area);
    Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage((100 - percent_x) / 2),
            Constraint::Percentage(percent_x),
            Constraint::Percentage((100 - percent_x) / 2),
        ])
        .split(v[1])[1]
}

fn handle_text_input(
    value: &mut String,
    cursor: &mut usize,
    code: KeyCode,
    modifiers: KeyModifiers,
) -> Option<bool> {
    *cursor = (*cursor).min(value.len());
    while !value.is_char_boundary(*cursor) {
        *cursor = cursor.saturating_sub(1);
    }

    let previous_boundary = |text: &str, at: usize| {
        text[..at]
            .char_indices()
            .next_back()
            .map(|(idx, _)| idx)
            .unwrap_or(0)
    };
    let next_boundary = |text: &str, at: usize| {
        text[at..]
            .chars()
            .next()
            .map(|c| at + c.len_utf8())
            .unwrap_or(text.len())
    };

    let code = match code {
        KeyCode::Char('a') if modifiers.contains(KeyModifiers::CONTROL) => KeyCode::Home,
        KeyCode::Char('e') if modifiers.contains(KeyModifiers::CONTROL) => KeyCode::End,
        other => other,
    };
    match code {
        KeyCode::Esc => Some(false),
        KeyCode::Enter => Some(true),
        KeyCode::Home => {
            *cursor = 0;
            None
        }
        KeyCode::End => {
            *cursor = value.len();
            None
        }
        KeyCode::Left => {
            *cursor = previous_boundary(value, *cursor);
            None
        }
        KeyCode::Right => {
            *cursor = next_boundary(value, *cursor);
            None
        }
        KeyCode::Backspace => {
            let start = previous_boundary(value, *cursor);
            value.replace_range(start..*cursor, "");
            *cursor = start;
            None
        }
        KeyCode::Delete => {
            let end = next_boundary(value, *cursor);
            value.replace_range(*cursor..end, "");
            None
        }
        KeyCode::Char('w') if modifiers.contains(KeyModifiers::CONTROL) => {
            let mut start = *cursor;
            while start > 0 {
                let prev = previous_boundary(value, start);
                let ch = value[prev..start].chars().next().unwrap_or(' ');
                if !ch.is_whitespace() {
                    break;
                }
                start = prev;
            }
            while start > 0 {
                let prev = previous_boundary(value, start);
                let ch = value[prev..start].chars().next().unwrap_or(' ');
                if ch.is_whitespace() {
                    break;
                }
                start = prev;
            }
            value.replace_range(start..*cursor, "");
            *cursor = start;
            None
        }
        KeyCode::Char(c) if !modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) => {
            value.insert(*cursor, c);
            *cursor += c.len_utf8();
            None
        }
        _ => None,
    }
}

fn text_input_view(value: &str, cursor: usize, max_width: usize, cursor_visible: bool) -> String {
    use unicode_width::UnicodeWidthStr;

    if max_width == 0 {
        return String::new();
    }
    let mut cursor = cursor.min(value.len());
    while !value.is_char_boundary(cursor) {
        cursor = cursor.saturating_sub(1);
    }

    let before = &value[..cursor];
    let after = &value[cursor..];
    let marker = if cursor_visible { "\u{2588}" } else { " " };
    let content_budget = max_width.saturating_sub(1);

    let suffix = |text: &str, width: usize| {
        let mut chars = Vec::new();
        let mut used = 0;
        for ch in text.chars().rev() {
            let w = unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0);
            if used + w > width {
                break;
            }
            used += w;
            chars.push(ch);
        }
        chars.into_iter().rev().collect::<String>()
    };
    let prefix = |text: &str, width: usize| {
        let mut out = String::new();
        let mut used = 0;
        for ch in text.chars() {
            let w = unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0);
            if used + w > width {
                break;
            }
            used += w;
            out.push(ch);
        }
        out
    };

    let before_width = UnicodeWidthStr::width(before);
    let (left_marker, before_visible, after_budget) = if before_width > content_budget {
        let visible = suffix(before, content_budget.saturating_sub(1));
        ("\u{2026}", visible, 0)
    } else {
        (
            "",
            before.to_string(),
            content_budget.saturating_sub(before_width),
        )
    };

    let after_width = UnicodeWidthStr::width(after);
    let (after_visible, right_marker) = if after_width > after_budget {
        (
            prefix(after, after_budget.saturating_sub(1)),
            if after_budget > 0 { "\u{2026}" } else { "" },
        )
    } else {
        (after.to_string(), "")
    };

    format!("{left_marker}{before_visible}{marker}{after_visible}{right_marker}")
}

#[cfg(test)]
mod text_input_tests {
    use super::{handle_text_input, text_input_view};
    use crossterm::event::{KeyCode, KeyModifiers};
    use unicode_width::UnicodeWidthStr;

    #[test]
    fn unicode_cursor_edits_at_character_boundaries() {
        let mut value = "a界b".to_string();
        let mut cursor = value.len();

        handle_text_input(&mut value, &mut cursor, KeyCode::Left, KeyModifiers::NONE);
        handle_text_input(
            &mut value,
            &mut cursor,
            KeyCode::Backspace,
            KeyModifiers::NONE,
        );
        handle_text_input(
            &mut value,
            &mut cursor,
            KeyCode::Char('中'),
            KeyModifiers::NONE,
        );

        assert_eq!(value, "a中b");
        assert_eq!(cursor, "a中".len());
    }

    #[test]
    fn control_word_delete_removes_the_previous_word() {
        let mut value = "open -a IINA".to_string();
        let mut cursor = value.len();

        handle_text_input(
            &mut value,
            &mut cursor,
            KeyCode::Char('w'),
            KeyModifiers::CONTROL,
        );

        assert_eq!(value, "open -a ");
        assert_eq!(cursor, value.len());
    }

    #[test]
    fn long_input_view_keeps_cursor_visible_within_width() {
        let value = "/this/is/a/very/long/path/that/keeps/growing";
        let rendered = text_input_view(value, value.len(), 18, true);

        assert!(rendered.starts_with('\u{2026}'));
        assert!(rendered.contains('\u{2588}'));
        assert!(rendered.contains("growing"));
        assert!(UnicodeWidthStr::width(rendered.as_str()) <= 18);
    }

    #[test]
    fn input_view_shows_text_after_a_midline_cursor() {
        let value = "alpha界omega";
        let rendered = text_input_view(value, "alpha".len(), 12, true);

        assert!(rendered.contains("alpha"));
        assert!(rendered.contains('\u{2588}'));
        assert!(rendered.contains('\u{754c}'));
        assert!(UnicodeWidthStr::width(rendered.as_str()) <= 12);
    }
}

fn fetch_entry_thumbnail(
    entry: &Entry,
    client: &crate::pikpak::PikPak,
) -> Result<image::DynamicImage> {
    use anyhow::Context;
    let mut tried = Vec::new();
    let mut error = None;
    if let Some(url) = browser::inline_thumbnail_url(entry) {
        match fetch_and_render_thumbnail(url, client) {
            Ok(image) => return Ok(image),
            Err(err) => error = Some(err),
        }
    }
    // Listing links can expire or fail independently of the original image.
    // Refresh metadata once; for small images the original file is also safe
    // to decode. Never fetch an original video to make a thumbnail.
    let info = client
        .file_info(&entry.id)
        .context("failed to refresh preview links")?;
    let urls = thumbnail_fallback_urls(entry, &info);
    for url in urls {
        if tried.iter().any(|tried| tried == url) {
            continue;
        }
        tried.push(url.to_owned());
        match fetch_and_render_thumbnail(url, client) {
            Ok(image) => return Ok(image),
            Err(err) => error = Some(err),
        }
    }
    Err(error.unwrap_or_else(|| anyhow::anyhow!("no preview image available")))
}

fn thumbnail_fallback_urls<'a>(entry: &Entry, info: &'a FileInfoResponse) -> Vec<&'a str> {
    let mut urls = Vec::new();
    if let Some(url) = info.thumbnail_link.as_deref().filter(|url| !url.is_empty()) {
        urls.push(url);
    }
    if theme::categorize(entry) == theme::FileCategory::Image
        && entry.size > 0
        && entry.size <= 16 * 1024 * 1024
        && info.file_size() <= 16 * 1024 * 1024
        && let Some(url) = info.download_url().filter(|url| !url.is_empty())
    {
        urls.push(url);
    }
    urls
}

fn fetch_and_render_thumbnail(
    url: &str,
    client: &crate::pikpak::PikPak,
) -> Result<image::DynamicImage> {
    use anyhow::Context;
    use image::ImageReader;
    use std::io::{Cursor, Read};

    const MAX_THUMBNAIL_BYTES: u64 = 16 * 1024 * 1024;

    let response = client
        .http()
        .get(url)
        .timeout(crate::pikpak::interactive::remaining().unwrap_or(Duration::from_secs(5)))
        .send()
        .context("failed to download thumbnail")?;

    if !response.status().is_success() {
        return Err(anyhow::anyhow!(
            "thumbnail download failed: {}",
            response.status()
        ));
    }

    let mut bytes = Vec::new();
    response
        .take(MAX_THUMBNAIL_BYTES + 1)
        .read_to_end(&mut bytes)
        .context("failed to read thumbnail bytes")?;
    anyhow::ensure!(
        bytes.len() as u64 <= MAX_THUMBNAIL_BYTES,
        "thumbnail exceeds 16 MiB"
    );
    let mut reader = ImageReader::new(Cursor::new(&bytes))
        .with_guessed_format()
        .context("failed to guess image format")?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(64 * 1024 * 1024);
    reader.limits(limits);
    let img = reader
        .decode()
        .context("failed to decode thumbnail image")?;

    Ok(if img.width() > 512 || img.height() > 512 {
        img.thumbnail(512, 512)
    } else {
        img
    })
}

/// Wrap a string into visual lines based on display width.
/// Each returned `String` fits within `max_width` display columns.
pub(crate) fn wrap_line(s: &str, max_width: usize) -> Vec<String> {
    use unicode_width::UnicodeWidthChar;
    if max_width == 0 {
        return vec![s.to_string()];
    }
    let mut lines = Vec::new();
    let mut current = String::new();
    let mut current_width: usize = 0;
    for ch in s.chars() {
        let ch_width = UnicodeWidthChar::width(ch).unwrap_or(0);
        if current_width + ch_width > max_width && !current.is_empty() {
            lines.push(std::mem::take(&mut current));
            current_width = 0;
        }
        current.push(ch);
        current_width += ch_width;
    }
    lines.push(current);
    lines
}

/// Wrap all log messages and return total visual line count.
pub(crate) fn wrap_logs<'a, I>(logs: I, max_width: usize) -> Vec<String>
where
    I: Iterator<Item = &'a str>,
{
    let mut all_lines = Vec::new();
    for msg in logs {
        all_lines.extend(wrap_line(msg, max_width));
    }
    all_lines
}

#[cfg(test)]
mod wrap_tests {
    use super::{wrap_line, wrap_logs};

    #[test]
    fn empty_string_gives_one_line() {
        assert_eq!(wrap_line("", 50), vec![""]);
    }

    #[test]
    fn short_string_no_wrap() {
        assert_eq!(wrap_line("hello", 50), vec!["hello"]);
    }

    #[test]
    fn exact_fit_no_wrap() {
        assert_eq!(wrap_line("abcde", 5), vec!["abcde"]);
    }

    #[test]
    fn simple_wrap() {
        assert_eq!(wrap_line("abcdefgh", 5), vec!["abcde", "fgh"]);
    }

    #[test]
    fn multiple_wraps() {
        assert_eq!(wrap_line("abcdefghijklm", 5), vec!["abcde", "fghij", "klm"]);
    }

    #[test]
    fn cjk_double_width() {
        // Each CJK char is width 2, so 3 chars = width 6
        // In a width-5 area, "三上" (width 4) fits, "悠" starts new line
        assert_eq!(wrap_line("三上悠", 5), vec!["三上", "悠"]);
    }

    #[test]
    fn cjk_exact_fit() {
        // "三上" = width 4, fits in width 4
        assert_eq!(wrap_line("三上", 4), vec!["三上"]);
    }

    #[test]
    fn mixed_ascii_cjk() {
        // "ab三" = 2 + 2 = 4 width, fits in 5
        // "cd" = 2, next line
        assert_eq!(wrap_line("ab三cd", 5), vec!["ab三c", "d"]);
    }

    #[test]
    fn long_url_wrap() {
        let url = "https://dl-z01a-0049.mypikpak.com/download/?fid=KKGF0zFia";
        let lines = wrap_line(url, 20);
        // Each line should be at most 20 chars wide
        for line in &lines {
            assert!(
                unicode_width::UnicodeWidthStr::width(line.as_str()) <= 20,
                "line too wide: {:?} (width {})",
                line,
                unicode_width::UnicodeWidthStr::width(line.as_str())
            );
        }
        // Rejoin should give original
        let rejoined: String = lines.concat();
        assert_eq!(rejoined, url);
    }

    #[test]
    fn wrap_logs_total_lines() {
        let logs = [
            "short",
            "a]medium length line here",
            "abcdefghijklmnopqrstuvwxyz",
        ];
        let wrapped = wrap_logs(logs.iter().copied(), 10);
        assert_eq!(wrapped.len(), 7);
    }

    #[test]
    fn scroll_bottom_shows_last_lines() {
        let logs = ["line1", "line2", "line3", "line4", "line5"];
        let wrapped = wrap_logs(logs.iter().copied(), 50);
        let visible = 3;
        let max_scroll = wrapped.len().saturating_sub(visible);
        let bottom: Vec<&str> = wrapped
            .iter()
            .skip(max_scroll)
            .take(visible)
            .map(|s| s.as_str())
            .collect();
        assert_eq!(bottom, vec!["line3", "line4", "line5"]);
    }

    #[test]
    fn scroll_with_wrapped_lines_reaches_bottom() {
        let logs = [
            "short",
            "this is a very long line that will wrap multiple times in a narrow window!",
            "last line",
        ];
        let width = 20;
        let visible = 5;
        let wrapped = wrap_logs(logs.iter().copied(), width);
        let total = wrapped.len();
        let max_scroll = total.saturating_sub(visible);
        let bottom: Vec<&str> = wrapped
            .iter()
            .skip(max_scroll)
            .take(visible)
            .map(|s| s.as_str())
            .collect();
        assert_eq!(bottom.last().unwrap(), &"last line");
    }
}

#[cfg(test)]
mod thumbnail_loading_tests {
    use super::*;

    #[test]
    fn original_file_fallback_is_limited_to_small_images() {
        let info: FileInfoResponse = serde_json::from_str(
            r#"{
            "name": "photo.jpg", "size": "220801",
            "thumbnail_link": "https://example.invalid/preview",
            "web_content_link": "https://example.invalid/original"
        }"#,
        )
        .unwrap();
        let mut entry = Entry {
            id: "image".into(),
            name: "photo.jpg".into(),
            kind: EntryKind::File,
            size: 220801,
            created_time: String::new(),
            modified_time: String::new(),
            starred: false,
            thumbnail_link: None,
            phase: None,
            audit: None,
        };
        assert_eq!(
            thumbnail_fallback_urls(&entry, &info),
            [
                "https://example.invalid/preview",
                "https://example.invalid/original"
            ]
        );
        entry.name = "clip.mp4".into();
        assert_eq!(
            thumbnail_fallback_urls(&entry, &info),
            ["https://example.invalid/preview"]
        );
        entry.name = "photo.jpg".into();
        entry.size = 17 * 1024 * 1024;
        assert_eq!(
            thumbnail_fallback_urls(&entry, &info),
            ["https://example.invalid/preview"]
        );
    }

    #[test]
    fn thumbnail_fetch_decodes_a_real_http_image_response() {
        use std::io::{Cursor, Read, Write};
        let mut bytes = Cursor::new(Vec::new());
        image::DynamicImage::new_rgb8(32, 16)
            .write_to(&mut bytes, image::ImageFormat::Png)
            .unwrap();
        let bytes = bytes.into_inner();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/preview", listener.local_addr().unwrap());
        let worker = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0; 4096];
            assert!(stream.read(&mut request).unwrap() > 0);
            write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", bytes.len()).unwrap();
            stream.write_all(&bytes).unwrap();
        });
        let client = PikPak::new().unwrap();
        let image = fetch_and_render_thumbnail(&url, &client).unwrap();
        worker.join().unwrap();
        assert_eq!((image.width(), image.height()), (32, 16));
    }
}

#[cfg(test)]
mod offline_refresh_tests {
    use super::*;
    use crate::pikpak::{OfflineListResponse, OfflineTask};

    fn app() -> App {
        App::new_login(PikPak::new().unwrap(), None, TuiConfig::default())
    }
    fn task(id: &str, phase: &str) -> OfflineTask {
        serde_json::from_value(serde_json::json!({"id":id,"phase":phase,"name":id})).unwrap()
    }
    fn response(tasks: Vec<OfflineTask>) -> OfflineListResponse {
        OfflineListResponse {
            tasks,
            next_page_token: None,
            expires_in: Some(2),
        }
    }

    #[test]
    fn refresh_keeps_selection_by_identity_when_tasks_reorder() {
        let mut app = app();
        app.input = InputMode::OfflineTasksView {
            tasks: vec![
                task("a", "PHASE_TYPE_RUNNING"),
                task("b", "PHASE_TYPE_PAUSED"),
            ],
            selected: 1,
        };
        let request = app.begin_modal_request(AsyncRequestKind::OfflineTasks, "offline-tasks");
        app.result_tx
            .send(OpResult::OfflineTasks(
                request,
                Ok(response(vec![
                    task("b", "PHASE_TYPE_PAUSED"),
                    task("a", "PHASE_TYPE_RUNNING"),
                ])),
            ))
            .unwrap();
        app.poll_results();
        assert!(matches!(
            app.input,
            InputMode::OfflineTasksView { selected: 0, .. }
        ));
        let remaining = app
            .offline_refresh_at
            .unwrap()
            .duration_since(Instant::now());
        assert!(remaining <= Duration::from_secs(2) && remaining > Duration::from_secs(1));
    }

    #[test]
    fn navigating_during_refresh_keeps_request_but_escape_cancels_it() {
        let mut app = app();
        app.input = InputMode::OfflineTasksView {
            tasks: vec![
                task("a", "PHASE_TYPE_RUNNING"),
                task("b", "PHASE_TYPE_PAUSED"),
            ],
            selected: 0,
        };
        let request = app.begin_modal_request(AsyncRequestKind::OfflineTasks, "offline-tasks");
        app.handle_key(KeyCode::Down, KeyModifiers::NONE).unwrap();
        assert_eq!(app.modal_request.as_ref(), Some(&request));
        app.handle_key(KeyCode::Esc, KeyModifiers::NONE).unwrap();
        assert!(app.modal_request.is_none());
        app.result_tx
            .send(OpResult::OfflineTasks(
                request,
                Ok(response(vec![task("a", "PHASE_TYPE_COMPLETE")])),
            ))
            .unwrap();
        app.poll_results();
        assert!(matches!(app.input, InputMode::Normal));
    }

    #[test]
    fn mouse_scroll_during_refresh_keeps_the_request_and_updates_selection() {
        use crossterm::event::{MouseEvent, MouseEventKind};
        let mut app = app();
        app.input = InputMode::OfflineTasksView {
            tasks: vec![
                task("a", "PHASE_TYPE_RUNNING"),
                task("b", "PHASE_TYPE_PAUSED"),
            ],
            selected: 0,
        };
        let request = app.begin_modal_request(AsyncRequestKind::OfflineTasks, "offline-tasks");
        app.handle_mouse(MouseEvent {
            kind: MouseEventKind::ScrollDown,
            column: 10,
            row: 10,
            modifiers: KeyModifiers::NONE,
        });
        assert_eq!(app.modal_request.as_ref(), Some(&request));
        assert!(matches!(
            app.input,
            InputMode::OfflineTasksView { selected: 1, .. }
        ));
        app.result_tx
            .send(OpResult::OfflineTasks(
                request,
                Ok(response(vec![
                    task("b", "PHASE_TYPE_PAUSED"),
                    task("a", "PHASE_TYPE_RUNNING"),
                ])),
            ))
            .unwrap();
        app.poll_results();
        assert!(matches!(
            app.input,
            InputMode::OfflineTasksView { selected: 0, .. }
        ));
    }

    #[test]
    fn failed_refresh_keeps_visible_tasks_and_schedules_retry() {
        let mut app = app();
        app.input = InputMode::OfflineTasksView {
            tasks: vec![task("a", "PHASE_TYPE_RUNNING")],
            selected: 0,
        };
        let request = app.begin_modal_request(AsyncRequestKind::OfflineTasks, "offline-tasks");
        app.result_tx
            .send(OpResult::OfflineTasks(
                request,
                Err(anyhow::anyhow!("fixture failure")),
            ))
            .unwrap();
        app.poll_results();
        assert!(
            matches!(&app.input, InputMode::OfflineTasksView { tasks, .. } if tasks.len() == 1)
        );
        assert!(app.offline_refresh_at.is_some());
    }

    #[test]
    fn completed_only_list_stops_automatic_polling() {
        let mut app = app();
        app.input = InputMode::InfoLoading;
        let request = app.begin_modal_request(AsyncRequestKind::OfflineTasks, "offline-tasks");
        app.result_tx
            .send(OpResult::OfflineTasks(
                request,
                Ok(response(vec![task("a", "PHASE_TYPE_COMPLETE")])),
            ))
            .unwrap();
        app.poll_results();
        assert!(matches!(app.input, InputMode::OfflineTasksView { .. }));
        assert!(app.offline_refresh_at.is_none());
    }

    #[test]
    fn quick_play_uses_the_same_original_media_as_picker() {
        let mut app = app();
        app.input = InputMode::Normal;
        let info: FileInfoResponse = serde_json::from_str(r#"{"id":"file","name":"fixture","web_content_link":"https://slow.invalid/download","medias":[{"is_origin":true,"is_visible":true,"link":{"url":"https://media.invalid/original"}}]}"#).unwrap();
        let request = app.begin_modal_request(AsyncRequestKind::Play, "file");
        app.result_tx
            .send(OpResult::PlayInfo(request, Ok(info)))
            .unwrap();
        app.poll_results();
        assert!(
            matches!(&app.input, InputMode::ConfirmPlay { dialog } if dialog.option().is_some_and(|o| o.url == "https://media.invalid/original"))
        );
    }
}
