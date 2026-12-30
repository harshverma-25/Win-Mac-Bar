use super::paint_primitives::*;
use super::*;

impl UnifiedBarState {
    pub(super) fn active_app_short(&self) -> String {
        self.runtime
            .active_app
            .ok_ref()
            .map(|a| a.app_name.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or("Desktop")
            .to_owned()
    }

    pub(super) fn widget_width(&mut self, wid: &str) -> f32 {
        match wid {
            "user" => 28.0,
            "active_app" => {
                let name = self.active_app_short();
                let style = TextStyle {
                    family: DEFAULT_FONT_FAMILY,
                    size_dip: FONT_BODY,
                    semibold: true,
                    centered: false,
                };
                let tw = self.text.measure_width(&name, style).min(156.0);
                (8.0 + tw + 8.0).clamp(52.0, 172.0)
            }
            "media" => {
                let style = self.runtime.config().media_bar_style;
                let has_session = self.runtime.media.snapshot.has_session
                    || self.runtime.media.snapshot.is_loading;
                let has_title = has_session && !self.runtime.media.snapshot.title.is_empty();
                // Mini Frosted Capsule + Idle Wave (~100 DIP) — zero dead Prev/Play/Next buttons!
                if !has_session {
                    return 100.0;
                }
                let is_hov = self.hovered == Some("media");
                let dismiss_extra = if is_hov { 20.0 } else { 0.0 };
                match style {
                    MediaBarStyle::DynamicIcon => 28.0 + dismiss_extra,
                    MediaBarStyle::Controls => 104.0 + dismiss_extra,
                    MediaBarStyle::Compact => {
                        if has_title {
                            let shown = crate::ui::layout::elide_text(
                                &self.runtime.media.snapshot.title,
                                18,
                            );
                            let tw = self.text.measure_width(
                                &shown,
                                TextStyle {
                                    family: DEFAULT_FONT_FAMILY,
                                    size_dip: FONT_CAPTION + 0.5,
                                    semibold: false,
                                    centered: false,
                                },
                            );
                            let lead = if self.runtime.config().media_show_art {
                                28.0
                            } else {
                                12.0
                            };
                            (lead + tw + 80.0 + dismiss_extra).clamp(138.0, 258.0)
                        } else {
                            104.0 + dismiss_extra
                        }
                    }
                    MediaBarStyle::Full => {
                        if has_title {
                            let shown = crate::ui::layout::elide_text(
                                &self.runtime.media.snapshot.title,
                                26,
                            );
                            let tw = self.text.measure_width(
                                &shown,
                                TextStyle {
                                    family: DEFAULT_FONT_FAMILY,
                                    size_dip: FONT_CAPTION + 0.5,
                                    semibold: false,
                                    centered: false,
                                },
                            );
                            let lead = if self.runtime.config().media_show_art {
                                28.0
                            } else {
                                12.0
                            };
                            (lead + tw + 82.0 + dismiss_extra).clamp(168.0, 324.0)
                        } else {
                            124.0 + dismiss_extra
                        }
                    }
                }
            }
            "sys_stats" => 52.0,
            "search" => 30.0,
            "control_center" => {
                let icon_sz = (self.bar_height * 0.57).clamp(16.0, 19.0);
                let item_gap = 6.0 + self.runtime.config().item_spacing.clamp(0, 12) as f32;
                let step = icon_sz + item_gap;
                let bt_w = if matches!(self.runtime.bt_radio.ok_ref(), Some(RadioStateKind::On)) {
                    step
                } else {
                    0.0
                };
                let bat_w = if self.runtime.battery.ok_ref().is_some_and(|b| b.has_battery) {
                    if self.runtime.config().show_battery_percent {
                        62.0
                    } else {
                        30.0
                    }
                } else {
                    0.0
                };
                // Symmetrical padding + identical gap rhythm to standalone top-bar widgets.
                let pad = 6.0;
                pad + bt_w + step + step + bat_w + pad
            }
            "clock" => {
                let (t, d) = self.last_clock.clone();
                let tw = self.text.measure_width(
                    &t,
                    TextStyle {
                        family: DEFAULT_FONT_FAMILY,
                        size_dip: FONT_BODY + 0.5,
                        semibold: true,
                        centered: false,
                    },
                );
                let dw = if d.is_empty() {
                    0.0
                } else {
                    self.text.measure_width(
                        &d,
                        TextStyle {
                            family: DEFAULT_FONT_FAMILY,
                            size_dip: FONT_BODY,
                            semibold: false,
                            centered: false,
                        },
                    )
                };
                let sep = if d.is_empty() { 0.0 } else { 16.0 };
                // 14px mini watchface dial + 6px gap + text + generous horizontal breathing room
                (20.0 + tw + sep + dw + 30.0).max(114.0)
            }
            "weather" => {
                if self.widget_weather_cache.is_some() {
                    64.0
                } else {
                    30.0
                }
            }
            "notifications" => {
                if self.notif_state.badge_label().is_some() {
                    36.0
                } else {
                    30.0
                }
            }
            "tools" => {
                if self.widget_timer.status == crate::widgets::timer::TimerStatus::Idle {
                    68.0
                } else {
                    108.0
                }
            }
            "timer" => {
                if self.timer_ui.anim.bar_width_seeded {
                    self.timer_ui.anim.bar_width_cur.clamp(30.0, 90.0)
                } else {
                    match self.widget_timer.status {
                        crate::widgets::timer::TimerStatus::Idle => 30.0,
                        crate::widgets::timer::TimerStatus::Expired => 70.0,
                        crate::widgets::timer::TimerStatus::Running
                        | crate::widgets::timer::TimerStatus::Paused => 78.0,
                    }
                }
            }
            _ => 30.0,
        }
    }

    pub(super) fn group_width(&mut self, ids: &[&str]) -> f32 {
        if ids.is_empty() {
            return 0.0;
        }
        let item_gap = 6.0 + self.runtime.config().item_spacing.clamp(0, 12) as f32;
        let sum: f32 = ids.iter().map(|id| self.widget_width(id)).sum();
        let gaps = item_gap * (ids.len().saturating_sub(1) as f32);
        sum + gaps + 20.0
    }

    pub(super) fn render_bar(&mut self) -> Result<()> {
        let tok = self.runtime.tokens();
        let style = self.runtime.effective_bar_style();
        let cfg_opacity = self.runtime.config().bar_opacity as f32;
        let cfg_blur = self.runtime.config().blur_strength;
        let cfg_radius = self.runtime.config().corner_radius;
        let cfg_corner_style = self.runtime.config().corner_style;
        let blur_active = !tok.high_contrast && self.transparency_on && cfg_blur > 0;
        let glass = resolve_glass_for_tokens(
            if blur_active {
                GlassMaterial::Frosted
            } else {
                GlassMaterial::Solid
            },
            &tok,
            cfg_opacity,
            cfg_blur,
            GlassSurface::Bar,
            true,
            self.transparency_on,
        );
        self.host.apply_glass(&glass)?;

        let groups = resolve_bar_groups(&self.runtime.config().layout);
        let drag_bar_h = self.bar_height;
        let drag_bar_w = self.screen_w;
        let drag_overlay = self
            .bar_drag
            .as_ref()
            .filter(|d| d.dragging)
            .map(|d| (d.wid, d.anchor, d.cur_x, d.drop_x));
        let left_w = self.group_width(&groups.left);
        let center_w = self.group_width(&groups.center_items);
        let show_update_pill = self.available_update.is_some() || self.bar_update_downloading;
        let update_pill_w = 72.0_f32;
        let update_reserve = if show_update_pill {
            update_pill_w + (self.runtime.config().item_spacing.clamp(2, 16) as f32)
        } else {
            0.0
        };
        let right_w = self.group_width(&groups.right) + update_reserve;
        let geometry_key = (
            style,
            [
                self.screen_w.to_bits(),
                self.bar_height.to_bits(),
                left_w.to_bits(),
                center_w.to_bits(),
                right_w.to_bits(),
            ],
        );
        let geom = if let Some((key, geom)) = &self.geometry_cache {
            if *key == geometry_key {
                geom.clone()
            } else {
                compute_bar_geometry(
                    style,
                    self.screen_w,
                    self.bar_height,
                    left_w,
                    center_w,
                    right_w,
                )
            }
        } else {
            compute_bar_geometry(
                style,
                self.screen_w,
                self.bar_height,
                left_w,
                center_w,
                right_w,
            )
        };
        self.geometry_cache = Some((geometry_key, geom.clone()));

        let dpi = self.dpi;
        let scale = dpi.max(96) as f32 / 96.0;
        let top_pad = self.top_pad;
        let pill_radius_for = |h: f32| -> f32 {
            use crate::config::schema::CornerStyle;
            match cfg_corner_style {
                CornerStyle::Sharp => 0.0,
                CornerStyle::Soft => (cfg_radius.max(2) as f32).min(6.0).min(h * 0.5),
                CornerStyle::Rounded => {
                    if cfg_radius <= 0 {
                        h * 0.5
                    } else {
                        (cfg_radius as f32).clamp(2.0, h * 0.5)
                    }
                }
            }
        };
        let blur_rgb = crate::render::glass::acrylic_tint_rgb(tok.bar_bg_rgb, tok.is_dark);
        let eff_acrylic_alpha =
            crate::render::glass::acrylic_tint_alpha(cfg_opacity, cfg_blur, tok.is_dark);
        if blur_active {
            crate::render::win32_blur::apply_window_acrylic(
                self.bar_hwnd,
                blur_rgb,
                eff_acrylic_alpha,
                cfg_blur,
            );
        } else {
            crate::render::win32_blur::clear_window_blur(self.bar_hwnd);
        }
        match geom.style {
            BarStyle::Docked => {
                crate::render::win32_blur::apply_window_corner_preference(self.bar_hwnd, 4.0);
                crate::render::win32_blur::apply_window_region_rects(self.bar_hwnd, &[]);
                self.host.set_backdrop_regions(&[])?;
            }
            BarStyle::Floating => {
                crate::render::win32_blur::apply_window_corner_preference(self.bar_hwnd, 0.0);
                let r = Rect::new(
                    geom.bar_bounds.x,
                    geom.bar_bounds.y + top_pad,
                    geom.bar_bounds.w,
                    geom.bar_bounds.h,
                );
                let rad = pill_radius_for(r.h);
                let regs = [(
                    r.x * scale,
                    r.y * scale,
                    r.w * scale,
                    r.h * scale,
                    rad * scale,
                )];
                crate::render::win32_blur::apply_window_region_rects(self.bar_hwnd, &regs);
                self.host.set_backdrop_regions(&regs)?;
            }
            BarStyle::Islands => {
                crate::render::win32_blur::apply_window_corner_preference(self.bar_hwnd, 0.0);
                let mut regions = Vec::with_capacity(3);
                for isl in [geom.left_island, geom.center_island, geom.right_island]
                    .into_iter()
                    .flatten()
                {
                    let r = Rect::new(isl.x, isl.y + top_pad, isl.w, isl.h);
                    let rad = pill_radius_for(r.h);
                    regions.push((
                        r.x * scale,
                        r.y * scale,
                        r.w * scale,
                        r.h * scale,
                        rad * scale,
                    ));
                }
                crate::render::win32_blur::apply_window_region_rects(self.bar_hwnd, &regions);
                self.host.set_backdrop_regions(&regions)?;
            }
        }
        let hovered = self.hovered;
        let active_wid = self.popups.active_widget().map(str::to_owned);
        let (time_txt, date_txt) = self.last_clock.clone();
        let active_app_name = self.active_app_short();
        let user_initials = self.runtime.user_initials.clone();
        let cpu_pct = self.runtime.stats.ok_ref().map(|s| s.cpu_pct);
        let ram_pct = self.runtime.stats.ok_ref().map(|s| s.ram_pct);
        let wifi_snap = self.runtime.wifi.ok_ref().cloned();
        let bt_on = matches!(self.runtime.bt_radio.ok_ref(), Some(RadioStateKind::On));
        let audio_snap = self.runtime.audio.ok_ref().copied();
        let bat_snap = self.runtime.battery.ok_ref().copied();
        let show_bat_pct = self.runtime.config().show_battery_percent;
        let is_playing = self.runtime.media.snapshot.is_playing;
        let priv_active = self
            .runtime
            .privacy
            .ok_ref()
            .map(|p| p.mic_active || p.cam_active)
            .unwrap_or(false);
        let user_avatar = self.user_avatar_bytes.clone();
        let user_spin_t = self.user_spin_t;
        let user_has_update = self.available_update.is_some();
        let bar_update_downloading = self.bar_update_downloading;
        let bar_update_progress = self.bar_update_progress;
        let factory = self.gpu.d2d_factory.clone();
        let widget_widths: Vec<(&'static str, f32)> = groups
            .left
            .iter()
            .chain(groups.center_items.iter())
            .chain(groups.right.iter())
            .map(|&id| (id, self.widget_width(id)))
            .collect();
        let width_of = |wid: &str| -> f32 {
            widget_widths
                .iter()
                .find(|(id, _)| *id == wid)
                .map(|(_, w)| *w)
                .unwrap_or(26.0)
        };
        let text = &mut self.text;
        let media_style = self.runtime.config().media_bar_style;
        let media_show_art = self.runtime.config().media_show_art;
        let item_gap = 6.0 + self.runtime.config().item_spacing.clamp(0, 12) as f32;
        // Single minimal scrim layer (WCA Acrylic provides blur + frost tint).
        let bar_alpha = if blur_active {
            let scrim = crate::render::glass::glass_scrim_alpha(cfg_opacity, cfg_blur, tok.is_dark);
            (scrim * 255.0).round().clamp(10.0, 102.0) as u8
        } else if tok.high_contrast {
            255
        } else {
            240
        };
        let media_has_session = self.runtime.media.snapshot.has_session;
        let media_title_owned = self.runtime.media.snapshot.title.clone();
        let media_disc_angle = self.runtime.media.disc_angle_deg;
        let media_thumb_bytes = self.runtime.media.snapshot.thumb_bytes.clone();
        let media_thumb_key = self
            .runtime
            .media
            .current_track_ref
            .clone()
            .unwrap_or_else(|| media_title_owned.clone());
        let media_reactive_amb = if self.runtime.config().reactive_media_tint {
            self.runtime
                .media
                .anim
                .current_ambient_rgba()
                .or(self.runtime.media.ambient_color)
        } else {
            None
        };
        let media_progress = self.runtime.media.snapshot.progress_ratio();
        let media_has_dur = self.runtime.media.snapshot.duration_sec > 0.0;
        let media_sub_hover = self.runtime.media.anim.bar_sub_hover;
        let media_nudge_x = self.runtime.media.anim.bar_nudge_x;
        let media_play_scale = self.runtime.media.anim.play_press_scale;
        let media_wheel_pulse = self.runtime.media.anim.wheel_pulse;
        let media_marquee_elapsed = self.runtime.media.anim.marquee_bar_elapsed;
        let media_scroll_title = self.runtime.config().media_scroll_title;
        let mut hits = Vec::new();
        let mut media_sub_hits: Vec<(MediaAction, Rect)> = Vec::new();

        let draw_res = self.host.draw_content(dpi, |dc, _lw, _lh| {
            let fg = as_brush(&make_brush(dc, tok.fg)?)?;
            let muted = as_brush(&make_brush(dc, tok.fg_muted)?)?;
            let accent = as_brush(&make_brush(dc, tok.accent)?)?;
            let bar_bg = make_brush(dc, Rgba::new(blur_rgb.0, blur_rgb.1, blur_rgb.2, bar_alpha))?;
            let border = make_brush(
                dc,
                if tok.high_contrast {
                    tok.bar_border
                } else if tok.is_dark {
                    Rgba::new(255, 255, 255, 22)
                } else {
                    Rgba::new(0, 0, 0, 18)
                },
            )?;
            let island_border_accent =
                make_brush(dc, Rgba::new(tok.accent.r, tok.accent.g, tok.accent.b, 130))?;
            let active_bg = make_brush(
                dc,
                Rgba::new(
                    tok.accent.r,
                    tok.accent.g,
                    tok.accent.b,
                    if tok.is_dark { 46 } else { 32 },
                ),
            )?;
            let active_bd = make_brush(
                dc,
                Rgba::new(
                    tok.accent.r,
                    tok.accent.g,
                    tok.accent.b,
                    if tok.is_dark { 128 } else { 112 },
                ),
            )?;
            let hover_bg = make_brush(dc, tok.control_hover)?;
            let div_b = make_brush(dc, tok.divider)?;

            let shift = |r: Rect| Rect::new(r.x, r.y + top_pad, r.w, r.h);

            match geom.style {
                BarStyle::Docked => {
                    let r = Rect::new(0.0, 0.0, geom.bar_bounds.w, geom.bar_bounds.h);
                    let dock_rad = 4.0;
                    fill_rr(dc, r, dock_rad, &bar_bg);
                    stroke_rr(dc, r, (dock_rad - 0.5).max(0.0), &border, 1.0);
                }
                BarStyle::Floating => {
                    let r = shift(geom.bar_bounds);
                    let rad = pill_radius_for(r.h);
                    let border_rad = (rad - 0.5).max(0.0);
                    fill_rr(dc, r, rad, &bar_bg);
                    draw_specular_top_edge(dc, r.x, r.y + 0.75, r.w, rad, glass.specular_top);
                    stroke_rr(dc, r, border_rad, &border, 1.0);
                }
                BarStyle::Islands => {
                    if let Some(li) = geom.left_island {
                        let r = shift(li);
                        let rad = pill_radius_for(r.h);
                        let border_rad = (rad - 0.5).max(0.0);
                        fill_rr(dc, r, rad, &bar_bg);
                        draw_specular_top_edge(dc, r.x, r.y + 0.75, r.w, rad, glass.specular_top);
                        stroke_rr(dc, r, border_rad, &border, 1.0);
                    }
                    if let Some(ci) = geom.center_island {
                        let r = shift(ci);
                        let rad = pill_radius_for(r.h);
                        let border_rad = (rad - 0.5).max(0.0);
                        fill_rr(dc, r, rad, &bar_bg);
                        draw_specular_top_edge(dc, r.x, r.y + 0.75, r.w, rad, glass.specular_top);
                        // Authentic V2 Islands center clock accent hairline ring.
                        stroke_rr(dc, r, border_rad, &island_border_accent, 1.0);
                    }
                    if let Some(ri) = geom.right_island {
                        let r = shift(ri);
                        let rad = pill_radius_for(r.h);
                        let border_rad = (rad - 0.5).max(0.0);
                        fill_rr(dc, r, rad, &bar_bg);
                        draw_specular_top_edge(dc, r.x, r.y + 0.75, r.w, rad, glass.specular_top);
                        stroke_rr(dc, r, border_rad, &border, 1.0);
                    }
                }
            }

            let draw_item = |dc: &ID2D1DeviceContext,
                             text: &mut TextRenderer,
                             wid: &'static str,
                             rect: Rect,
                             hits: &mut Vec<BarHit>,
                             sub_hits: &mut Vec<(MediaAction, Rect)>|
             -> Result<()> {
                let is_open = active_wid.as_deref() == Some(wid);
                let is_hov = hovered == Some(wid);
                let pill_h = (rect.h - 6.0).clamp(18.0, 26.0);
                let pill_y = rect.y + (rect.h - pill_h) * 0.5;
                let timer_pill_mode =
                    wid == "timer" && self.widget_timer.status != crate::widgets::timer::TimerStatus::Idle;
                let weather_pill_mode = wid == "weather";
                if (is_open || is_hov) && wid != "media" && !timer_pill_mode && !weather_pill_mode {
                    let hi = Rect::new(rect.x, pill_y, rect.w, pill_h);
                    fill_rr(
                        dc,
                        hi,
                        pill_h * 0.5,
                        if is_open { &active_bg } else { &hover_bg },
                    );
                    if is_open {
                        stroke_rr(dc, hi, pill_h * 0.5, &active_bd, 1.0);
                    }
                }
                let cy = rect.y + rect.h * 0.5;
                match wid {
                    "user" => {
                        let av_cx = rect.x + rect.w * 0.5;
                        let av_r = (pill_h * 0.44).clamp(9.0, 11.0);
                        let drew_photo = user_avatar.as_deref().is_some_and(|b| {
                            crate::widgets::render::user_popup::draw_circular_avatar(
                                dc,
                                &factory,
                                "win-user-avatar",
                                b,
                                av_cx,
                                cy,
                                av_r,
                            )
                        });
                        if !drew_photo {
                            let av_bg = make_brush(
                                dc,
                                if is_open {
                                    Rgba::new(tok.accent.r, tok.accent.g, tok.accent.b, 60)
                                } else {
                                    tok.control_bg
                                },
                            )?;
                            unsafe {
                                dc.FillEllipse(
                                    &D2D1_ELLIPSE {
                                        point: Vector2 { X: av_cx, Y: cy },
                                        radiusX: av_r,
                                        radiusY: av_r,
                                    },
                                    &av_bg,
                                );
                            }
                            text.draw_text(
                                dc,
                                &user_initials,
                                D2D_RECT_F {
                                    left: rect.x,
                                    top: rect.y,
                                    right: rect.right(),
                                    bottom: rect.bottom(),
                                },
                                &fg,
                                TextStyle {
                                    family: DEFAULT_FONT_FAMILY,
                                    size_dip: 9.5,
                                    semibold: true,
                                    centered: true,
                                },
                            )?;
                        }
                        let av_bd = make_brush(
                            dc,
                            if is_open {
                                tok.accent
                            } else {
                                tok.border_strong
                            },
                        )?;
                        unsafe {
                            dc.DrawEllipse(
                                &D2D1_ELLIPSE {
                                    point: Vector2 { X: av_cx, Y: cy },
                                    radiusX: av_r,
                                    radiusY: av_r,
                                },
                                &av_bd,
                                1.1,
                                None,
                            );
                        }
                        // Smooth 360° spinning accent halo when profile avatar is clicked.
                        if user_spin_t < 1.0 {
                            let eased = 1.0 - (1.0 - user_spin_t.clamp(0.0, 1.0)).powi(3);
                            let angle = -std::f32::consts::FRAC_PI_2
                                + eased * std::f32::consts::TAU;
                            let hr = av_r + 2.4;
                            let sweep = 1.9_f32;
                            if let Ok(geo) = unsafe { factory.CreatePathGeometry() }
                                && let Ok(sink) = unsafe { geo.Open() }
                            {
                                let start = Vector2 {
                                    X: av_cx + hr * angle.cos(),
                                    Y: cy + hr * angle.sin(),
                                };
                                let end = Vector2 {
                                    X: av_cx + hr * (angle + sweep).cos(),
                                    Y: cy + hr * (angle + sweep).sin(),
                                };
                                let spin_b = make_brush(dc, tok.accent)?;
                                unsafe {
                                    sink.BeginFigure(
                                        start,
                                        windows::Win32::Graphics::Direct2D::Common::D2D1_FIGURE_BEGIN_HOLLOW,
                                    );
                                    sink.AddArc(
                                        &windows::Win32::Graphics::Direct2D::D2D1_ARC_SEGMENT {
                                            point: end,
                                            size: windows::Win32::Graphics::Direct2D::Common::D2D_SIZE_F {
                                                width: hr,
                                                height: hr,
                                            },
                                            rotationAngle: 0.0,
                                            sweepDirection: windows::Win32::Graphics::Direct2D::D2D1_SWEEP_DIRECTION_CLOCKWISE,
                                            arcSize: windows::Win32::Graphics::Direct2D::D2D1_ARC_SIZE_SMALL,
                                        },
                                    );
                                    sink.EndFigure(
                                        windows::Win32::Graphics::Direct2D::Common::D2D1_FIGURE_END_OPEN,
                                    );
                                    let _ = sink.Close();
                                    dc.DrawGeometry(&geo, &spin_b, 2.0, None);
                                }
                            }
                        }
                        // Glowing update badge dot when a newer Infinity Bar release is available.
                        if user_has_update {
                            let bx = av_cx + av_r * 0.72;
                            let by = cy + av_r * 0.72;
                            let cut_b = make_brush(
                                dc,
                                Rgba::new(tok.bar_bg_rgb.0, tok.bar_bg_rgb.1, tok.bar_bg_rgb.2, 240),
                            )?;
                            let dot_b = make_brush(dc, Rgba::new(0x34, 0xD3, 0x99, 255))?;
                            unsafe {
                                dc.FillEllipse(
                                    &D2D1_ELLIPSE {
                                        point: Vector2 { X: bx, Y: by },
                                        radiusX: 4.2,
                                        radiusY: 4.2,
                                    },
                                    &cut_b,
                                );
                                dc.FillEllipse(
                                    &D2D1_ELLIPSE {
                                        point: Vector2 { X: bx, Y: by },
                                        radiusX: 2.9,
                                        radiusY: 2.9,
                                    },
                                    &dot_b,
                                );
                            }
                        }
                    }
                    "active_app" => {
                        text.draw_text(
                            dc,
                            &active_app_name,
                            D2D_RECT_F {
                                left: rect.x + 8.0,
                                top: rect.y,
                                right: rect.right() - 8.0,
                                bottom: rect.bottom(),
                            },
                            &fg,
                            TextStyle {
                                family: DEFAULT_FONT_FAMILY,
                                size_dip: FONT_BODY,
                                semibold: true,
                                centered: false,
                            },
                        )?;
                    }
                    "media" => {
                        // All 4 V2 media bar modes + spinning vinyl/art + progress arc/strip + marquee + inline hover/press.
                        let pill = Rect::new(rect.x, pill_y, rect.w, pill_h);
                        let pbg = make_brush(
                            dc,
                            if is_open {
                                Rgba::new(
                                    tok.accent.r,
                                    tok.accent.g,
                                    tok.accent.b,
                                    if tok.is_dark { 40 } else { 26 },
                                )
                            } else if is_hov {
                                tok.control_hover
                            } else {
                                tok.control_bg
                            },
                        )?;
                        let pbd = make_brush(
                            dc,
                            if is_open {
                                Rgba::new(tok.accent.r, tok.accent.g, tok.accent.b, 138)
                            } else if media_wheel_pulse > 0.02 {
                                let a = (70.0 + media_wheel_pulse * 120.0).round().clamp(0.0, 220.0) as u8;
                                Rgba::new(tok.accent.r, tok.accent.g, tok.accent.b, a)
                            } else {
                                tok.border_subtle
                            },
                        )?;
                        fill_rr(dc, pill, pill.h * 0.5, &pbg);
                        // Ambient Art Wash: soft radial artwork color bleed across the left 55% of the pill!
                        if media_has_session {
                            let amb = media_reactive_amb.unwrap_or(tok.accent);
                            draw_pill_radial_wash(
                                dc,
                                &factory,
                                pill,
                                amb,
                                if tok.is_dark { 0.24 } else { 0.16 },
                            );
                        }
                        // Inset hairline bottom progress track + fill cleanly inside pill curve.
                        if media_has_session
                            && media_has_dur
                            && media_progress > 0.005
                            && !matches!(media_style, MediaBarStyle::DynamicIcon)
                        {
                            let inset = pill.h * 0.55;
                            let bar_w = (pill.w - inset * 2.0).max(0.0);
                            if bar_w > 18.0 {
                                let track_y = pill.bottom() - 2.6;
                                let tb = make_brush(dc, Rgba::new(255, 255, 255, if tok.is_dark { 22 } else { 18 }))?;
                                fill_rr(dc, Rect::new(pill.x + inset, track_y, bar_w, 1.5), 0.75, &tb);
                                let p_col = media_reactive_amb.unwrap_or(tok.accent);
                                let pb = make_brush(dc, Rgba::new(p_col.r, p_col.g, p_col.b, 195))?;
                                fill_rr(
                                    dc,
                                    Rect::new(
                                        pill.x + inset,
                                        track_y,
                                        (bar_w * media_progress).max(2.0),
                                        1.5,
                                    ),
                                    0.75,
                                    &pb,
                                );
                            }
                        }
                        stroke_rr(dc, pill, pill.h * 0.5, &pbd, 1.0);
                        let has_title = media_has_session && !media_title_owned.is_empty();
                        if !media_has_session {
                            // Option #1: Mini Frosted Capsule + Idle Wave (`~100 DIP`).
                            let breath = self.runtime.media.anim.idle_breath_phase;
                            // Soft circular icon badge on the left.
                            let badge_cx = pill.x + 13.0;
                            let badge_r = if is_hov { 9.5 } else { 8.5 };
                            let badge_bg = make_brush(
                                dc,
                                Rgba::new(
                                    tok.accent.r,
                                    tok.accent.g,
                                    tok.accent.b,
                                    if is_hov { 68 } else { 38 },
                                ),
                            )?;
                            unsafe {
                                dc.FillEllipse(
                                    &D2D1_ELLIPSE {
                                        point: Vector2 {
                                            X: badge_cx,
                                            Y: cy,
                                        },
                                        radiusX: badge_r,
                                        radiusY: badge_r,
                                    },
                                    &badge_bg,
                                );
                            }
                            let ic_sz = if is_hov { 11.5 } else { 10.5 };
                            let ic_col = if is_hov {
                                as_brush(&make_brush(dc, tok.fg)?)?
                            } else {
                                as_brush(&make_brush(dc, tok.accent)?)?
                            };
                            draw_catalog_icon(
                                dc,
                                &factory,
                                "music_note",
                                badge_cx - ic_sz * 0.5,
                                cy - ic_sz * 0.5,
                                ic_sz,
                                &ic_col,
                            );

                            // 3 calm slow-breathing equalizer wave bars (rise playfully on hover).
                            let wave_x0 = pill.x + 26.5;
                            let wave_col = if is_hov {
                                Rgba::new(tok.accent.r, tok.accent.g, tok.accent.b, 240)
                            } else if tok.is_dark {
                                Rgba::new(255, 255, 255, 165)
                            } else {
                                Rgba::new(tok.fg.r, tok.fg.g, tok.fg.b, 155)
                            };
                            let wave_b = make_brush(dc, wave_col)?;
                            let phases = [0.0_f32, 1.45, 2.75];
                            let base_h = if is_hov {
                                [5.5_f32, 8.5, 6.0]
                            } else {
                                [3.8_f32, 6.4, 4.2]
                            };
                            let amp = if is_hov { 3.2 } else { 2.0 };
                            for i in 0..3 {
                                let s = 0.5 + 0.5 * (breath + phases[i]).sin();
                                let bh = (base_h[i] + amp * s).clamp(2.5, 12.0);
                                let bx = wave_x0 + i as f32 * 3.4;
                                let by = cy - bh * 0.5;
                                fill_rr(dc, Rect::new(bx, by, 2.0, bh), 1.0, &wave_b);
                            }

                            // Crisp "Play" / "Music" label on the right.
                            let lbl_col = if is_hov { &fg } else { &muted };
                            text.draw_text(
                                dc,
                                "Play Music",
                                D2D_RECT_F {
                                    left: wave_x0 + 13.0,
                                    top: pill.y,
                                    right: pill.right() - 6.0,
                                    bottom: pill.bottom(),
                                },
                                lbl_col,
                                TextStyle {
                                    family: DEFAULT_FONT_FAMILY,
                                    size_dip: FONT_CAPTION,
                                    semibold: is_hov,
                                    centered: false,
                                },
                            )?;
                            sub_hits.clear();
                        } else if matches!(media_style, MediaBarStyle::DynamicIcon) {
                            let cx = pill.x + pill.w * 0.5;
                            if media_show_art
                                && let Some(ref b) = media_thumb_bytes
                                && let Some(bmp) = crate::media::art::get_or_decode_bitmap(
                                    dc,
                                    &media_thumb_key,
                                    b,
                                )
                            {
                                crate::media::art::draw_rounded_bitmap(
                                    dc,
                                    &bmp,
                                    Rect::new(cx - 7.5, cy - 7.5, 15.0, 15.0),
                                    7.5,
                                );
                            } else {
                                draw_mini_vinyl_disc(
                                    dc,
                                    cx,
                                    cy,
                                    7.5,
                                    media_disc_angle,
                                    is_playing,
                                    &tok,
                                )?;
                            }
                            // Circular progress ring right around DynamicIcon pill!
                            if media_has_dur && media_progress > 0.01 {
                                let _ = draw_v2_ring(
                                    dc,
                                    &factory,
                                    cx,
                                    cy,
                                    10.0,
                                    (media_progress * 100.0).round() as u8,
                                    Rgba::new(255, 255, 255, 24),
                                    media_reactive_amb.unwrap_or(tok.accent),
                                );
                            }
                        } else {
                            let art_x = pill.x + 13.0 + media_nudge_x * 0.4;
                            if media_show_art && media_has_session {
                                if let Some(ref b) = media_thumb_bytes
                                    && let Some(bmp) = crate::media::art::get_or_decode_bitmap(
                                        dc,
                                        &media_thumb_key,
                                        b,
                                    )
                                {
                                    let cov_r = Rect::new(art_x - 8.2, cy - 8.2, 16.4, 16.4);
                                    crate::media::art::draw_rounded_bitmap(dc, &bmp, cov_r, 5.0);
                                    // Crisp inner glass sheen rim around real mini cover art.
                                    let rim_b = make_brush(dc, Rgba::new(255, 255, 255, 76))?;
                                    stroke_rr(dc, cov_r, 5.0, &rim_b, 0.75);
                                } else {
                                    draw_mini_vinyl_disc(
                                        dc,
                                        art_x,
                                        cy,
                                        7.5,
                                        media_disc_angle,
                                        is_playing,
                                        &tok,
                                    )?;
                                }
                            } else if media_show_art {
                                draw_catalog_icon(
                                    dc,
                                    &factory,
                                    "music_note",
                                    pill.x + 9.0,
                                    cy - 6.5,
                                    13.0,
                                    &fg,
                                );
                            }
                            let dismiss_reserve = if is_hov { 20.0 } else { 0.0 };
                            if matches!(media_style, MediaBarStyle::Compact | MediaBarStyle::Full)
                                && has_title
                            {
                                let ts_reserve = if is_hov && media_has_dur { 36.0 } else { 0.0 };
                                let ctrl_reserve = 82.0 + dismiss_reserve + ts_reserve;
                                let left_x = if media_show_art {
                                    pill.x + 28.0
                                } else {
                                    pill.x + 12.0
                                };
                                let right_x = pill.right() - ctrl_reserve;
                                let avail_w = (right_x - left_x).max(20.0);
                                let style_t = TextStyle {
                                    family: DEFAULT_FONT_FAMILY,
                                    size_dip: FONT_CAPTION + 0.5,
                                    semibold: true,
                                    centered: false,
                                };
                                let full_w = text.measure_width(&media_title_owned, style_t);
                                // Silky right-edge dissolve gradient brush so titles melt into the glass!
                                let fade_stops = [
                                    windows::Win32::Graphics::Direct2D::Common::D2D1_GRADIENT_STOP {
                                        position: 0.0,
                                        color: windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F {
                                            r: tok.fg.r as f32 / 255.0,
                                            g: tok.fg.g as f32 / 255.0,
                                            b: tok.fg.b as f32 / 255.0,
                                            a: 1.0,
                                        },
                                    },
                                    windows::Win32::Graphics::Direct2D::Common::D2D1_GRADIENT_STOP {
                                        position: 0.78,
                                        color: windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F {
                                            r: tok.fg.r as f32 / 255.0,
                                            g: tok.fg.g as f32 / 255.0,
                                            b: tok.fg.b as f32 / 255.0,
                                            a: 1.0,
                                        },
                                    },
                                    windows::Win32::Graphics::Direct2D::Common::D2D1_GRADIENT_STOP {
                                        position: 1.0,
                                        color: windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F {
                                            r: tok.fg.r as f32 / 255.0,
                                            g: tok.fg.g as f32 / 255.0,
                                            b: tok.fg.b as f32 / 255.0,
                                            a: 0.0,
                                        },
                                    },
                                ];
                                let fade_brush = unsafe {
                                    windows::Win32::Graphics::Direct2D::ID2D1RenderTarget::CreateGradientStopCollection(
                                        dc,
                                        &fade_stops,
                                        windows::Win32::Graphics::Direct2D::D2D1_GAMMA_2_2,
                                        windows::Win32::Graphics::Direct2D::D2D1_EXTEND_MODE_CLAMP,
                                    )
                                }
                                .ok()
                                .and_then(|sc| {
                                    let props = windows::Win32::Graphics::Direct2D::D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                                        startPoint: Vector2 { X: left_x, Y: cy },
                                        endPoint: Vector2 { X: right_x, Y: cy },
                                    };
                                    unsafe { dc.CreateLinearGradientBrush(&props, None, &sc) }.ok()
                                });
                                let title_brush_opt = fade_brush
                                    .as_ref()
                                    .and_then(|b| {
                                        use windows::core::Interface;
                                        b.cast::<windows::Win32::Graphics::Direct2D::ID2D1Brush>()
                                            .ok()
                                    });
                                let title_brush = title_brush_opt.as_ref().unwrap_or(&fg);

                                // Silky sub-pixel marquee scrolling via fractional Matrix3x2 + Grayscale AA!
                                // RAII clip guarantees PushAxisAlignedClip/SetTransform/TextAA stay balanced on early `?`.
                                let clip_r = Rect::new(left_x, pill.y, (right_x - left_x).max(0.0), pill.h);
                                let scroll_off = if media_scroll_title && full_w > avail_w + 4.0 && !is_hov {
                                    let overflow = full_w - avail_w + 10.0;
                                    crate::media::anim::MediaAnimState::marquee_offset(
                                        media_marquee_elapsed,
                                        overflow,
                                        20.0,
                                    )
                                } else {
                                    0.0
                                };
                                let dx = -scroll_off + media_nudge_x;
                                let use_xf = dx.abs() > 0.01;
                                let prev_aa = unsafe { dc.GetTextAntialiasMode() };
                                unsafe {
                                    dc.SetTextAntialiasMode(
                                        windows::Win32::Graphics::Direct2D::D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
                                    );
                                }
                                let draw_res = crate::render::d2d_helpers::with_axis_clip(
                                    dc,
                                    clip_r,
                                    |dc| {
                                        let mut prev_xf = windows_numerics::Matrix3x2::identity();
                                        if use_xf {
                                            unsafe {
                                                dc.GetTransform(&mut prev_xf);
                                                dc.SetTransform(&windows_numerics::Matrix3x2 {
                                                    M11: prev_xf.M11,
                                                    M12: prev_xf.M12,
                                                    M21: prev_xf.M21,
                                                    M22: prev_xf.M22,
                                                    M31: prev_xf.M31 + dx,
                                                    M32: prev_xf.M32,
                                                });
                                            }
                                            // Keep right-edge dissolve mask anchored in screen-space!
                                            if let Some(ref fb) = fade_brush {
                                                unsafe {
                                                    fb.SetStartPoint(Vector2 {
                                                        X: left_x - dx,
                                                        Y: cy,
                                                    });
                                                    fb.SetEndPoint(Vector2 {
                                                        X: right_x - dx,
                                                        Y: cy,
                                                    });
                                                }
                                            }
                                        }
                                        let inner = text.draw_text(
                                            dc,
                                            &media_title_owned,
                                            D2D_RECT_F {
                                                left: left_x,
                                                top: pill.y,
                                                right: left_x + full_w + 24.0,
                                                bottom: pill.bottom(),
                                            },
                                            title_brush,
                                            style_t,
                                        );
                                        if use_xf {
                                            unsafe {
                                                dc.SetTransform(&prev_xf);
                                            }
                                        }
                                        inner
                                    },
                                );
                                unsafe {
                                    dc.SetTextAntialiasMode(prev_aa);
                                }
                                draw_res?;
                                // Hover timestamp whisper (subtle elapsed time next to controls).
                                if is_hov && media_has_dur {
                                    let pos_s = crate::media::format_duration(
                                        self.runtime.media.snapshot.position_sec,
                                    );
                                    text.draw_text(
                                        dc,
                                        &pos_s,
                                        D2D_RECT_F {
                                            left: right_x + 2.0,
                                            top: pill.y,
                                            right: right_x + 36.0,
                                            bottom: pill.bottom(),
                                        },
                                        &muted,
                                        TextStyle {
                                            family: DEFAULT_FONT_FAMILY,
                                            size_dip: 9.0,
                                            semibold: true,
                                            centered: true,
                                        },
                                    )?;
                                }
                            }
                            let right_end = pill.right() - 10.0 - dismiss_reserve;
                            let next_x = right_end - 12.0;
                            let play_cx = next_x - 19.0;
                            let prev_x = play_cx - 29.0;
                            if media_sub_hover == Some(0) {
                                let hb = make_brush(dc, tok.control_hover)?;
                                unsafe {
                                    dc.FillEllipse(
                                        &D2D1_ELLIPSE {
                                            point: Vector2 {
                                                X: prev_x + 6.0,
                                                Y: cy,
                                            },
                                            radiusX: 9.0,
                                            radiusY: 9.0,
                                        },
                                        &hb,
                                    );
                                }
                            }
                            let skip_ink = as_brush(&make_brush(
                                dc,
                                if tok.is_dark {
                                    Rgba::new(255, 255, 255, if media_sub_hover == Some(0) { 255 } else { 172 })
                                } else {
                                    tok.fg
                                },
                            )?)?;
                            draw_catalog_icon(
                                dc,
                                &factory,
                                "media_prev",
                                prev_x,
                                cy - 6.0,
                                12.0,
                                &skip_ink,
                            );
                            // Glassmorphic circular Play/Pause button (exact Ambient Art Wash match!).
                            let play_fill = make_brush(
                                dc,
                                if tok.is_dark {
                                    Rgba::new(
                                        255,
                                        255,
                                        255,
                                        if media_sub_hover == Some(1) { 58 } else { 32 },
                                    )
                                } else {
                                    Rgba::new(
                                        0,
                                        0,
                                        0,
                                        if media_sub_hover == Some(1) { 42 } else { 22 },
                                    )
                                },
                            )?;
                            let play_rim = make_brush(
                                dc,
                                if tok.is_dark {
                                    Rgba::new(
                                        255,
                                        255,
                                        255,
                                        if media_sub_hover == Some(1) { 128 } else { 72 },
                                    )
                                } else {
                                    Rgba::new(0, 0, 0, 52)
                                },
                            )?;
                            let play_ink = as_brush(&make_brush(dc, tok.fg)?)?;
                            let pr = 9.5
                                * media_play_scale
                                * if media_sub_hover == Some(1) { 1.07 } else { 1.0 };
                            unsafe {
                                dc.FillEllipse(
                                    &D2D1_ELLIPSE {
                                        point: Vector2 { X: play_cx, Y: cy },
                                        radiusX: pr,
                                        radiusY: pr,
                                    },
                                    &play_fill,
                                );
                                dc.DrawEllipse(
                                    &D2D1_ELLIPSE {
                                        point: Vector2 { X: play_cx, Y: cy },
                                        radiusX: pr - 0.4,
                                        radiusY: pr - 0.4,
                                    },
                                    &play_rim,
                                    0.9,
                                    None,
                                );
                            }
                            draw_catalog_icon(
                                dc,
                                &factory,
                                if is_playing {
                                    "transport_pause"
                                } else {
                                    "transport_play"
                                },
                                play_cx - 5.0,
                                cy - 5.0,
                                10.0,
                                &play_ink,
                            );
                            if media_sub_hover == Some(2) {
                                let hb = make_brush(dc, tok.control_hover)?;
                                unsafe {
                                    dc.FillEllipse(
                                        &D2D1_ELLIPSE {
                                            point: Vector2 {
                                                X: next_x + 6.0,
                                                Y: cy,
                                            },
                                            radiusX: 9.0,
                                            radiusY: 9.0,
                                        },
                                        &hb,
                                    );
                                }
                            }
                            let next_ink = as_brush(&make_brush(
                                dc,
                                if tok.is_dark {
                                    Rgba::new(255, 255, 255, if media_sub_hover == Some(2) { 255 } else { 172 })
                                } else {
                                    tok.fg
                                },
                            )?)?;
                            draw_catalog_icon(
                                dc,
                                &factory,
                                "media_next",
                                next_x,
                                cy - 6.0,
                                12.0,
                                &next_ink,
                            );
                            sub_hits.clear();
                            sub_hits.push((
                                MediaAction::PrevTrack,
                                Rect::new(prev_x - 4.0, pill.y, 20.0, pill.h),
                            ));
                            sub_hits.push((
                                MediaAction::TogglePlay,
                                Rect::new(play_cx - 11.0, pill.y, 22.0, pill.h),
                            ));
                            sub_hits.push((
                                MediaAction::NextTrack,
                                Rect::new(next_x - 4.0, pill.y, 20.0, pill.h),
                            ));
                            if is_hov {
                                let dx = pill.right() - 14.0;
                                let dis_hov = media_sub_hover == Some(3);
                                let dis_bg = make_brush(
                                    dc,
                                    if dis_hov {
                                        Rgba::new(0xF8, 0x71, 0x71, 88)
                                    } else if tok.is_dark {
                                        Rgba::new(255, 255, 255, 24)
                                    } else {
                                        Rgba::new(0, 0, 0, 18)
                                    },
                                )?;
                                unsafe {
                                    dc.FillEllipse(
                                        &D2D1_ELLIPSE {
                                            point: Vector2 { X: dx, Y: cy },
                                            radiusX: 8.5,
                                            radiusY: 8.5,
                                        },
                                        &dis_bg,
                                    );
                                }
                                let x_brush = as_brush(&make_brush(
                                    dc,
                                    if dis_hov {
                                        Rgba::new(0xFF, 0xFF, 0xFF, 255)
                                    } else {
                                        tok.fg_muted
                                    },
                                )?)?;
                                draw_catalog_icon(
                                    dc,
                                    &factory,
                                    "close_x",
                                    dx - 4.0,
                                    cy - 4.0,
                                    8.0,
                                    &x_brush,
                                );
                                sub_hits.push((
                                    MediaAction::DismissSession,
                                    Rect::new(dx - 10.0, pill.y, 20.0, pill.h),
                                ));
                            }
                        }
                    }
                    "sys_stats" => {
                        let hov_k = self.sys_stats_ui.anim.bar_hover.clamp(0.0, 1.0);
                        let open_k = self.sys_stats_ui.anim.bar_open.clamp(0.0, 1.0);
                        let glow_k = hov_k.max(open_k * 0.8);
                        if glow_k > 0.01 {
                            let ga =
                                (glow_k * if tok.is_dark { 22.0_f32 } else { 16.0_f32 }).round()
                                    as u8;
                            let glow_b =
                                make_brush(dc, Rgba::new(tok.fg.r, tok.fg.g, tok.fg.b, ga))?;
                            fill_rr(dc, Rect::new(rect.x, cy - 11.5, rect.w, 23.0), 11.5, &glow_b);
                        }

                        let cpu_disp =
                            self.sys_stats_ui.anim.disp_cpu.round().clamp(0.0, 100.0);
                        let ram_disp =
                            self.sys_stats_ui.anim.disp_ram.round().clamp(0.0, 100.0);
                        let wave_phase = self.sys_stats_ui.anim.wave_phase;

                        let orb_r = 9.5_f32;
                        let cpu_cx = rect.x + 13.5;
                        let ram_cx = rect.right() - 13.5;
                        let orb_bg = if tok.is_dark {
                            Rgba::new(0x18, 0x1E, 0x36, 238)
                        } else {
                            Rgba::new(0xE2, 0xE8, 0xF0, 235)
                        };
                        let rim_col = if tok.is_dark {
                            Rgba::new(255, 255, 255, (28.0 + 36.0 * glow_k).round() as u8)
                        } else {
                            Rgba::new(15, 23, 42, (26.0 + 32.0 * glow_k).round() as u8)
                        };
                        let cpu_col = if cpu_disp >= 92.0 {
                            Rgba::new(0xF8, 0x71, 0x71, 255)
                        } else {
                            Rgba::new(0x58, 0xA6, 0xFF, 255)
                        };
                        let ram_col = if ram_disp >= 92.0 {
                            Rgba::new(0xF8, 0x71, 0x71, 255)
                        } else {
                            Rgba::new(0xFF, 0xB0, 0x20, 255)
                        };

                        // Two concise Liquid Orbs matching reference: CPU (Sky Blue) + RAM (Amber Gold).
                        draw_liquid_orb(
                            dc,
                            &factory,
                            cpu_cx,
                            cy,
                            orb_r,
                            cpu_disp / 100.0,
                            wave_phase,
                            0.0,
                            cpu_col,
                            orb_bg,
                            rim_col,
                        )?;
                        draw_liquid_orb(
                            dc,
                            &factory,
                            ram_cx,
                            cy,
                            orb_r,
                            ram_disp / 100.0,
                            wave_phase,
                            1.85,
                            ram_col,
                            orb_bg,
                            rim_col,
                        )?;

                        // Reveal exact crisp numbers inside each orb smoothly on hover!
                        if hov_k > 0.25 && (cpu_pct.is_some() || ram_pct.is_some()) {
                            let ta = ((hov_k - 0.25) / 0.75 * 245.0).round().clamp(0.0, 255.0) as u8;
                            let pill_b = make_brush(dc, Rgba::new(10, 14, 24, (ta as f32 * 0.65).round() as u8))?;
                            let txt_b = as_brush(&make_brush(dc, Rgba::new(255, 255, 255, ta))?)?;
                            for (ocx, val) in [(cpu_cx, cpu_disp as u8), (ram_cx, ram_disp as u8)] {
                                unsafe {
                                    dc.FillEllipse(
                                        &D2D1_ELLIPSE {
                                            point: Vector2 { X: ocx, Y: cy },
                                            radiusX: 7.4,
                                            radiusY: 6.2,
                                        },
                                        &pill_b,
                                    );
                                }
                                text.draw_text(
                                    dc,
                                    &format!("{val}"),
                                    D2D_RECT_F {
                                        left: ocx - 9.0,
                                        top: cy - 7.0,
                                        right: ocx + 9.0,
                                        bottom: cy + 7.0,
                                    },
                                    &txt_b,
                                    TextStyle {
                                        family: DEFAULT_FONT_FAMILY,
                                        size_dip: 8.5,
                                        semibold: true,
                                        centered: true,
                                    },
                                )?;
                            }
                        }

                        if open_k > 0.01 {
                            let uw = (rect.w * 0.42 * open_k).max(6.0);
                            let ux = rect.x + (rect.w - uw) * 0.5;
                            let uy = rect.bottom() - 2.2;
                            let u_b = make_brush(
                                dc,
                                Rgba::new(
                                    tok.accent.r,
                                    tok.accent.g,
                                    tok.accent.b,
                                    (open_k * 235.0_f32).round() as u8,
                                ),
                            )?;
                            fill_rr(dc, Rect::new(ux, uy, uw, 2.0), 1.0, &u_b);
                        }
                    }
                    "control_center" => {
                        let icon_sz = (self.bar_height * 0.57).clamp(16.0, 19.0);
                        let half_ic = icon_sz * 0.5;
                        let step = icon_sz + item_gap;
                        let hov_k = self.cc_state.anim.bar_hover.clamp(0.0, 1.0);
                        let open_k = self.cc_state.anim.bar_open.clamp(0.0, 1.0);
                        let glow_k = hov_k.max(open_k * 0.8);
                        if glow_k > 0.01 {
                            let ga =
                                (glow_k * if tok.is_dark { 22.0_f32 } else { 18.0_f32 }).round()
                                    as u8;
                            let glow_b =
                                make_brush(dc, Rgba::new(tok.fg.r, tok.fg.g, tok.fg.b, ga))?;
                            fill_rr(dc, Rect::new(rect.x, cy - 11.5, rect.w, 23.0), 7.5, &glow_b);
                        }

                        let mut x = rect.x + 6.0;
                        if bt_on {
                            let bt_cx = x + half_ic;
                            let bt_cy = cy;
                            let bt_col_t = self.cc_state.anim.bt_color_t.clamp(0.0, 1.0);
                            let (spin_deg, bt_scale) = self.cc_state.anim.bt_spin_transform();
                            let is_bt_conn = self.runtime.bt_connected_count > 0
                                || self.cc_state.bt_paired.iter().any(|d| d.connected);
                            let is_bt_connecting = self.cc_state.connecting_bt_id.is_some();
                            let target_bt = Rgba::new(0x38, 0xBD, 0xF8, 255);
                            let lerp_u8 = |a: u8, b: u8, t: f32| -> u8 {
                                (a as f32 + (b as f32 - a as f32) * t)
                                    .round()
                                    .clamp(0.0, 255.0) as u8
                            };
                            let bt_rgba = Rgba::new(
                                lerp_u8(tok.fg.r, target_bt.r, bt_col_t),
                                lerp_u8(tok.fg.g, target_bt.g, bt_col_t),
                                lerp_u8(tok.fg.b, target_bt.b, bt_col_t),
                                255,
                            );

                            if bt_col_t > 0.05 || spin_deg > 0.5 {
                                let ha = (bt_col_t.max(1.0 - self.cc_state.anim.bt_burst_t) * 46.0)
                                    .round() as u8;
                                let halo_b = make_brush(
                                    dc,
                                    Rgba::new(target_bt.r, target_bt.g, target_bt.b, ha),
                                )?;
                                unsafe {
                                    dc.FillEllipse(
                                        &D2D1_ELLIPSE {
                                            point: Vector2 { X: bt_cx, Y: bt_cy },
                                            radiusX: 10.2 * bt_scale,
                                            radiusY: 10.2 * bt_scale,
                                        },
                                        &halo_b,
                                    );
                                }
                            }

                            if is_bt_connecting {
                                crate::control_center::render::draw_spinner_arc_pub(
                                    dc,
                                    &factory,
                                    bt_cx,
                                    bt_cy,
                                    10.0,
                                    self.cc_state.anim.spinner_rad,
                                    target_bt,
                                    1.35,
                                );
                            }

                            let needs_xform =
                                spin_deg.abs() > 0.1 || (bt_scale - 1.0).abs() > 0.005;
                            let prev_xform = if needs_xform {
                                let mut cur = windows_numerics::Matrix3x2::identity();
                                unsafe {
                                    dc.GetTransform(&mut cur);
                                    let rad = spin_deg.to_radians();
                                    let (s, c) = rad.sin_cos();
                                    let sc = bt_scale;
                                    let m = windows_numerics::Matrix3x2 {
                                        M11: c * sc,
                                        M12: s * sc,
                                        M21: -s * sc,
                                        M22: c * sc,
                                        M31: bt_cx - (c * sc * bt_cx - s * sc * bt_cy),
                                        M32: bt_cy - (s * sc * bt_cx + c * sc * bt_cy),
                                    };
                                    dc.SetTransform(&m);
                                }
                                Some(cur)
                            } else {
                                None
                            };
                            let bt_brush = as_brush(&make_brush(dc, bt_rgba)?)?;
                            draw_catalog_icon(
                                dc,
                                &factory,
                                "bluetooth",
                                x,
                                cy - half_ic,
                                icon_sz,
                                &bt_brush,
                            );
                            if let Some(prev) = prev_xform {
                                unsafe {
                                    dc.SetTransform(&prev);
                                }
                            }
                            if is_bt_conn {
                                let dot_b = make_brush(dc, Rgba::new(0x34, 0xD3, 0x99, 255))?;
                                unsafe {
                                    dc.FillEllipse(
                                        &D2D1_ELLIPSE {
                                            point: Vector2 {
                                                X: x + icon_sz - 1.6,
                                                Y: cy + half_ic - 1.6,
                                            },
                                            radiusX: 2.5,
                                            radiusY: 2.5,
                                        },
                                        &dot_b,
                                    );
                                }
                            }
                            x += step;
                        }
                        let wifi_ic = match wifi_snap.as_ref() {
                            Some(w) if w.connected && w.signal >= 65 => "wifi_3",
                            Some(w) if w.connected && w.signal >= 35 => "wifi_2",
                            Some(w) if w.connected => "wifi_1",
                            _ => "wifi_off",
                        };
                        let wifi_col = if self.cc_state.connecting_wifi_ssid.is_some() {
                            as_brush(&make_brush(dc, tok.accent)?)?
                        } else {
                            fg.clone()
                        };
                        draw_catalog_icon(
                            dc,
                            &factory,
                            wifi_ic,
                            x,
                            cy - half_ic,
                            icon_sz,
                            &wifi_col,
                        );
                        x += step;
                        let vol_ic = match audio_snap {
                            Some(a) if a.muted || a.volume_pct == 0 => "volume_mute",
                            Some(a) if a.volume_pct < 35 => "volume_low",
                            Some(a) if a.volume_pct < 70 => "volume_mid",
                            _ => "volume_high",
                        };
                        let vol_col = if audio_snap.is_some_and(|a| a.muted) {
                            as_brush(&make_brush(dc, Rgba::new(0xF8, 0x71, 0x71, 255))?)?
                        } else {
                            fg.clone()
                        };
                        let vol_sc = self.bar_anim.volume_pop_scale();
                        let vol_prev = if (vol_sc - 1.0).abs() > 0.005 {
                            let mut cur = windows_numerics::Matrix3x2::identity();
                            let vcx = x + half_ic;
                            unsafe {
                                dc.GetTransform(&mut cur);
                                let m = windows_numerics::Matrix3x2 {
                                    M11: vol_sc,
                                    M12: 0.0,
                                    M21: 0.0,
                                    M22: vol_sc,
                                    M31: vcx - vol_sc * vcx,
                                    M32: cy - vol_sc * cy,
                                };
                                dc.SetTransform(&m);
                            }
                            Some(cur)
                        } else {
                            None
                        };
                        draw_catalog_icon(
                            dc,
                            &factory,
                            vol_ic,
                            x,
                            cy - half_ic,
                            icon_sz,
                            &vol_col,
                        );
                        if let Some(prev) = vol_prev {
                            unsafe {
                                dc.SetTransform(&prev);
                            }
                        }
                        x += step;
                        if let Some(bat) = bat_snap
                            && bat.has_battery
                        {
                            draw_v2_battery_pill(
                                dc,
                                &factory,
                                text,
                                x,
                                cy - 11.0,
                                bat.percent,
                                self.bar_anim.battery_fill,
                                self.bar_anim.charge_shimmer,
                                bat.charging || bat.plugged_in,
                                show_bat_pct,
                                &tok,
                            )?;
                        }
                        if open_k > 0.01 {
                            let uw = (rect.w * 0.44 * open_k).max(6.0);
                            let ux = rect.x + (rect.w - uw) * 0.5;
                            let uy = rect.bottom() - 2.2;
                            let u_b = make_brush(
                                dc,
                                Rgba::new(
                                    tok.accent.r,
                                    tok.accent.g,
                                    tok.accent.b,
                                    (open_k * 235.0_f32).round() as u8,
                                ),
                            )?;
                            fill_rr(dc, Rect::new(ux, uy, uw, 2.0), 1.0, &u_b);
                        }
                        if priv_active {
                            let mic_b = make_brush(dc, Rgba::new(255, 159, 10, 255))?;
                            unsafe {
                                dc.FillEllipse(
                                    &D2D1_ELLIPSE {
                                        point: Vector2 {
                                            X: rect.right() - 2.0,
                                            Y: rect.y + 6.0,
                                        },
                                        radiusX: 2.5,
                                        radiusY: 2.5,
                                    },
                                    &mic_b,
                                );
                            }
                        }
                    }
                    "clock" => {
                        let hov_k = self.clock_ui.anim.bar_hover.clamp(0.0, 1.0);
                        let open_k = self.clock_ui.anim.bar_open.clamp(0.0, 1.0);
                        let roll_e = crate::render::anim::ease_out_cubic(
                            self.clock_ui.anim.rollover_t.clamp(0.0, 1.0),
                        );
                        let roll_dy = (1.0 - roll_e) * 3.0;
                        let roll_alpha = 0.55 + 0.45 * roll_e;
                        let lt = unsafe { GetLocalTime() };

                        // Soft hover glass sheen inside the pill
                        let glow_k = hov_k.max(open_k * 0.85);
                        if glow_k > 0.01 {
                            let ga = (glow_k * if tok.is_dark { 22.0 } else { 18.0 }).round() as u8;
                            let glow_b = make_brush(dc, Rgba::new(tok.fg.r, tok.fg.g, tok.fg.b, ga))?;
                            let rim_a = (glow_k * 56.0).round() as u8;
                            let rim_b = make_brush(
                                dc,
                                Rgba::new(tok.accent.r, tok.accent.g, tok.accent.b, rim_a),
                            )?;
                            fill_rr(dc, rect, rect.h * 0.5, &glow_b);
                            stroke_rr(dc, rect, rect.h * 0.5, &rim_b, 0.8);
                        }

                        let tw = text.measure_width(
                            &time_txt,
                            TextStyle {
                                family: DEFAULT_FONT_FAMILY,
                                size_dip: FONT_BODY + 0.5,
                                semibold: true,
                                centered: false,
                            },
                        );
                        let dw = if date_txt.is_empty() {
                            0.0
                        } else {
                            text.measure_width(
                                &date_txt,
                                TextStyle {
                                    family: DEFAULT_FONT_FAMILY,
                                    size_dip: FONT_BODY,
                                    semibold: false,
                                    centered: false,
                                },
                            )
                        };
                        let dial_r = 6.2 + hov_k * 0.45;
                        let dial_slot = 20.0;
                        let sep = if date_txt.is_empty() { 0.0 } else { 16.0 };
                        let total = dial_slot + tw + sep + dw;
                        let mut x = rect.x + (rect.w - total) * 0.5;

                        // Live mini analog watchface icon on the left
                        let dcx = x + 7.0;
                        let dcy = cy;
                        let dial_bg = make_brush(
                            dc,
                            if tok.is_dark {
                                Rgba::new(255, 255, 255, (16.0_f32 + hov_k * 18.0).round() as u8)
                            } else {
                                Rgba::new(15, 23, 42, (14.0_f32 + hov_k * 14.0).round() as u8)
                            },
                        )?;
                        let dial_rim = make_brush(
                            dc,
                            if open_k > 0.25 {
                                Rgba::new(tok.accent.r, tok.accent.g, tok.accent.b, 200)
                            } else {
                                Rgba::new(tok.fg_muted.r, tok.fg_muted.g, tok.fg_muted.b, 165)
                            },
                        )?;
                        unsafe {
                            dc.FillEllipse(
                                &D2D1_ELLIPSE {
                                    point: Vector2 { X: dcx, Y: dcy },
                                    radiusX: dial_r,
                                    radiusY: dial_r,
                                },
                                &dial_bg,
                            );
                            dc.DrawEllipse(
                                &D2D1_ELLIPSE {
                                    point: Vector2 { X: dcx, Y: dcy },
                                    radiusX: dial_r,
                                    radiusY: dial_r,
                                },
                                &dial_rim,
                                1.0,
                                None,
                            );
                            let h_ang = (((lt.wHour % 12) as f32 + lt.wMinute as f32 / 60.0)
                                / 12.0)
                                * std::f32::consts::TAU
                                - std::f32::consts::FRAC_PI_2;
                            let (hs, hc) = h_ang.sin_cos();
                            dc.DrawLine(
                                Vector2 { X: dcx, Y: dcy },
                                Vector2 {
                                    X: dcx + hc * (dial_r * 0.48),
                                    Y: dcy + hs * (dial_r * 0.48),
                                },
                                &fg,
                                1.35,
                                None,
                            );
                            let m_ang = (lt.wMinute as f32 / 60.0) * std::f32::consts::TAU
                                - std::f32::consts::FRAC_PI_2;
                            let (ms, mc) = m_ang.sin_cos();
                            dc.DrawLine(
                                Vector2 { X: dcx, Y: dcy },
                                Vector2 {
                                    X: dcx + mc * (dial_r * 0.72),
                                    Y: dcy + ms * (dial_r * 0.72),
                                },
                                &accent,
                                1.05,
                                None,
                            );
                            dc.FillEllipse(
                                &D2D1_ELLIPSE {
                                    point: Vector2 { X: dcx, Y: dcy },
                                    radiusX: 1.0,
                                    radiusY: 1.0,
                                },
                                &accent,
                            );
                        }
                        x += dial_slot;

                        let time_fg = as_brush(&make_brush(
                            dc,
                            Rgba::new(
                                tok.fg.r,
                                tok.fg.g,
                                tok.fg.b,
                                (tok.fg.a as f32 * roll_alpha).round() as u8,
                            ),
                        )?)?;
                        text.draw_text(
                            dc,
                            &time_txt,
                            D2D_RECT_F {
                                left: x,
                                top: rect.y + roll_dy,
                                right: x + tw + 4.0,
                                bottom: rect.bottom() + roll_dy,
                            },
                            &time_fg,
                            TextStyle {
                                family: DEFAULT_FONT_FAMILY,
                                size_dip: FONT_BODY + 0.5,
                                semibold: true,
                                centered: false,
                            },
                        )?;
                        x += tw;
                        if !date_txt.is_empty() {
                            let sep_r = 2.0 + self.clock_ui.anim.breathe() * 0.5;
                            let sep_a = (155.0 + self.clock_ui.anim.breathe() * 90.0).round() as u8;
                            let sep_b = make_brush(
                                dc,
                                Rgba::new(tok.accent.r, tok.accent.g, tok.accent.b, sep_a),
                            )?;
                            unsafe {
                                dc.FillEllipse(
                                    &D2D1_ELLIPSE {
                                        point: Vector2 { X: x + 8.0, Y: cy },
                                        radiusX: sep_r,
                                        radiusY: sep_r,
                                    },
                                    &sep_b,
                                );
                            }
                            x += sep;
                            text.draw_text(
                                dc,
                                &date_txt,
                                D2D_RECT_F {
                                    left: x,
                                    top: rect.y,
                                    right: x + dw + 4.0,
                                    bottom: rect.bottom(),
                                },
                                &muted,
                                TextStyle {
                                    family: DEFAULT_FONT_FAMILY,
                                    size_dip: FONT_BODY,
                                    semibold: false,
                                    centered: false,
                                },
                            )?;
                        }

                        // Subtle seconds sweep hairline when show_seconds is enabled
                        if self.runtime.config().clock_show_seconds {
                            let sec_frac = (lt.wSecond as f32 / 60.0).clamp(0.0, 1.0);
                            let line_w = (rect.w - 22.0).max(16.0);
                            let lx = rect.x + (rect.w - line_w) * 0.5;
                            let ly = rect.bottom() - 2.6;
                            let tr_b = make_brush(dc, Rgba::new(tok.fg.r, tok.fg.g, tok.fg.b, 26))?;
                            let acc_solid = make_brush(dc, tok.accent)?;
                            fill_rr(dc, Rect::new(lx, ly, line_w, 1.6), 0.8, &tr_b);
                            fill_rr(
                                dc,
                                Rect::new(lx, ly, (line_w * sec_frac).max(2.0), 1.6),
                                0.8,
                                &acc_solid,
                            );
                        }

                        // Active / open accent underline pill
                        if open_k > 0.01 {
                            let uw = (rect.w * 0.42 * open_k).max(6.0);
                            let ux = rect.x + (rect.w - uw) * 0.5;
                            let uy = rect.bottom() - 2.4;
                            let u_b = make_brush(
                                dc,
                                Rgba::new(
                                    tok.accent.r,
                                    tok.accent.g,
                                    tok.accent.b,
                                    (open_k * 235.0).round() as u8,
                                ),
                            )?;
                            fill_rr(dc, Rect::new(ux, uy, uw, 2.0), 1.0, &u_b);
                        }
                    }
                    "notifications" => {
                        let hov_k = self.bar_anim.hover_for("notifications");
                        let ic_cx = rect.x + rect.w * 0.5;
                        if hov_k > 0.01 {
                            let ha = (hov_k * if tok.is_dark { 28.0_f32 } else { 22.0_f32 })
                                .round() as u8;
                            let hb = make_brush(dc, Rgba::new(tok.fg.r, tok.fg.g, tok.fg.b, ha))?;
                            fill_rr(dc, Rect::new(ic_cx - 14.0, cy - 11.0, 28.0, 22.0), 6.5, &hb);
                        }
                        let badge = self.notif_state.badge_label();
                        let icon_sz = (self.bar_height * 0.55).clamp(15.5, 18.0);
                        crate::widgets::render::notif_icons::draw_bell_bar_icon(
                            dc,
                            &factory,
                            text,
                            ic_cx,
                            cy,
                            icon_sz,
                            tok.fg,
                            self.notif_state.dnd_enabled,
                            self.notif_anim.bell_swing_deg(),
                            badge.as_deref(),
                            self.notif_anim.badge_pop_scale(),
                        )?;
                    }
                    "tools" => {
                        use crate::widgets::render::bar_icons::{
                            draw_coffee_cup_mini, draw_tools_grid_icon,
                        };
                        use crate::widgets::render::timer_icons::{
                            draw_true_arc, make_round_stroke,
                        };
                        use crate::widgets::timer::{TimerPhase, TimerStatus, monotonic_now_ms};

                        let st = self.widget_timer.status;
                        let timer_active = st != TimerStatus::Idle;
                        let pill_h = 22.0_f32;
                        let pill = Rect::new(rect.x + 1.0, cy - pill_h * 0.5, rect.w - 2.0, pill_h);
                        let is_tool_open = is_open
                            || self
                                .popups
                                .active_widget()
                                .is_some_and(crate::bar::is_tools_member);

                        // Sleek dark frosted capsule matching the reference Tools pill.
                        let bg_col = if tok.is_dark {
                            Rgba::new(
                                0x24,
                                0x2B,
                                0x42,
                                if is_tool_open {
                                    218
                                } else if is_hov {
                                    198
                                } else {
                                    168
                                },
                            )
                        } else {
                            Rgba::new(
                                0xFF,
                                0xFF,
                                0xFF,
                                if is_tool_open {
                                    195
                                } else if is_hov {
                                    170
                                } else {
                                    135
                                },
                            )
                        };
                        let bd_col = if is_tool_open {
                            Rgba::new(tok.accent.r, tok.accent.g, tok.accent.b, 135)
                        } else if tok.is_dark {
                            Rgba::new(255, 255, 255, if is_hov { 56 } else { 32 })
                        } else {
                            Rgba::new(0, 0, 0, if is_hov { 38 } else { 24 })
                        };
                        let pbg = make_brush(dc, bg_col)?;
                        let pbd = make_brush(dc, bd_col)?;
                        fill_rr(dc, pill, pill.h * 0.5, &pbg);
                        stroke_rr(dc, pill, pill.h * 0.5, &pbd, 0.85);

                        let grid_cx = if timer_active {
                            pill.right() - 14.0
                        } else {
                            pill.x + 15.0
                        };
                        draw_tools_grid_icon(
                            dc,
                            grid_cx,
                            cy,
                            13.5,
                            tok.fg,
                            tok.accent,
                            self.bar_anim.screenshot_capturing,
                            self.bar_anim.screenshot_saved_t < 1.0,
                            self.bar_anim.clipboard_pop_halo(),
                            self.widget_notes_cache.has_content(),
                        )?;

                        if !timer_active {
                            let lbl_b = as_brush(&make_brush(dc, tok.fg)?)?;
                            text.draw_text(
                                dc,
                                "Tools",
                                D2D_RECT_F {
                                    left: pill.x + 25.0,
                                    top: pill.y,
                                    right: pill.right() - 8.0,
                                    bottom: pill.bottom(),
                                },
                                &lbl_b,
                                TextStyle {
                                    family: DEFAULT_FONT_FAMILY,
                                    size_dip: 11.0,
                                    semibold: false,
                                    centered: false,
                                },
                            )?;
                        } else {
                            // Option A split Live-Activity pill: [ (ring) 18:42 | ⊞ ]
                            let col = crate::widgets::render::utility::timer_target_color(
                                st,
                                self.widget_timer.phase,
                                &tok,
                            );
                            let div_x = pill.right() - 27.0;
                            let div_line = make_brush(
                                dc,
                                if tok.is_dark {
                                    Rgba::new(255, 255, 255, 38)
                                } else {
                                    Rgba::new(0, 0, 0, 30)
                                },
                            )?;
                            unsafe {
                                dc.DrawLine(
                                    Vector2 { X: div_x, Y: cy - 6.0 },
                                    Vector2 { X: div_x, Y: cy + 6.0 },
                                    &div_line,
                                    0.9,
                                    None,
                                );
                            }

                            let rx = pill.x + 12.0;
                            let trk_b = make_brush(
                                dc,
                                if tok.is_dark {
                                    Rgba::new(255, 255, 255, 42)
                                } else {
                                    Rgba::new(0, 0, 0, 32)
                                },
                            )?;
                            unsafe {
                                dc.DrawEllipse(
                                    &D2D1_ELLIPSE {
                                        point: Vector2 { X: rx, Y: cy },
                                        radiusX: 5.5,
                                        radiusY: 5.5,
                                    },
                                    &trk_b,
                                    1.8,
                                    None,
                                );
                            }
                            let mut tm = self.widget_timer.clone();
                            let now_ms = monotonic_now_ms();
                            let frac = tm.progress_ratio(now_ms).clamp(0.0, 1.0);
                            if frac > 0.015 {
                                draw_true_arc(
                                    dc,
                                    &factory,
                                    rx,
                                    cy,
                                    5.5,
                                    -std::f32::consts::FRAC_PI_2,
                                    frac * std::f32::consts::TAU,
                                    1.8,
                                    col,
                                )?;
                            }
                            if st == TimerStatus::Paused {
                                let pb = make_brush(dc, col)?;
                                let rss = make_round_stroke(&factory);
                                unsafe {
                                    dc.DrawLine(
                                        Vector2 { X: rx - 1.6, Y: cy - 2.0 },
                                        Vector2 { X: rx - 1.6, Y: cy + 2.0 },
                                        &pb,
                                        1.3,
                                        rss.as_ref(),
                                    );
                                    dc.DrawLine(
                                        Vector2 { X: rx + 1.6, Y: cy - 2.0 },
                                        Vector2 { X: rx + 1.6, Y: cy + 2.0 },
                                        &pb,
                                        1.3,
                                        rss.as_ref(),
                                    );
                                }
                            } else if st == TimerStatus::Running
                                && self.widget_timer.phase != TimerPhase::Focus
                            {
                                draw_coffee_cup_mini(dc, &factory, rx, cy, 6.4, col)?;
                            }

                            let label = if st == TimerStatus::Expired {
                                "Done!".to_owned()
                            } else {
                                tm.formatted_remaining(now_ms)
                            };
                            let lbl_col = if st == TimerStatus::Paused {
                                Rgba::new(tok.fg.r, tok.fg.g, tok.fg.b, 195)
                            } else {
                                col
                            };
                            let lbl_b = as_brush(&make_brush(dc, lbl_col)?)?;
                            text.draw_text(
                                dc,
                                &label,
                                D2D_RECT_F {
                                    left: rx + 8.5,
                                    top: pill.y,
                                    right: div_x - 3.0,
                                    bottom: pill.bottom(),
                                },
                                &lbl_b,
                                TextStyle {
                                    family: DEFAULT_FONT_FAMILY,
                                    size_dip: FONT_CAPTION + 0.5,
                                    semibold: true,
                                    centered: true,
                                },
                            )?;
                        }
                    }
                    _ => {
                        if let Some(meta) = find_widget(wid) {
                            let icon_sz = (self.bar_height * 0.57).clamp(16.0, 19.0);
                            let hov_k = self.bar_anim.hover_for(wid);
                            let catch_scale = if wid == "screenshot" {
                                self.bar_anim.screenshot_catch_scale()
                            } else if wid == "clipboard" {
                                self.bar_anim.clipboard_pop_scale()
                            } else {
                                1.0
                            };
                            let catch_spin_deg = if wid == "screenshot" {
                                self.bar_anim.screenshot_catch_spin_deg()
                            } else {
                                0.0
                            };
                            let timer_pill_active = wid == "timer"
                                && self.widget_timer.status
                                    != crate::widgets::timer::TimerStatus::Idle;
                            let weather_pill_active = wid == "weather";
                            let wide_pill = timer_pill_active || weather_pill_active;
                            let ic_scale = if wide_pill {
                                1.0
                            } else {
                                self.bar_anim.scale_for(wid) * catch_scale
                            };
                            let ic_cx = rect.x + rect.w * 0.5;
                            if wid == "clipboard" {
                                let chalo = self.bar_anim.clipboard_pop_halo();
                                if chalo > 0.01 {
                                    let hr = 8.5 + (1.0 - chalo) * 8.0;
                                    let hb = make_brush(
                                        dc,
                                        Rgba::new(
                                            tok.accent.r,
                                            tok.accent.g,
                                            tok.accent.b,
                                            (chalo * 175.0).round().clamp(0.0, 255.0) as u8,
                                        ),
                                    )?;
                                    unsafe {
                                        dc.DrawEllipse(
                                            &D2D1_ELLIPSE {
                                                point: Vector2 { X: ic_cx, Y: cy },
                                                radiusX: hr,
                                                radiusY: hr,
                                            },
                                            &hb,
                                            1.6,
                                            None,
                                        );
                                    }
                                }
                            }
                            if wid == "screenshot" {
                                let halo = self.bar_anim.screenshot_catch_halo();
                                if halo > 0.01 {
                                    let t_exp = 1.0 - halo;
                                    let hr = 9.0 + t_exp * 11.0;
                                    let hb = make_brush(
                                        dc,
                                        Rgba::new(
                                            tok.accent.r,
                                            tok.accent.g,
                                            tok.accent.b,
                                            (halo * 200.0).round().clamp(0.0, 255.0) as u8,
                                        ),
                                    )?;
                                    unsafe {
                                        dc.DrawEllipse(
                                            &D2D1_ELLIPSE {
                                                point: Vector2 { X: ic_cx, Y: cy },
                                                radiusX: hr,
                                                radiusY: hr,
                                            },
                                            &hb,
                                            2.0,
                                            None,
                                        );
                                    }
                                }
                                let halo2 = self.bar_anim.screenshot_catch_halo2();
                                if halo2 > 0.01 {
                                    let t_exp2 = 1.0 - halo2;
                                    let hr2 = 10.0 + t_exp2 * 13.0;
                                    let hb2 = make_brush(
                                        dc,
                                        Rgba::new(
                                            255,
                                            255,
                                            255,
                                            (halo2 * 165.0).round().clamp(0.0, 255.0) as u8,
                                        ),
                                    )?;
                                    unsafe {
                                        dc.DrawEllipse(
                                            &D2D1_ELLIPSE {
                                                point: Vector2 { X: ic_cx, Y: cy },
                                                radiusX: hr2,
                                                radiusY: hr2,
                                            },
                                            &hb2,
                                            1.4,
                                            None,
                                        );
                                    }
                                }
                            }
                            let screenshot_badge = wid == "screenshot"
                                && (self.bar_anim.screenshot_capturing
                                    || self.bar_anim.screenshot_saved_t < 1.0);
                            if hov_k > 0.01 && !wide_pill && !screenshot_badge {
                                let ha = (hov_k * if tok.is_dark { 28.0_f32 } else { 22.0_f32 })
                                    .round() as u8;
                                let hb =
                                    make_brush(dc, Rgba::new(tok.fg.r, tok.fg.g, tok.fg.b, ha))?;
                                fill_rr(dc, Rect::new(ic_cx - 14.0, cy - 11.0, 28.0, 22.0), 6.5, &hb);
                            }
                            let prev_xform = if (ic_scale - 1.0).abs() > 0.005
                                || catch_spin_deg.abs() > 0.2
                            {
                                let mut cur = windows_numerics::Matrix3x2::identity();
                                unsafe {
                                    dc.GetTransform(&mut cur);
                                    let rad = catch_spin_deg.to_radians();
                                    let cos = rad.cos() * ic_scale;
                                    let sin = rad.sin() * ic_scale;
                                    let m = windows_numerics::Matrix3x2 {
                                        M11: cos,
                                        M12: sin,
                                        M21: -sin,
                                        M22: cos,
                                        M31: ic_cx - cos * ic_cx + sin * cy,
                                        M32: cy - sin * ic_cx - cos * cy,
                                    };
                                    dc.SetTransform(&m);
                                }
                                Some(cur)
                            } else {
                                None
                            };
                            let mut xf_guard = prev_xform.map(|prev| {
                                struct ResetXf<'a> {
                                    dc: &'a ID2D1DeviceContext,
                                    prev: windows_numerics::Matrix3x2,
                                }
                                impl Drop for ResetXf<'_> {
                                    fn drop(&mut self) {
                                        unsafe {
                                            self.dc.SetTransform(&self.prev);
                                        }
                                    }
                                }
                                ResetXf { dc, prev }
                            });
                            if wid == "timer" {
                                use crate::widgets::render::timer_icons::{
                                    draw_stopwatch_icon, draw_true_arc, make_round_stroke,
                                };
                                use crate::widgets::timer::{TimerStatus, monotonic_now_ms};
                                let st = self.widget_timer.status;
                                let col = crate::widgets::render::utility::timer_target_color(
                                    st,
                                    self.widget_timer.phase,
                                    &tok,
                                );
                                if st == TimerStatus::Idle {
                                    draw_stopwatch_icon(
                                        dc,
                                        &factory,
                                        ic_cx,
                                        cy,
                                        icon_sz,
                                        if is_hov { col } else { tok.fg },
                                    )?;
                                } else {
                                    // Calm iOS Live-Activity frosted pill (no loud neon border, no hover clip).
                                    let pill = Rect::new(rect.x + 1.0, cy - 10.5, rect.w - 2.0, 21.0);
                                    let pulse = if st == TimerStatus::Expired {
                                        0.5 + 0.5 * self.timer_ui.anim.breath_phase.sin()
                                    } else {
                                        0.0
                                    };
                                    let bg_col = if st == TimerStatus::Expired {
                                        Rgba::new(
                                            col.r,
                                            col.g,
                                            col.b,
                                            (44.0 + 36.0 * pulse).round() as u8,
                                        )
                                    } else if tok.is_dark {
                                        Rgba::new(255, 255, 255, if is_hov { 36 } else { 20 })
                                    } else {
                                        Rgba::new(0, 0, 0, if is_hov { 24 } else { 14 })
                                    };
                                    let bd_col = if st == TimerStatus::Expired {
                                        Rgba::new(col.r, col.g, col.b, (105.0 + 45.0 * pulse).round() as u8)
                                    } else if is_open {
                                        Rgba::new(col.r, col.g, col.b, 115)
                                    } else if tok.is_dark {
                                        Rgba::new(255, 255, 255, 36)
                                    } else {
                                        Rgba::new(0, 0, 0, 28)
                                    };
                                    let pbg = make_brush(dc, bg_col)?;
                                    let pbd = make_brush(dc, bd_col)?;
                                    fill_rr(dc, pill, pill.h * 0.5, &pbg);
                                    stroke_rr(dc, pill, pill.h * 0.5, &pbd, 0.85);

                                    // Clip safely inside pill while width smoothly morphs 30 <-> 78 DIP.
                                    struct TimerClipGuard<'a>(&'a ID2D1DeviceContext);
                                    impl Drop for TimerClipGuard<'_> {
                                        fn drop(&mut self) {
                                            unsafe {
                                                self.0.PopAxisAlignedClip();
                                            }
                                        }
                                    }
                                    unsafe {
                                        dc.PushAxisAlignedClip(
                                            &D2D_RECT_F {
                                                left: pill.x + 1.0,
                                                top: pill.y,
                                                right: pill.right() - 1.0,
                                                bottom: pill.bottom(),
                                            },
                                            windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                                        );
                                    }
                                    let _timer_clip = TimerClipGuard(dc);

                                    // True rounded-cap mini progress ring on the left of the pill.
                                    let rx = pill.x + 11.5;
                                    let trk_b = make_brush(
                                        dc,
                                        if tok.is_dark {
                                            Rgba::new(255, 255, 255, 42)
                                        } else {
                                            Rgba::new(0, 0, 0, 32)
                                        },
                                    )?;
                                    unsafe {
                                        dc.DrawEllipse(
                                            &D2D1_ELLIPSE {
                                                point: Vector2 { X: rx, Y: cy },
                                                radiusX: 5.5,
                                                radiusY: 5.5,
                                            },
                                            &trk_b,
                                            1.8,
                                            None,
                                        );
                                    }
                                    let mut tm = self.widget_timer.clone();
                                    let now_ms = monotonic_now_ms();
                                    let frac = tm.progress_ratio(now_ms).clamp(0.0, 1.0);
                                    if frac > 0.015 {
                                        draw_true_arc(
                                            dc,
                                            &factory,
                                            rx,
                                            cy,
                                            5.5,
                                            -std::f32::consts::FRAC_PI_2,
                                            frac * std::f32::consts::TAU,
                                            1.8,
                                            col,
                                        )?;
                                    }
                                    if st == TimerStatus::Paused {
                                        // Tiny rounded pause bars inside mini ring.
                                        let pb = make_brush(dc, col)?;
                                        let rss = make_round_stroke(&factory);
                                        unsafe {
                                            dc.DrawLine(
                                                Vector2 { X: rx - 1.6, Y: cy - 2.0 },
                                                Vector2 { X: rx - 1.6, Y: cy + 2.0 },
                                                &pb,
                                                1.3,
                                                rss.as_ref(),
                                            );
                                            dc.DrawLine(
                                                Vector2 { X: rx + 1.6, Y: cy - 2.0 },
                                                Vector2 { X: rx + 1.6, Y: cy + 2.0 },
                                                &pb,
                                                1.3,
                                                rss.as_ref(),
                                            );
                                        }
                                    } else if st == TimerStatus::Running
                                        && self.widget_timer.phase
                                            != crate::widgets::timer::TimerPhase::Focus
                                    {
                                        // Focus Orbit Break state: minimalist coffee cup inside ring.
                                        crate::widgets::render::bar_icons::draw_coffee_cup_mini(
                                            dc,
                                            &factory,
                                            rx,
                                            cy,
                                            6.4,
                                            col,
                                        )?;
                                    }

                                    let label = if st == TimerStatus::Expired {
                                        "Done!".to_owned()
                                    } else {
                                        tm.formatted_remaining(now_ms)
                                    };
                                    let lbl_col = if st == TimerStatus::Paused {
                                        Rgba::new(tok.fg.r, tok.fg.g, tok.fg.b, 195)
                                    } else if st == TimerStatus::Running
                                        || st == TimerStatus::Expired
                                    {
                                        col
                                    } else {
                                        tok.fg
                                    };
                                    let lbl_b = as_brush(&make_brush(dc, lbl_col)?)?;
                                    text.draw_text(
                                        dc,
                                        &label,
                                        D2D_RECT_F {
                                            left: rx + 8.5,
                                            top: pill.y,
                                            right: pill.right() - 6.0,
                                            bottom: pill.bottom(),
                                        },
                                        &lbl_b,
                                        TextStyle {
                                            family: DEFAULT_FONT_FAMILY,
                                            size_dip: FONT_CAPTION + 0.5,
                                            semibold: true,
                                            centered: true,
                                        },
                                    )?;
                                }
                            } else if wid == "clipboard" {
                                crate::widgets::render::clipboard_icons::draw_clipboard_bar_icon(
                                    dc,
                                    &factory,
                                    ic_cx,
                                    cy,
                                    icon_sz + 1.0,
                                    tok.fg,
                                    tok.accent,
                                    self.widget_clipboard.pinned_count() > 0,
                                    is_hov || is_open,
                                )?;
                            } else if wid == "weather" {
                                use crate::widgets::weather::{WmoKind, format_temp_short};
                                let phase = self.weather_ui.anim.phase;
                                let (kind, is_day, temp_opt) = match self.widget_weather_cache {
                                    Some(ref wc) => (wc.kind(), wc.is_day, Some(wc.temp_c)),
                                    None => (WmoKind::PartlyCloudy, true, None),
                                };
                                let flash = if kind == WmoKind::Thunderstorm {
                                    self.weather_ui.anim.lightning_flash()
                                } else {
                                    0.0
                                };
                                let temp_str =
                                    temp_opt.map(|t| format_temp_short(t, self.widget_weather_unit));
                                let pill_h = 22.0_f32;
                                crate::widgets::render::weather_icons::draw_scenic_weather_pill(
                                    dc,
                                    &factory,
                                    text,
                                    rect.x + 1.0,
                                    cy - pill_h * 0.5,
                                    rect.w - 2.0,
                                    pill_h,
                                    kind,
                                    is_day,
                                    phase,
                                    flash,
                                    temp_str.as_deref(),
                                    is_hov || is_open,
                                )?;
                            } else if wid == "screenshot" {
                                crate::widgets::render::bar_icons::draw_focus_capture_icon(
                                    dc,
                                    &factory,
                                    ic_cx,
                                    cy,
                                    icon_sz,
                                    tok.fg,
                                    hov_k,
                                    self.bar_anim.screenshot_capturing,
                                    self.bar_anim.screenshot_scan_phase,
                                    self.bar_anim.screenshot_saved_t,
                                )?;
                            } else if wid == "notes" {
                                crate::widgets::render::bar_icons::draw_quick_memo_icon(
                                    dc,
                                    &factory,
                                    ic_cx,
                                    cy,
                                    icon_sz,
                                    tok.fg,
                                    hov_k,
                                    self.widget_notes_cache.has_content(),
                                    is_open,
                                    self.bar_anim.notes_cursor_phase,
                                )?;
                            } else {
                                draw_catalog_icon(
                                    dc,
                                    &factory,
                                    meta.icon_key,
                                    ic_cx - icon_sz * 0.5,
                                    cy - icon_sz * 0.5,
                                    icon_sz,
                                    &fg,
                                );
                            }
                            drop(xf_guard.take());
                        }
                    }
                }
                hits.push(BarHit { wid, rect });
                Ok(())
            };

