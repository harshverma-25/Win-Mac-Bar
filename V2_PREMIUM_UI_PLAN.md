# WinBar v2 Premium Glass UI Plan

> **Audience:** Antigravity
> **Scope:** Improve the current WinBar v2 UI only. Do not start a v3 migration, change the feature set, or replace the PyQt6 architecture.
> **Design reference:** `assets/ss/` for current WinBar behavior; the user-provided WinBar screenshot for baseline; the user's PixelPerch screenshot for glass/material direction. Borrow the material qualities, not PixelPerch's layout, iconography, branding, or product design.

## Product direction

Make WinBar feel like a polished Windows desktop utility with a macOS-inspired glass language: lighter visual weight, clearer hierarchy, calm depth, and purposeful motion. Preserve the current compact menu bar, widgets, shortcuts, settings, and taskbar behavior. The goal is to improve the surface and interaction quality without making the app harder to read or slower.

## Screenshot review

The current screenshot has a useful foundation: a compact top bar, familiar status controls, clear left/right grouping, and a media popup with search, playback, and queue areas.

The popup looks like a mostly solid dark card. Its search field, tabs, media card, progress row, transport controls, and track list read as separate stacked boxes. The bright Brave artwork is the strongest object, even though the user is listening to a track. Small status labels on the bar are crowded together. These are the main visual opportunities.

The current implementation already has Acrylic support, popup entrance/exit animation, hover animation, popup height animation, motion preferences, seven themes, and compact layout presets. Build on those systems instead of adding an unrelated visual framework.

## PixelPerch glass direction

The reference image's premium feel comes from several things working together:

- A broad, dark plum-tinted surface that still lets the wallpaper color and light show through.
- Strong backdrop blur behind the panel, so wallpaper details become soft color fields instead of competing with text.
- A large, continuous rounded shell with a quiet edge and shadow. The panel does not look like a stack of individually outlined boxes.
- A warm coral accent used selectively for active progress and a small source badge. Most controls stay white or muted lavender.
- Clear contrast between the panel and the desktop, while the material itself remains translucent.

Apply this to WinBar's existing bar and popup shapes. Do not copy PixelPerch's huge centered music layout into WinBar. Keep WinBar's bar and popup geometry, but make each popup surface feel like the same tinted glass family. Its README notes that the glass becomes a denser see-through tint on systems without blur; WinBar should use the same principle for its fallback. [PixelPerch README](https://github.com/Rover1218/PixelPerch) · [PixelPerch implementation notes](https://github.com/Rover1218/PixelPerch/blob/main/CLAUDE.md).

For the first WinBar pass, enable popup blur for fresh installs and compare the current `MacPopup` Acrylic tint/fill against the reference. The initial code drew a `0.78` surface alpha when blur was active; the first implementation pass has reduced the Adaptive Glass alpha to `0.60` dark / `0.70` light and changed the default dark popup tint to muted plum. Keep those values only if matched Windows screenshots confirm visible wallpaper color with readable text. Do not make the whole panel more transparent if the wallpaper is not blurred or if contrast drops.

Relevant current implementation:

- `winbar/config.py`: Fresh-install defaults are now `popup_blur=True`, `bar_opacity=0.48`, and `item_spacing=2`. Explicit values in saved configs remain preserved by sanitization.
- `winbar/popups/base.py`: shared popup surface, DWM Acrylic, shadow, and popup motion.
- `winbar/appbar.py`: Acrylic and rounded window helpers.
- `winbar/theme.py`: theme tokens and seven existing presets.
- `winbar/ui/motion.py`: shared animation duration and reduced-motion support.
- `winbar/ui/media_popup.py`: media search, artwork, playback, and queue layout.
- `winbar/bar_window.py`: top bar layout, widget grouping, and overflow.
- `winbar/settings_window.py`: appearance controls and live bar preview.

## Visual rules

