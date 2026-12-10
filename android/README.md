# Android JNI API v1

The arm64 library implements `com.snaix.pikpak.NativeClient.request(String): String` for Android API level 26 and later. This crate compiles the repository's `src/pikpak` modules directly. The JNI target selects its session, challenge and transfer adapters at compile time. The desktop package keeps its own configuration and proactive refresh policy.

## Build and test

Run these commands from a Git checkout, with Rust 1.91 and Android NDK r27d on a Linux or macOS host. Point `ANDROID_NDK_HOME` to the unpacked NDK. Cargo honors `CARGO_HOME`, `CARGO_TARGET_DIR` and `TMPDIR`.

```sh
rustup target add aarch64-linux-android
cargo test --locked --manifest-path android/Cargo.toml
scripts/build-android-core.sh dist
```

The script checks the ELF target, JNI symbol and 16 KiB LOAD segment alignment before copying the raw library. To exercise the Java signature and JSON envelopes on a host with JDK 17+ and Python 3.11+, run `cargo build --locked --manifest-path android/Cargo.toml`, then `python3 android/tests/jni_smoke.py android/target/debug/libpikpak_android.so`. Run `python3 android/tests/folder_stats.py android/target/debug/libpikpak_android.so` to check network requests, fallback and cancellation against a local fixture. Use the host's `.dylib` suffix on macOS or the equivalent path under `CARGO_TARGET_DIR`.

## Release asset