            if let Some(li) = geom.left_island {
                let li = shift(li);
                let mut x = li.x + 10.0;
                for (idx, wid) in groups.left.iter().enumerate() {
                    let w = width_of(wid);
                    if x + w <= li.right() - 2.0 {
                        draw_item(
                            dc,
                            text,
                            wid,
                            Rect::new(x, li.y, w, li.h),
                            &mut hits,
                            &mut media_sub_hits,
                        )?;
                    }
                    x += w;
                    if idx + 1 < groups.left.len() {
                        if *wid == "active_app" {
                            let dcy = li.y + li.h * 0.5;
                            unsafe {
                                dc.DrawLine(
                                    Vector2 {
                                        X: x + item_gap * 0.5,
                                        Y: dcy - 7.0,
                                    },
                                    Vector2 {
                                        X: x + item_gap * 0.5,
                                        Y: dcy + 7.0,
                                    },
                                    &div_b,
                                    1.0,
                                    None,
                                );
                            }
                        }
                        x += item_gap;
                    }
                }
            }
            if let Some(ci) = geom.center_island
                && !groups.center_items.is_empty()
            {
                let ci = shift(ci);
                let mut x = ci.x + 10.0;
                for (idx, wid) in groups.center_items.iter().enumerate() {
                    let w = width_of(wid);
                    if x + w <= ci.right() - 2.0 {
                        draw_item(
                            dc,
                            text,
                            wid,
                            Rect::new(x, ci.y, w, ci.h),
                            &mut hits,
                            &mut media_sub_hits,
                        )?;
                    }
                    x += w;
                    if idx + 1 < groups.center_items.len() {
                        x += item_gap;
                    }
                }
            }
            if let Some(ri) = geom.right_island {
                let ri = shift(ri);
                let mut x = ri.x + 10.0;
                for (idx, wid) in groups.right.iter().enumerate() {
                    let w = width_of(wid);
                    if x + w <= ri.right() - 2.0 {
                        draw_item(
                            dc,
                            text,
                            wid,
                            Rect::new(x, ri.y, w, ri.h),
                            &mut hits,
                            &mut media_sub_hits,
                        )?;
                    }
                    x += w;
                    if idx + 1 < groups.right.len() {
                        if *wid == "sys_stats" {
                            let dcy = ri.y + ri.h * 0.5;
                            unsafe {
                                dc.DrawLine(
                                    Vector2 {
                                        X: x + item_gap * 0.5,
                                        Y: dcy - 7.0,
                                    },
                                    Vector2 {
                                        X: x + item_gap * 0.5,
                                        Y: dcy + 7.0,
                                    },
                                    &div_b,
                                    1.0,
                                    None,
                                );
                            }
                        }
                        x += item_gap;
                    }
                }
                if show_update_pill {
                    if !groups.right.is_empty() {
                        x += item_gap;
                    }
                    let pill_h = (ri.h - 6.0).clamp(18.0, 24.0);
                    let pill_y = ri.y + (ri.h - pill_h) * 0.5;
                    let ur = Rect::new(x, pill_y, update_pill_w, pill_h);
                    let is_hov = hovered == Some("update_now");
                    let u_bg = make_brush(
                        dc,
                        Rgba::new(0x10, 0xB9, 0x81, if is_hov { 92 } else { 58 }),
                    )?;
                    let u_bd = make_brush(
                        dc,
                        Rgba::new(0x34, 0xD3, 0x99, if is_hov { 235 } else { 185 }),
                    )?;
                    fill_rr(dc, ur, pill_h * 0.5, &u_bg);
                    if bar_update_downloading {
                        let pct = bar_update_progress.unwrap_or(0.0).clamp(0.0, 1.0);
                        let prog_b = make_brush(dc, Rgba::new(0x10, 0xB9, 0x81, 145))?;
                        fill_rr(
                            dc,
                            Rect::new(ur.x, ur.y, (ur.w * pct).max(pill_h), ur.h),
                            pill_h * 0.5,
                            &prog_b,
                        );
                    }
                    stroke_rr(dc, ur, pill_h * 0.5, &u_bd, 1.0);
                    let lbl = if bar_update_downloading {
                        let pct =
                            (bar_update_progress.unwrap_or(0.0).clamp(0.0, 1.0) * 100.0).round()
                                as u32;
                        format!("{pct}%")
                    } else {
                        "Update".to_owned()
                    };
                    let u_fg = as_brush(&make_brush(
                        dc,
                        if tok.is_dark {
                            Rgba::new(0xEC, 0xFD, 0xF5, 255)
                        } else {
                            Rgba::new(0x06, 0x5F, 0x46, 255)
                        },
                    )?)?;
                    text.draw_text(
                        dc,
                        &lbl,
                        D2D_RECT_F {
                            left: ur.x + 6.0,
                            top: ur.y,
                            right: ur.right() - 6.0,
                            bottom: ur.bottom(),
                        },
                        &u_fg,
                        TextStyle {
                            family: DEFAULT_FONT_FAMILY,
                            size_dip: FONT_CAPTION,
                            semibold: true,
                            centered: true,
                        },
                    )?;
                    hits.push(BarHit {
                        wid: "update_now",
                        rect: ur,
                    });
                }
            }
            if let Some((_drag_wid, drag_anchor, drag_cur_x, drop_x)) = drag_overlay {
                let origin_r = Rect::new(
                    drag_anchor.x,
                    top_pad + 3.0,
                    drag_anchor.w,
                    drag_bar_h - 6.0,
                );
                let ghost_bg = make_brush(
                    dc,
                    Rgba::new(tok.accent.r, tok.accent.g, tok.accent.b, 56),
                )?;
                let ghost_rim = make_brush(dc, tok.accent)?;
                fill_rr(dc, origin_r, 8.0, &ghost_bg);
                stroke_rr(dc, origin_r, 8.0, &ghost_rim, 1.2);
                // Floating translucent pill following cursor X
                let gw = drag_anchor.w.clamp(24.0, 72.0);
                let gx = (drag_cur_x - gw * 0.5).clamp(4.0, (drag_bar_w - gw - 4.0).max(4.0));
                let ghost_r = Rect::new(gx, top_pad + 4.0, gw, drag_bar_h - 8.0);
                let fbg = make_brush(
                    dc,
                    Rgba::new(tok.accent.r, tok.accent.g, tok.accent.b, 92),
                )?;
                fill_rr(dc, ghost_r, 9.0, &fbg);
                // Crisp vertical drop indicator line at target insertion point
                let drop_r = Rect::new(drop_x - 1.5, top_pad + 4.0, 3.0, drag_bar_h - 8.0);
                fill_rr(dc, drop_r, 1.5, &ghost_rim);
            }
            Ok(())
        });
        if let Err(err) = draw_res {
            let _ = self.recover_gpu_if_lost(&err);
            return Err(err);
        }
        self.hits = hits;
        self.media_bar_sub_hits = media_sub_hits;
        Ok(())
    }

    pub(super) fn popup_corner_radius(style: crate::config::schema::CornerStyle) -> f32 {
        match style {
            crate::config::schema::CornerStyle::Sharp => 0.0,
            crate::config::schema::CornerStyle::Soft => 4.0,
            crate::config::schema::CornerStyle::Rounded => 8.0,
        }
    }

    pub(super) fn draw_popup_rim(
        dc: &ID2D1DeviceContext,
        lw: f32,
        lh: f32,
        radius_dip: f32,
        tok: &SemanticTokens,
    ) -> Result<()> {
        let rim_col = if tok.high_contrast {
            tok.bar_border
        } else if tok.is_dark {
            Rgba::new(255, 255, 255, 38)
        } else {
            Rgba::new(0, 0, 0, 26)
        };
        let rim = make_brush(dc, rim_col)?;
        // Match DWM rounded clip edge cleanly with inset border radius (stroke_rr insets 0.5 DIP).
        let border_rad = if radius_dip > 0.5 {
            (radius_dip - 0.5).max(0.0)
        } else {
            0.0
        };
        stroke_rr(dc, Rect::new(0.0, 0.0, lw, lh), border_rad, &rim, 1.0);
        let spec_col = if tok.high_contrast {
            tok.specular_top
        } else if tok.is_dark {
            Rgba::new(255, 255, 255, 72)
        } else {
            Rgba::new(255, 255, 255, 230)
        };
        draw_specular_top_edge(dc, 0.0, 0.75, lw, radius_dip, spec_col);
        Ok(())
    }
}