1. **Use layered materials.** Match the PixelPerch reference with a tinted blurred shell, faint top/outer edge highlight, quiet shadow, and subtly differentiated inner surfaces. Avoid outlining every row.
2. **Tune blur and tint together.** Wallpaper should be visible as soft color and light through the shell. Text and icons must remain readable over both bright and dark wallpapers. Never use raw transparency as a substitute for blur.
3. **Use color with intent.** Keep neutral glass as the base. Use the active theme/accent for selected controls and a low-opacity media-art tint for the media surface. Avoid neon borders or large saturated glows.
4. **Keep a consistent shape system.** Define tokens for shell radius, card radius, control radius, border alpha, surface alpha, spacing, and shadow. Use the same values across popup families, then allow intentional exceptions only when documented.
5. **Keep type hierarchy clear.** Use one title style, one primary value style, one secondary metadata style, and one quiet caption style. Do not shrink important labels to make a crowded layout fit; use elision with a way to inspect the full value.
6. **Treat missing media art intentionally.** If real cover art is unavailable, use a small branded source badge plus a neutral music illustration/gradient. Do not promote a browser icon to the size of album art.
7. **Make the bar breathe.** Keep useful spacing between groups. Prioritize clock, volume, battery, connectivity, search, and Control Center. Put lower-priority stats and utilities in Overflow when needed.

## Animation rules

- Reuse the current `motion_mode` system (`expressive`, `crisp`, `reduced`). Every new transition must respect it.
- Popup entrance: one coordinated opacity and position/scale transition, around 180–230 ms, with a calm ease-out. Exit should be shorter. Avoid bounce and overshoot.
- Hover and press: quick color/opacity change and a subtle scale or highlight response. Do not animate the whole layout for a simple hover.
- Async content: fade or height-adjust only when content arrives; reserve space where possible to prevent layout jumps.
- Media: crossfade artwork and tint changes. Animate the visualizer only during playback and stop it when paused or hidden.
- Do not add permanent particles, pulsing borders, or an animation timer that redraws the whole app while idle.
- In reduced-motion mode, remove positional movement and scale changes; state changes must still be visible.

## Phases and completion gates

Antigravity must finish and verify each phase before starting the next. Keep each task small. After any failure, fix it and rerun the affected checks. Do not mark work done from screenshots alone or from tests alone.

### Phase 0 — Capture baseline and inspect current UI

- Run the current 77-test suite and record the exact result before changing UI code.
- Capture the bar, Control Center, media popup, and one utility popup at the same display scale and theme as the reference screenshot.
- Capture one bright wallpaper and one dark wallpaper. Include 100% and 150% scaling if available.
- Record current default config values and identify existing user settings that must remain untouched.
- Inventory current popup blur, animation, focus, keyboard, and reduced-motion behavior before editing.

**Exit gate:** Baseline screenshots, display scale, theme, and test output are recorded; exact scope is limited to visual/material changes.

### Phase 1 — Glass material and defaults

- Enable popup Acrylic by default for fresh installs, while keeping a user-facing off switch and an opaque fallback.
- Reconcile the fresh-install `bar_opacity` default with the Settings slider fallback. Preserve already saved configs and validate the migration path.
- Tune popup surface alpha, plum/neutral tint, blur, edge highlight, and shadow in the shared popup shell against the PixelPerch reference. First implementation pass is in place: dark Adaptive Glass uses a muted plum tint and `0.60` panel alpha over Acrylic (`0.70` in light mode). Tune the bar surface separately so its content stays crisp.
- Ensure the no-blur fallback still has readable contrast and deliberate depth.
- Test every theme preset with both bright and dark wallpaper captures.
- Use a wallpaper with visible color/detail behind the popup so the screenshots prove actual translucency and blur rather than a dark panel on a dark wallpaper.

**Exit gate:** The wallpaper is visibly softened through the popup glass in a matched screenshot; the panel still separates clearly from the desktop; text remains readable; fallback looks intentional; existing config values survive upgrade; no popup placement or click behavior changes.

### Phase 2 — Shared visual tokens and controls

- Review tokens in `theme.py` and centralize surface levels, border alpha, radii, spacing, and text colors rather than adding per-widget CSS values.
- Standardize search fields, tabs, cards, separators, buttons, sliders, badges, focus rings, and disabled/loading states.
- Keep selected states distinct from hover states. Give keyboard focus a visible outline in every theme.
- Verify controls at normal and high DPI without clipping, fuzzy icons, or truncated accessible names.

**Exit gate:** Bar, Control Center, media, and at least one utility popup use the shared token/control rules; all seven themes remain readable.

### Phase 3 — Media popup hierarchy

