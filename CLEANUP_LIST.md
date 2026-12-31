# Cleanup List (Unwanted / Unused Files & Folders)

> Saved for later removal. **Nothing has been deleted yet.**
> `winbar-native/` is your product (MIT). `infinity-v4/` is reference-only (GPL-3.0) and is already ignored in `.gitignore` — **do not push it to GitHub**.

## Reference-Only / Do Not Push
- `infinity-v4/` — GPL-3.0 reference repo derived from Smooth. Already ignored via `.gitignore:25`. Delete locally whenever you no longer need it for reference.

## Unused / Leftover Folders at Repo Root
- `v3/` — Empty leftover directory at root.
- `.venv/` — Local Python virtual environment from earlier Python builds (only keep if still needed for scripts/yt-dlp).
- `docs/` — Already ignored in `.gitignore:24` (review before deleting).

## Unused / Leftover Code in `winbar-native/`
- `winbar-native/src/widgets/render/notif_icons.rs` — Leftover after the Notifications widget was removed.
- `winbar-native/src/settings/render/taskbar_page.rs` — Currently unreachable because the `Taskbar` tab is locked (`Soon`) in Settings; keep only if you plan to re-enable Taskbar customization later.
- `winbar-native/crates/ib-platform/src/taskbar/live.rs` — Taskbar registry/live-apply backend tied to the disabled `Taskbar` tab; review when you revisit Taskbar customization.

## Temporary / Scratch Files
- `%TEMP%\WinBar-share-*.png` — Temporary drag-out clipboard screenshots (auto-cleaned after 24 hours).