Select the exact asset `pikpaktui-android-arm64-v8a-api1.so` from the [latest formal release](https://api.github.com/repos/Bengerthelorf/pikpaktui/releases/latest). Download the raw bytes over HTTPS from its `browser_download_url` and check their SHA-256 against the asset's `digest` field (`sha256:<hex>`) before loading. The same digest is listed in `sha256sums.txt`. [GitHub release asset fields](https://docs.github.com/en/rest/releases/assets#get-a-release-asset)

Load the verified absolute path with `System.load`. A call with `{"op":"core_info"}` returns a `value` object with integer `api`, the 40-character `upstream` Git commit, the root pikpaktui crate `version`, and `source`. GitHub builds check `GITHUB_SHA` against the checkout. Local builds report `source: "local-worktree"` and the base HEAD, which can have uncommitted changes. The ABI version in the filename is independent of the Android OS API level.

### Maintainer release

Merge the JNI sources, shared protocol changes, tests and workflow into `main`. After CI passes, start from a clean `main` synchronized with `origin/main` and run `./scripts/release.sh X.Y.Z` with the next unused version. The script updates the desktop crate version and lockfile, tests, then pushes the release commit and its tag atomically.

The Android job builds and checks the raw ELF. The tag workflow packages it alongside the desktop binaries, writes `sha256sums.txt` and creates the release. Verify the fixed asset name and the matching SHA-256 in the Releases API and checksum file. Droid can then download the library from that release. The existing crates.io and Homebrew jobs follow the release.

## Requests and replies

A request is a JSON object with an `op` string and operation arguments. Success returns `{"value": ...}`, including `null` for commands. Failures contain `error` and `code`. A login challenge also contains the `challenge` URL. Clients may ignore additional fields in an API v1 response.

| Operations | API v1 behavior |
| --- | --- |
| `core_info`, `init`, `login`, `logout` | `init(path)` reports whether the stored session exists. Complete interactive verification by repeating `login` with the same credentials and `challenge_token`. |
| `files`, `starred`, `trash`, `info`, `links`, `text` | List entries, inspect a file, obtain stream and download URLs, or return a bounded text preview. |
| `folder_stats_begin`, `folder_stats`, `folder_stats_cancel` | Register a caller-generated `scan` key, query by folder `id` (empty for root), then release the key with cancel. A query may omit `scan`. Results contain decimal-string `bytes`, nullable `modified_at` and boolean `is_empty`. Cancelled scans return code `cancelled`. |
| `folder_stats_cached`, `folder_index_sync` | Available when `core_info.value.capabilities` contains `"folder_index"`. Batch-read the last committed folder totals offline, or synchronize the current account's index using a registered scan. |
| `drive_list_cached` | Available when `core_info.value.capabilities` contains `"drive_list_cached"`. Read one folder’s direct children offline. |
| `drive_media_index_version`, `drive_media_index_snapshot`, `drive_media_index_delta` | Available when capabilities contains `"drive_media_index"`. Read a revision or a paged media library tree from the committed account index. |
| `drive_search_cached`, `drive_search_clear` | Available when `core_info.value.capabilities` contains `"drive_search_cached"`. Read a page of filename matches from the current account’s committed index or clear its cached search data. |
| `drive_search_filtered` | Available when `core_info.value.capabilities` contains `"drive_search_filtered"`. Read filtered pages from the current account with a snapshot token. |
| `drive_space` | Available when `core_info.value.capabilities` contains `"drive_space"`. Browse cached folder totals, large files and empty folders. |
| `drive_duplicate_scan`, `drive_duplicate_page` | The `drive_duplicates` capability adds resumable duplicate scans and pages for exact groups, group members and files that need review. |
| `mkdir`, `rename`, `move`, `copy`, `star`, `unstar`, `remove`, `restore`, `destroy`, `empty_trash` | Drive mutations. Code `pending` indicates a mutation may have been accepted, so refresh state before retrying. |
| `offline`, `tasks`, `retry_task`, `delete_tasks`, `account`, `events` | Submit and manage offline tasks, read account information and events. |
| `playback_owner`, `playback_history`, `playback_progress`, `report_playback` | The `playback_history` capability provides account-bound access to PikPak's cloud playback events. |
| `shares`, `share_create`, `share_delete`, `share_open`, `share_folder`, `share_preview`, `share_save` | Manage shares, browse root and nested links, preview shared file metadata, and restore selected IDs. Pass the `share` and `token` returned by `share_open` to subsequent operations; an empty source parent reopens the same linked folder. |
| `download`, `download_folder`, `upload`, `hash` | A file download returns bytes, folder download returns `done` and `failed`, and ordinary upload returns `id` and `instant`. Controlled upload returns `null`. Hash returns the GCID. |
| `transfer_begin`, `transfer_progress` (alias `transfer_status`), `transfer_stop`, `transfer_end` | Register `transfer` and `kind` (`upload` or `download`), pass the key to the transfer, and query or stop it concurrently. End releases the key. Downloads can resume from their partial file. Progress contains `bytes` and `total`, with `stage` on upload. |

The `controlled_upload_progress` capability identifies cores that report progress within each upload part. Upload counters cover the current file. During `Hashing`, `bytes` counts locally hashed bytes. `Preparing upload` resets it to zero. During `Uploading`, it tracks the file offset supplied to the HTTP client, including the active part. A transient part retry restarts at the last confirmed part boundary. `Finalizing on server` begins after OSS acknowledges every part. For `Instant upload`, the server already has the content, so `bytes` is zero and `total` is the file size. The `upload` call returns after server confirmation.

### Cached space analysis

Send `{"op":"drive_space","parent":"","view":"tree","limit":40}` for the root. Use `tree` for direct children with recursive sizes, `largest` for file sizes in the subtree, or `empty_folders` for descendant folders with zero direct children. An existing folder with zero bytes can contain entries. Values use decimal-string byte counts. Rows provide the item and parent IDs for normal directory navigation.

Each response uses one transaction against the current account. `complete` coverage includes the directory subtotal, empty flag, the index's `indexed_at` Unix timestamp, and a `snapshot` token. Pass the token and `next` as `offset` unchanged to fetch another page. If `snapshot_changed` is true, discard the former pages and request offset zero without a token. `partial` coverage provides the last committed subtotal when the older index lacks browsable metadata or a snapshot revision. `unknown` coverage has no subtotal or empty flag. Both return no drill-down rows. Older cores can use the existing folder statistics APIs.

### Cloud download task details

Check for `task_details` in `core_info.value.capabilities`. Both reads use the task `id` from `tasks` and run on a worker. They return the usual JNI success or error envelope.

| Request example | Success value |
| --- | --- |
| `{"op":"task_detail","id":"T"}` | A fresh task in the same format as one row of `tasks`. It includes `id`, `name`, `phase`, integer `progress` (percent), and nullable `file_id`, `file_size` (decimal string in bytes), `message` and `created_time`. Preview fields are optional. |
| `{"op":"task_statuses","id":"T"}` | One page, for example `{"statuses":[{"file_name":"a.mp4","phase":"PHASE_TYPE_RUNNING"}],"next_page_token":"cursor"}`. Core requests up to 100 rows and preserves their server order and fields. Child rows can be sparse. Read `name` or `file_name`, and use `file_id` when supplied. |
| `{"op":"task_statuses","id":"T","page_token":"cursor"}` | The next page. Pass the token unchanged. A null `next_page_token` ends pagination. Stop if a token repeats. A task with no individual statuses can return `{"statuses":[],"next_page_token":null}`. |

The verified task fields provide progress as a percentage. No measured cloud-download speed with a documented unit was identified. Droid should show speed as unavailable and leave progress in percent. The string `params.predict_speed` in the [rclone PikPak model](https://github.com/rclone/rclone/blob/master/backend/pikpak/api/types.go) has no documented unit.

### Controlled file downloads

API 1 clients use the same requests on single-connection and parallel cores. The optional `controlled_download_ranges` capability in `core_info.value.capabilities` identifies parallel support. Core chooses the connection count. Each file with more than 8 MiB remaining and a known size can use up to four simultaneous 8 MiB ranges. Smaller and unknown-size transfers stream on one connection.

1. Register a fresh key with `{"op":"transfer_begin","kind":"download","transfer":"T"}`, then run `{"op":"download","id":"F","path":"/local/data","transfer":"T"}` on a worker. Success returns the file length as an integer in `value`.
2. Poll `{"op":"transfer_progress","transfer":"T"}` concurrently. Its `value` contains integer `bytes` and `total` (zero for an unknown size). During a download, `bytes` includes the starting prefix plus bytes actually received in the current attempt. Discarded in-flight bytes can make it decrease on stop, retry or fallback.
3. To pause or cancel, call `{"op":"transfer_stop","transfer":"T"}`. Wait for the download call to return, then release the key with `{"op":"transfer_end","transfer":"T"}`. Resume with a new key, the same file ID and the same staging path. Keep both `.part` and `.part.meta`. Core appends validated ranges in order and promotes the file on completion.
4. If the CDN ignores bounded ranges, Core tries a single stream from the committed offset. A full HTTP 200 restarts the staging file at zero.

### Download body rate

When the Core advertises `controlled_download_body_rate`, a registered download accepts `{"op":"transfer_body_rate","transfer":"T","bytes_per_second":524288}`. Zero removes the cap. Nonzero rates are 65,536–33,554,432 bytes per second. An upload or an expired transfer key rejects the command. All Range responses for that transfer share one budget. The budget limits application body consumption after HTTP buffering and leaves outstanding requests and the contiguous disk checkpoint intact. The initial rate may be set before starting the download. A stop interrupts both rate waiting and network reads. Old clients continue using the existing API.

### Cloud playback and resume

Check for `playback_history` in `core_info.value.capabilities`. Capture the opaque string returned by `{"op":"playback_owner"}` when opening an account's history or starting playback. This local lookup reads the signed-in PikPak user ID. Pass the captured value as `owner` on every page, lookup and report. Pass it on `links` as well to bind the stream to the same account. Keep it with queued reports and discard stale results when the view changes account. Re-reading the owner in a delayed callback would associate that callback with the new account.

| Request example | Success value |
| --- | --- |
| `{"op":"links","owner":"A","id":"F"}` | The existing stream and download links for F, after checking owner A. |
| `{"op":"playback_history","owner":"A","limit":50}` | An object with `events` in server order (most recently updated first) and `next_page_token`. The default page size is 100, valid range 1–100. Pass a returned token unchanged as `page_token`. A null token ends the listing. |
| `{"op":"playback_progress","owner":"A","id":"F"}` | The first matching event, or `null` after exhausting all pages. A timeout or service failure returns an error. Run this lookup on a worker. A history row already contains its resume position. |
| `{"op":"report_playback","owner":"A","id":"F","position_ms":115900,"duration_ms":162500}` | `true` on HTTP success. Both numbers must be signed 64-bit integers of at least 1000 ms. Core caps position at duration and sends whole seconds rounded down, here `"115"` and `"162"`. Seeking backward can replace a higher position. |

An event has the form `{"event_id":"E","file_id":"F","name":"Movie.mp4","position_ms":115000,"duration_ms":162000,"updated_at":"2026-09-24T09:00:00Z"}`. Missing or unusable times are null. The timestamp is the service's last update time, falling back to creation time when available. The event ID can be null and an unknown name is an empty string. File IDs identify playable files. Event IDs identify individual history records.

Handle `owner_changed` by dropping work for the old account. A session without a stable user ID returns `owner_unavailable`. A signed-out session returns `auth`. Store the original owner with any local resume data and compare it with the current view's owner before applying results.

Serialize reports for each (owner, file ID) and coalesce pending updates to the latest position, including backward seeks. Allow at least 6.5 seconds after one report completes before sending another for that pair. Skip unknown durations and positions below one second. A final update during cooldown should wait for the remaining interval and retain its original owner. HTTP success acknowledges receipt. The service can silently drop closely spaced updates, including writes from another device. The upstream SDK observed a write dropped at 1.5 seconds and applied at 6 seconds. [Upstream measurements](https://github.com/NihilDigit/pikpak-kotlin/blob/c62006b515d35c12cecbc53f0dfd0157e54cab9a/src/commonMain/kotlin/io/github/nihildigit/pikpak/EventEndpoint.kt#L136-L161) · [Piko reporting interval](https://github.com/NihilDigit/piko/blob/1209d514cd44341a17e18b316f868117961baf0d/shared/src/commonMain/kotlin/dev/piko/shared/media/player/PlayHistoryReporter.kt#L34-L45)

The SDK retrieves resume positions through the paginated `TYPE_PLAY` feed. A direct server lookup by file ID is unverified. The SDK also describes deleting event IDs with `POST /drive/v1/events:delete` and clearing playback history with `POST /drive/v1/events:clear` and `{"types":["TYPE_PLAY"]}`. This JNI capability exposes reads and reports. [Upstream event API](https://github.com/NihilDigit/pikpak-kotlin/blob/c62006b515d35c12cecbc53f0dfd0157e54cab9a/src/commonMain/kotlin/io/github/nihildigit/pikpak/EventEndpoint.kt#L93-L188)

### Folder scan hints

Call ordinary `files` to obtain the current directory. Pass optional booleans on `folder_stats_begin`, for example `{"op":"folder_stats_begin","scan":"view-42","root":true,"fresh":true}`. Use `root` for the actual cloud-drive root and `fresh` for an explicit user refresh. Both default to false. Registration and cancellation use local state. Run the subsequent `folder_stats` calls on background workers.

On an account with a saved user ID, the first statistics query on a registration synchronizes the persistent folder index. A cold index needs one paginated whole-drive listing, including when the first view is a nested directory. Later registrations fetch changes since the last completed page. The core commits that page’s server timestamp with the index and overlaps one second on the next query, preserving the server’s timestamp precision and time zone. A successful full reconciliation is due again after 72 hours on the next synchronization, to catch permanent removals the service omitted from its changes. An unusable checkpoint can also require a new full listing. All folders on the same view share this synchronization. At the actual root the core also checks the result against the normal listing already displayed. Ordinary `files` calls continue to fetch and authenticate each listing.

If synchronization fails, existing `folder_stats` callers use the scoped traversal. If the session has no stable account identity the existing in-memory statistics path remains available, including its checked cold-root optimization. A `folder_stats` call without a registration retains its original behavior. Cancel a registration when leaving the view. Explicit refresh cancels earlier registrations, clears the in-memory traversal cache and keeps the last committed durable index for incremental synchronization. Account changes isolate the durable results and invalidate old registrations. Local drive mutations invalidate registrations belonging to the previous directory generation.

### Reading the persistent index

1. Check `core_info` for the optional `folder_index` capability. On a worker, call `{"op":"folder_stats_cached","ids":["","folder-id"]}`. The response maps each requested ID to its last committed statistics or `null` on a miss. The empty string identifies the drive root. A completed empty folder returns `{"bytes":"0","modified_at":null,"is_empty":true}`. This read uses no network, including after an app restart. A hit can predate changes made on another device.
2. To update the snapshot, register a scan and run `{"op":"folder_index_sync","scan":"view-42"}` on a worker. Success returns `{"value":null}`. Batch-read the same IDs again to update the display. Errors and cancellation leave the previous committed snapshot available. The existing `folder_stats_cancel` operation cancels the sync.
3. A manual refresh uses the same incremental synchronization. Pass `"force_full":true` to `folder_index_sync` when deliberately rebuilding the index from a full listing. Use a new registration for the next incremental refresh.

### Listing a folder offline

Call `{"op":"drive_list_cached","parent":"folder-id"}` on a worker. The `parent` string is required. Use `""` for the drive root. The call reads the current account’s last committed `folder_index_sync` snapshot without contacting the server or starting a sync.

The response’s `value` is an array of direct children. Each entry includes `parent_id` and the usual `files` fields `id`, `name`, `kind`, `size`, `created_time`, `modified_time`, `starred` and `thumbnail_link`. The synthetic root never appears in the array. Cached metadata can be stale, including thumbnail URLs.

`{"value":[]}` means the indexed folder is empty. `{"value":null}` means there is no complete readable listing snapshot (including older statistics-only indexes), or the requested ID does not identify a folder reachable from the drive root.

### Local media index

All three operations read the current account’s committed index without contacting the server or scheduling a sync. A successful call returns an object with `state`, `revision`, `entries`, `removed_ids`, and `next_after`. Each entry has the same fields as a `drive_list_cached` entry.

- Call `{"op":"drive_media_index_version"}` to compare the opaque index revision. The revision changes when an indexed entry changes. A successful no-op sync preserves it.
- Call `{"op":"drive_media_index_snapshot","folder_id":"folder-id","limit":500}` to read the selected folder’s descendants, including folders and files. The selected folder itself is excluded. Use `""` or omit `folder_id` for the drive root. A known empty folder returns `ready` with empty arrays. A missing, detached or non-folder ID returns `missing`.
- Call `{"op":"drive_media_index_delta","folder_id":"folder-id","from_revision":"saved-revision"}` to update a previously read tree. Merge `entries` by ID and remove `removed_ids`. Folder entries can change name or parent, which changes the paths through that branch. A branch with descendants crossing the scope boundary can return `reset_required`. Read a fresh snapshot for that scope in this case.

Pass each response’s `next_after` as `after` with the response’s `revision` and the same operation, folder and starting revision. The page size is 1 to 500, with a default of 500. A null cursor ends the sequence. Apply a complete sequence atomically. If a commit supersedes its revision during paging, discard the partial sequence and start again. Use a fresh snapshot when a saved revision has expired or belongs to an earlier account or index. An incomplete or cleared index returns `unavailable` with a null revision.

### Searching the persistent index

Call `drive_search_cached` on a worker to search by case-insensitive filename substring. For example:

```json
{"op":"drive_search_cached","query":"三上","sort":"Recent","descending":true,"folder_stats":false,"limit":300}
```

A `null` value means the account has no complete search snapshot. A page with `count: 0` means a complete snapshot was searched and had no matches. Reads use no network. A page contains:

- `checked_at`, the Unix time in seconds of the last successful index check.
- `count`, the total number of matches across all pages, and `has_next`, which indicates more results.
- `files`, a page of drive entries in the requested order. Entries include `id`, `name`, `parent_id`, `kind`, size, timestamps, star state and thumbnail URL when available. With `folder_stats: true`, matching folders also carry their committed totals.

Choose `Name`, `Created`, `Recent` (modified time), `ContentModified`, `Kind` or `Size` and a page size from 1 to 300. Ordering applies to all matches before the core selects the page. To continue, pass the entire last row as `after` with the same query and sorting options. Start from the first page again after synchronization or a change of sort.

A client can display the first page immediately, refresh a stale index with `folder_index_sync`, then read the first page again. Search and folder statistics share that sync. An older on-disk index can continue serving folder statistics while search awaits its first metadata backfill. Pass `"report_unavailable":true` to `folder_index_sync` to receive the specific code `index_unavailable` for a missing stable account ID or server watermark. Omitting it preserves the API v1 `request` code for that operation. Clients can then use their older listing-based search. A temporary network failure leaves the last committed search snapshot available. Handle the usual `auth` code through the client’s sign-in flow.

Use `{"op":"drive_search_clear"}` to clear the current account’s search cache. A subsequent search awaits a fresh baseline. Previously committed folder statistics remain available.

### Combined offline search

`drive_search_filtered` accepts the same sorting, page size and filename options. Supply at least one filter when `query` is blank.

```json
{"op":"drive_search_filtered","query":"","sort":"Size","descending":true,"limit":100,"filters":{"types":["Video","Image"],"min_bytes":"1048576","max_bytes":"1073741824","time":{"field":"Modified","from":"2026-11-01T00:00:00Z","through":"2026-12-01T00:00:00Z"},"scope":{"parent":"example-folder","recursive":true}}}
```

- `types` accepts any of `Folder`, `Video`, `Image`, `Audio`, `Text` and `Document`. The last category includes other extensions. `directories_only: true` restricts results to folders.
- Byte bounds are inclusive unsigned decimal strings. Size filters use committed subtree totals for folders even when `folder_stats` is disabled.
- Time bounds are inclusive RFC 3339 instants on the entry’s `Created` or `Modified` field. An entry without a valid timestamp for that field does not match the time range.
- `scope.parent` selects a folder, with `""` for the drive root. The default `recursive: false` selects direct children. A recursive search includes descendants of the folder. Omit `scope` to search the entire drive.

All supplied filters apply before counting and pagination. A page with `count: 0` indicates a complete query with no matches. A `null` value indicates an unavailable complete snapshot or a scope that cannot be reached in it. An existing pre-upgrade snapshot remains readable by `drive_search_cached` and becomes available for filtered search when the new index writer initializes its revision.

Continue with the last row as `after` and the response’s `snapshot` value. Keep the same query, filters and sort. If another snapshot has committed, the response contains its first page, the new token and `snapshot_changed: true`. A client should also restart at page one when it changes any query or sorting options.

### Playback links

`links(id)` returns playback candidates in `value.play`. Each entry keeps its `label`, `url`, `available` and nullable `reason`. Only select an available candidate.

When PikPak supplies a nonblank `medias[].media_id`, the entry includes that string as `media_id`. After refreshing the same file, match the selected entry by this ID even if the signed URL or the order of identically labelled entries changes. The optional boolean `is_original` carries the server's explicit `is_origin` flag. Optional positive 32-bit integers `width` and `height` come independently from this candidate's `video` object. Missing metadata is omitted, including on the legacy download-link fallback.
