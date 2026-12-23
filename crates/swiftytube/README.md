# swiftytube (Rust mirror)

Rust translation of [SwiftyTube](https://github.com/686udjie/SwiftyTube), the YouTube Music client used by WoofMusic.

## Rules

- One Swift file = one Rust module, same folder in snake_case: `Networking/InnerTubeClient.swift` → `src/networking/inner_tube_client.rs`. `InnerTubeClient+Actions.swift` → `inner_tube_client_actions.rs` (a second `impl InnerTubeClient` block).
- Keep type names as in Swift (`InnerTubeJSON`, `SAPISIDAuth`) and function/field names in snake_case (`runsText` → `runs_text`), so a Swift diff maps to the Rust file line by line.
- Swift `static let` constants become associated consts in SCREAMING_SNAKE_CASE: `YouTubeClient.webRemix` → `YouTubeClient::WEB_REMIX`, `androidVr1_65_10` → `ANDROID_VR_1_65_10`.
- Swift `enum` namespaces (`enum CountFormat`) become unit structs with associated functions. Swift `extension Int` members become traits on `i64` (`CountFormatInt`, `DurationFormatInt`).
- JSON stays untyped, like Swift's `[String: Any]`: `JsonDict` is `serde_json::Map<String, Value>`. `as_dict`, `as_dict_list` and `as_string` in `inner_tube_decode.rs` stand in for `as?` casts.
- Swift default parameters: endpoints with many of them take an args struct with `Default` (`BrowseArgs`, `SearchArgs`, `NextArgs`, `PlayerArgs`); the others take `Option` arguments in Swift order.
- Swift `throws` becomes `Result<_, SomeError>` with `thiserror`.
- No desktop UI code here. It goes in `crates/app`.

## Replacements for Apple-only code

| Swift | Rust |
| --- | --- |
| `actor InnerTubeClient` | `&self` methods; config and auth behind `Mutex`es that are never held across `.await` |
| `URLSession` | `Session` in `http_client.rs`: `reqwest::Client` (rustls, gzip), or a mock closure for tests |
| `URLError` thrown as is | `InnerTubeError::Transport` / `HttpError::Transport` wrap `reqwest::Error` |
| `os.Logger` | `log` crate, target `SwiftyTube.InnerTube`; `notice` maps to `warn` |
| `CryptoKit` SHA1 | `sha1` crate |
| `NSRegularExpression` | `regex` crate; the lookbehind `(?<=[sh]\d+)-c` in `ArtworkURLs` becomes a capture group |
| `Auth/SecureStore.swift` (Keychain) | `keyring` (Secret Service on Linux, Credential Manager on Windows) through `keyring-core`'s default store. On Windows, an item over its 2560-byte limit is saved in parts |
| `[String: String]` cookies | `BTreeMap`: the `Cookie` header is sorted by name (Swift order is random) |
| `Int.random`, `UUID()` | `random_u64()` in `retry_policy.rs` (std `RandomState`, not cryptographic) |
| `Task.sleep` | `tokio::time::sleep` |
| `Codable` (`AuthState`) | `serde` derive, same JSON keys |
| `Decodable` in `playerResponse` | `serde::de::DeserializeOwned` |
| `Cipher/CipherWebView.swift` (hidden WKWebView) | `cipher/cipher_js_engine.rs`: QuickJS through `rquickjs`; `BROWSER_SHIM` stubs the DOM globals player.js reads while loading |
| `PoToken/PoTokenGenerator.swift` (WKWebView + `po_token.html`) | `po_token_generator.rs` always fails: BotGuard rejects attestation outside a browser |
| `actor PlayerConfigStore`, CipherWebView's `loadTask` | a `tokio::sync::Mutex` held for the whole call |
| `Bundle.module` `player_configs.json` | `src/player_configs.json`, compiled in with `include_str!` |
| `Documents/Player` (player.js cache) | `$XDG_CACHE_HOME` (or `~/.cache`) / `%LOCALAPPDATA%`, then `WoofMusic/Player` |
| `async` closures in `StreamResolveProviders` | `Arc<dyn Fn(..) -> BoxFuture<_>>`; `StreamResolveProviders::live()` wires the cipher |
| `any Error` rethrown by `StreamResolver` | `StreamError::InnerTube` / `StreamError::Cipher` |
| PoToken `Task` started before the fallback loop | minted when the first token client is reached |
| `Notification.Name.durationDidUpdate` | not ported yet (R4, when a screen listens) |
| `removingPercentEncoding`, `.urlQueryAllowed` | `percent-encoding` crate |
| `Data(base64Encoded:)` | `base64` crate |
| `protocol LibrarySyncStore` (`async throws`) | sync trait `LibrarySyncStore` (`&self`, `Result<_, StoreError>`): it does no network I/O |
| Trop's GRDB `LibrarySyncStore` | Trop's rusqlite `TropLibraryStore` (`crates/trop`); the sync tests use `MemoryLibrarySyncStore` in `tests/support/` |
| `UserDefaults` in `IncrementalSyncService` | a JSON object file; `default_defaults_path()` is `$XDG_DATA_HOME` (or `~/.local/share`) / `%APPDATA%`, then `WoofMusic/sync_defaults.json` |
| `Date` in sync models | `std::time::SystemTime` |
| `MutationError`, `NSError` and `any Error` thrown by sync services | `SyncError` |
| `actor` sync services | `&self` methods; `MutationService`'s orphan-repair state behind a `Mutex` never held across `.await` |
| `onLikesRefresh: (() async -> Void)?` | `impl Future<Output = ()>`; pass `async {}` for none |
| `PlaylistDetailService(client:store:)` | `PlaylistDetailService::new(client)`; `fetch_playlist` takes the store |

`SecureAuthStore` (in `secure_store.rs`) is not in Swift: it stores one JSON `AuthState` and implements `AuthStateProvider`, as the Dart translation did.

## Status

Translated: `Core/`, `Networking/`, `Formatting/`, `Streaming/`, `Cipher/`, `PoToken/`, `Sync/`, and from `Auth/`: `AccountInfo`, `AuthState`, `AuthStateProvider`, `CookieParser`, `SAPISIDAuth`, `SecureStore`, `SessionImporter`.

Not yet, each in its own folder when its milestone starts:

| Folder / file | Milestone |
| --- | --- |
| `Auth/CookieHarvest`, `LoginWebviewHarvest`, `SessionTokenRefresher` (webview login) | R5 |
| A working `PoTokenGenerator` (needs the R5 webview) | R5 |
| `YouTube/` main-YouTube parsers, `CommentsParser+Report` | not planned |

`LibraryBrowseParser::extract_continuation_token` differs from Swift on purpose: it also finds the token of a shelf outside an `itemSectionRenderer`, and one in a grid's last item. Without them the sync takes the first page for the whole library and removes the rest. Keep this when updating.

SwiftyTube now keeps its files in `Shared/`, `Music/` and `YouTube/`. This crate keeps the older folders: `Music/Sync/` and `Music/Parsers/` files go in `src/sync/` (`YouTubeMusicWatchParser.swift` → `youtube_music_watch_parser.rs`).

Not ported from 0.1.5 (`SWIFTYTUBE_COMMIT` is past them; port them from `git log` when wanted): audio track language choice (`AudioTrack`), the video height cap, brand channel `pageId` and multi-login `authUser`, `trustRecentlyValidatedClients`, the on-disk `DurationCache`, playlist description and privacy edits, comment attachments and replies, and the video-site features (Shorts, live chat, posts, feeds).

Not ported from 0.1.7:

- Asking again as a new guest when YouTube refuses or bot-checks one: it works around YouTube's bot check, so this crate must not have it. A bot-checked client goes on to the next one in the chain, and the bot check is the reported reason.
- `Shared/Streaming/Sabr/`: a second streaming protocol; the app plays plain stream URLs.
- TV sign-in, with its token in `RequestBuilder`, `PlayerRequestOptions`, `StreamCache` and `StreamFallback`: the app signs in through YouTube Music.
- Song uploads, with `ClientFallbackChain.uploads`: the app has no uploads.
- Custom playlist cover edits: the app sends covers itself (`playlist_cover_uploader.rs` in `crates/trop`). `PlaylistEditAction` has no move actions either, as the app builds its own.
- The YouTube Music page parsers and models (home, explore, album, item, podcast): `crates/trop` has its own. Of `YouTubeMusicPlaylistParser`, only `headerSongCount` is ported.
- `YouTubeURLParser`, `mediaContentLength`, `HLSMultivariantPlaylist.variant(for:)` and `singleVariant`: nothing here uses them.
- The YouTube video-site features in `YouTube/`: this is a music app.

From `YouTube/`, `CommentModels` and `CommentsParser` are translated. The Report flow (`reportParams`, `CommentsParser+Report`) is left out, as WoofMusic has no Report item.

## Tests

`cargo test -p swiftytube` runs offline against `crates/fixtures/` and a mock session, including the QuickJS cipher on a small fake player.js. `cargo test -p swiftytube -- --ignored` also calls YouTube Music anonymously.

## Updating

`/SWIFTYTUBE_COMMIT` holds the SwiftyTube commit translated so far.

1. In the SwiftyTube repo: `git diff $(cat /path/to/SWIFTYTUBE_COMMIT)..<new> -- SwiftyTube/`
2. Translate each changed hunk into the matching Rust file.
3. Write the new commit hash into `SWIFTYTUBE_COMMIT`.