- Keep search and Player / Up Next / Local navigation easy to find, but reduce the feeling of stacked boxed regions.
- Make track title and artist the primary content. Use real album art when present; use a calmer fallback when absent.
- Give playback controls a single clear group and make progress state readable without a permanently thick white line.
- Refine queue rows: consistent thumbnail size, title/artist hierarchy, clear current/queued state, and full-title access on hover/focus.
- Add gentle crossfade for track/art changes and a restrained ambient tint sampled from the art. Do not tint the entire desktop popup strongly.
- Preserve every search, queue, playback, local library, dismiss, and source-switch interaction.

**Exit gate:** Media popup reads as a music surface even when the source is a browser and art is missing; long titles remain accessible; all existing actions still work.

### Phase 4 — Bar hierarchy and responsive layout

- Refine spacing into clear left, status, and utility groups. Use consistent widget hit-target height and align text/icon baselines.
- Reduce visual priority of secondary CPU/RAM labels when the bar is busy. Keep essential actions easy to locate.
- Use existing compact presets and responsive Overflow. Ensure hidden widgets appear in Overflow in a predictable order and return when screen width allows.
- Compare the default, Compact, and Minimal layouts on 1366×768 and 1920×1080 at 100% and 150% scaling.

**Exit gate:** No overlap or clipping; clock and core controls stay usable; Overflow can be discovered and keyboard activated; a wider display restores moved widgets.

### Phase 5 — Motion and final polish

- Apply a small motion vocabulary across popup open/close, tab changes, hover/press, toggles, sliders, and async content.
- Use consistent timing and easing; avoid multiple competing animations in one region.
- Test `expressive`, `crisp`, and `reduced` modes. Verify hidden popups do not continue animating or polling for decorative effects.
- Check focus, keyboard navigation, Narrator names/states, and contrast after the material changes.

**Exit gate:** Motion feels coordinated and subtle; reduced-motion mode is calm; no idle animation cost; controls remain keyboard and screen-reader usable.

## Current implementation status

- Phase 1 and Phase 2 code are implemented in `config.py`, `theme.py`, `popups/base.py`, and `ui/controls.py`.
- Phase 3 and Phase 5 code are implemented in `ui/media_popup.py` and `ui/motion.py`; Phase 4 responsive overflow and spacing are implemented in `bar_window.py` and `config.py`.
- The glass tuning in this pass is code-complete but still needs live Windows screenshots on bright and dark wallpapers, all presets, and 100% / 150% scaling. Offscreen tests cannot confirm DWM Acrylic appearance.
- Latest automated verification is recorded in `AUDIT_REPORT.md`; rerun it after any additional changes.

## Verification checklist for every UI slice

From the repository root:

```powershell
$env:QT_QPA_PLATFORM = 'offscreen'
.\.venv\Scripts\python.exe -m unittest discover -s tests -v
.\.venv\Scripts\python.exe -m ruff check winbar
```

Then launch WinBar and verify the changed UI on Windows. Capture before/after images at identical size, scale, theme, and wallpaper. Record the changed files, exact commands/results, manual checks, and remaining limitations in `AUDIT_REPORT.md`.

Do not call a visual phase complete if only the offscreen tests passed. Offscreen tests cannot prove Acrylic rendering, DWM fallback, high-DPI appearance, real radio state, Narrator behavior, or interaction feel.

## Antigravity task prompt

Use this prompt for one slice at a time:

```text
Read V2_PREMIUM_UI_PLAN.md and inspect the current v2 code and git diff.
Implement only Phase [N], slice [specific item]. Do not migrate to v3 or alter unrelated feature behavior.
Reference files: [exact paths]. Preserve all current shortcuts, settings, persistence, and actions.
Use existing theme tokens, shared popup shell, controls, and motion preferences. Add no new animation framework.
Before editing, list the current behavior and the exact files you expect to change.
After editing, run the listed tests and Ruff check, launch WinBar on Windows, and capture before/after screenshots at matching scale and theme.
Fix failures and repeat the checks until this slice passes. Update AUDIT_REPORT.md with evidence and remaining manual checks. Do not mark unverified hardware or accessibility behavior complete.
``` 

## Explicitly avoid

- Rewriting WinBar in Rust/Tauri or replacing PyQt6 for this UI pass.
- Adding more widgets while visual hierarchy and materials are being tuned.
- Turning every surface transparent or adding neon outlines and large glows.
- Replacing the existing theme system with unrelated hard-coded colors.
- Adding continuous animation that runs while the user is idle.
- Changing system-control semantics, taskbar behavior, defaults for existing users, or data formats as part of a visual-only slice.

