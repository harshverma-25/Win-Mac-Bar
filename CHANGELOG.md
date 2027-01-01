# Changelog

All notable changes to **Infinity Bar** are documented in this file.

## [3.0.13] - 2027-01-01

### Fixed & Improved
- Fixed `windows::core::Error::from_win32()` → `from_thread()` build errors in `stream_proxy.rs` and `clipboard.rs` (`windows-result 0.4.1`).
- Updated media playback backend, `stream_proxy`, `ytdlp`, `smtc`, `component`, and `ib-media/process.rs` for smoother streaming and reliability.
- Refined Home/Profile panel (`user_popup.rs`, `user.rs`), clipboard (`clipboard.rs`), screenshot (`screenshot.rs`, `capture_anim.rs`), and bar popup handling.

## [3.0.12] - 2027-01-01

### Security & Reliability
- Added `signature_v2` manifest signing covering both installer and standalone `InfinityBar.exe` URLs, sizes, and SHA-256 digests (kept legacy `signature` for v3.0.x clients).
- Deferred `.bak` backup deletion until after startup health acknowledgment and handover watcher exit using non-blocking background retries; logged critical rollback errors explicitly.
- Moved production user data to `%LOCALAPPDATA%\InfinityBar` with non-destructive first-run migration from `.winbar-v3-dev`, while keeping debug and local `target\` release builds isolated.
- Decoupled automatic update checks from system-tray visibility, guarded against duplicate workers, and applied the toggle live without restarting.
- Captured bounded redacted `curl.exe` `stderr` with classified proxy/DNS/network/timeout/TLS messages for `yt-dlp` downloads.
- Updated uninstaller to send graceful `WM_CLOSE` to `WinBarV3UnifiedTopBar` before fallback `taskkill`, keep user data by default, and optionally offer to remove `%LOCALAPPDATA%\InfinityBar`.
- Fixed `release.yml` prerelease detection (`contains(github.ref_name, '-')`).

## [3.0.11] - 2027-01-01

### Fixed
- Fixed automatic `yt-dlp` installation, setup status UI, and music playback lifecycle across standalone `InfinityBar.exe` and Inno Setup builds.

## [3.0.10] - 2027-01-01

### Fixed
- Fixed `Update check failed: Invalid base64 public key` caused by a leading UTF-8 BOM in `winbar-native/res/update-key.txt` (both stripped the BOM in `embedded_public_key_b64()` and rewrote the key file without a BOM).
- Added regression test `embedded_public_key_decodes_to_64_bytes`.

## [3.0.9] - 2027-01-01

### Changed & Optimized
- **Lower CPU usage during media playback:** tightened animation timer gating (`sync_media_spin_timer`) so bar/popup redraws and animations pause when not needed.
- **Music player & media pipeline improvements:** updated `ib-media` (`anim`, `art`, `backend`, `player_tab`, `smtc`, `stream_proxy`, `ytdlp`, `ytdlp_worker`), `ib-render` (`compositor`, `text`), and bar/popup scheduling (`bar_anim`, `paint`, `popup_media`, `popup_widgets`, `startup`, `window_proc`, `sys_stats_anim`).
- **Component updater module:** added `ib-updater/src/updater/component.rs` while preserving standalone `InfinityBar.exe`, optional Inno Setup installer, automatic `yt-dlp` download, and ECDSA P-256 signed update manifests.

### Fixed
- Fixed `MotionMode::Reduced` path resolution in `popup_media.rs`.
- Fixed mutable borrow for `draw_item` closure in `paint.rs` when computing bar marquee width.

## [3.0.8] - 2026-12-31

### Added
- Standalone `InfinityBar.exe` (~5.3 MB) with no installation wizard and optional Inno Setup installer (~3.75 MB).
- Background `yt-dlp.exe` download to `%LOCALAPPDATA%\InfinityBar\components\` with official `SHA2-256SUMS` and PE header verification.
- Pure-Rust silent `--update-handover` self-updater with explicit UI health acknowledgment and automatic `.bak` rollback.
- ECDSA P-256 signed update manifest enforcement in the stable GitHub Actions release workflow.

### Fixed
- Retried late browser SMTC thumbnails, raised the thumbnail size cap to 2 MB, and stabilized bar bitmap cache keys.
- Fixed Inno Setup `AppId` brace check in `.github/workflows/release.yml`.

