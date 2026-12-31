//! Lightweight SVG path subset parser and Direct2D geometry builder for WinBar icons.
//!
//! Supports the commands used across WinBar's 67-icon SVG catalog (`M/m`, `L/l`, `H/h`,
//! `V/v`, `C/c`, `Q/q`, `A/a`, `Z/z`) with zero external XML/SVG crate overhead.

use windows::Win32::Graphics::Direct2D::Common::{
    D2D_SIZE_F, D2D1_BEZIER_SEGMENT, D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_END_CLOSED,
    D2D1_FIGURE_END_OPEN,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ARC_SEGMENT, D2D1_ARC_SIZE, D2D1_QUADRATIC_BEZIER_SEGMENT, D2D1_SWEEP_DIRECTION,
    ID2D1Factory1, ID2D1PathGeometry,
};
use windows_numerics::Vector2;

use crate::error::{Result, WinBarError};

/// Parsed absolute SVG path commands ready for Direct2D playback.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PathCmd {
    MoveTo(f32, f32),
    LineTo(f32, f32),
    CubicTo {
        c1x: f32,
        c1y: f32,
        c2x: f32,
        c2y: f32,
        x: f32,
        y: f32,
    },
    QuadTo {
        cx: f32,
        cy: f32,
        x: f32,
        y: f32,
    },
    ArcTo {
        rx: f32,
        ry: f32,
        x_rotation: f32,
        large_arc: bool,
        sweep: bool,
        x: f32,
        y: f32,
    },
    Close,
}

/// Parses an SVG `d` path string into absolute `PathCmd` instructions.
pub fn parse_svg_path(data: &str) -> Vec<PathCmd> {
    let mut cmds = Vec::new();
    let tokens = tokenize(data);
    let mut i = 0;
    let mut current_cmd = '\0';
    let mut cur_x = 0.0f32;
    let mut cur_y = 0.0f32;
    let mut start_x = 0.0f32;
    let mut start_y = 0.0f32;
    let mut last_cubic_c2: Option<(f32, f32)> = None;

    while i < tokens.len() {
        if let Token::Cmd(c) = tokens[i] {
            current_cmd = c;
            i += 1;
            if matches!(c, 'Z' | 'z') {
                cmds.push(PathCmd::Close);
                cur_x = start_x;
                cur_y = start_y;
                last_cubic_c2 = None;
                continue;
            }
        }
        match current_cmd {
            'M' | 'm' => {
                let (Some(x), Some(y)) = (num_at(&tokens, i), num_at(&tokens, i + 1)) else {
                    break;
                };
                i += 2;
                let (ax, ay) = if current_cmd == 'm' {
                    (cur_x + x, cur_y + y)
                } else {
                    (x, y)
                };
                cmds.push(PathCmd::MoveTo(ax, ay));
                cur_x = ax;
                cur_y = ay;
                start_x = ax;
                start_y = ay;
                last_cubic_c2 = None;
                // Per SVG spec, subsequent coordinate pairs after MoveTo act as LineTo.
                current_cmd = if current_cmd == 'm' { 'l' } else { 'L' };
            }
            'L' | 'l' => {
                let (Some(x), Some(y)) = (num_at(&tokens, i), num_at(&tokens, i + 1)) else {
                    break;
                };
                i += 2;
                let (ax, ay) = if current_cmd == 'l' {
                    (cur_x + x, cur_y + y)
                } else {
                    (x, y)
                };
                cmds.push(PathCmd::LineTo(ax, ay));
                cur_x = ax;
                cur_y = ay;
                last_cubic_c2 = None;
            }
            'H' | 'h' => {
                let Some(x) = num_at(&tokens, i) else { break };
                i += 1;
                cur_x = if current_cmd == 'h' { cur_x + x } else { x };
                cmds.push(PathCmd::LineTo(cur_x, cur_y));
                last_cubic_c2 = None;
            }
            'V' | 'v' => {
                let Some(y) = num_at(&tokens, i) else { break };
                i += 1;
                cur_y = if current_cmd == 'v' { cur_y + y } else { y };
                cmds.push(PathCmd::LineTo(cur_x, cur_y));
                last_cubic_c2 = None;
            }
            'C' | 'c' => {
                let (Some(x1), Some(y1), Some(x2), Some(y2), Some(x), Some(y)) = (
                    num_at(&tokens, i),
                    num_at(&tokens, i + 1),
                    num_at(&tokens, i + 2),
                    num_at(&tokens, i + 3),
                    num_at(&tokens, i + 4),
                    num_at(&tokens, i + 5),
                ) else {
                    break;
                };
                i += 6;
                let (ox, oy) = if current_cmd == 'c' {
                    (cur_x, cur_y)
                } else {
                    (0.0, 0.0)
                };
                let (c2x, c2y) = (ox + x2, oy + y2);
                let (ax, ay) = (ox + x, oy + y);
                cmds.push(PathCmd::CubicTo {
                    c1x: ox + x1,
                    c1y: oy + y1,
                    c2x,
                    c2y,
                    x: ax,
                    y: ay,
                });
                last_cubic_c2 = Some((c2x, c2y));
                cur_x = ax;
                cur_y = ay;
            }
            'S' | 's' => {
                let (Some(x2), Some(y2), Some(x), Some(y)) = (
                    num_at(&tokens, i),
                    num_at(&tokens, i + 1),
                    num_at(&tokens, i + 2),
                    num_at(&tokens, i + 3),
                ) else {
                    break;
                };
                i += 4;
                let (ox, oy) = if current_cmd == 's' {
                    (cur_x, cur_y)
                } else {
                    (0.0, 0.0)
                };
                // Per SVG spec: first control point is reflection of previous cubic c2 across current point.
                let (c1x, c1y) = match last_cubic_c2 {
                    Some((px, py)) => (2.0 * cur_x - px, 2.0 * cur_y - py),
                    None => (cur_x, cur_y),
                };
                let (c2x, c2y) = (ox + x2, oy + y2);
                let (ax, ay) = (ox + x, oy + y);
                cmds.push(PathCmd::CubicTo {
                    c1x,
                    c1y,
                    c2x,
                    c2y,
                    x: ax,
                    y: ay,
                });
                last_cubic_c2 = Some((c2x, c2y));
                cur_x = ax;
                cur_y = ay;
            }
            'Q' | 'q' => {
                let (Some(cx), Some(cy), Some(x), Some(y)) = (
                    num_at(&tokens, i),
                    num_at(&tokens, i + 1),
                    num_at(&tokens, i + 2),
                    num_at(&tokens, i + 3),
                ) else {
                    break;
                };
                i += 4;
                let (ox, oy) = if current_cmd == 'q' {
                    (cur_x, cur_y)
                } else {
                    (0.0, 0.0)
                };
                let (ax, ay) = (ox + x, oy + y);
                cmds.push(PathCmd::QuadTo {
                    cx: ox + cx,
                    cy: oy + cy,
                    x: ax,
                    y: ay,
                });
                last_cubic_c2 = None;
                cur_x = ax;
                cur_y = ay;
            }
            'A' | 'a' => {
                let (Some(rx), Some(ry), Some(x_rot), Some(la), Some(sw), Some(x), Some(y)) = (
                    num_at(&tokens, i),
                    num_at(&tokens, i + 1),
                    num_at(&tokens, i + 2),
                    num_at(&tokens, i + 3),
                    num_at(&tokens, i + 4),
                    num_at(&tokens, i + 5),
                    num_at(&tokens, i + 6),
                ) else {
                    break;
                };
                i += 7;
                let (ax, ay) = if current_cmd == 'a' {
                    (cur_x + x, cur_y + y)
                } else {
                    (x, y)
                };
                cmds.push(PathCmd::ArcTo {
                    rx: rx.abs(),
                    ry: ry.abs(),
                    x_rotation: x_rot,
                    large_arc: la != 0.0,
                    sweep: sw != 0.0,
                    x: ax,
                    y: ay,
                });
                last_cubic_c2 = None;
                cur_x = ax;
                cur_y = ay;
            }
            _ => i += 1,
        }
    }
    cmds
}

#[derive(Debug, Clone, Copy)]
enum Token {
    Cmd(char),
    Num(f32),
}

fn num_at(tokens: &[Token], idx: usize) -> Option<f32> {
    match tokens.get(idx) {
        Some(Token::Num(v)) => Some(*v),
        _ => None,
    }
}

fn tokenize(data: &str) -> Vec<Token> {
    let bytes = data.as_bytes();
    let mut tokens = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let ch = bytes[i] as char;
        if ch.is_ascii_whitespace() || ch == ',' {
            i += 1;
            continue;
        }
        if ch.is_ascii_alphabetic() {
            tokens.push(Token::Cmd(ch));
            i += 1;
            continue;
        }
        let start = i;
        if matches!(ch, '-' | '+') {
            i += 1;
        }
        let mut seen_dot = false;
        while i < bytes.len() {
            let b = bytes[i] as char;
            if b.is_ascii_digit() {
                i += 1;
            } else if b == '.' && !seen_dot {
                seen_dot = true;
                i += 1;
            } else if matches!(b, 'e' | 'E') {
                i += 1;
                if i < bytes.len() && matches!(bytes[i] as char, '-' | '+') {
                    i += 1;
                }
            } else {
                break;
            }
        }
        if i > start
            && let Ok(val) = data[start..i].parse::<f32>()
        {
            tokens.push(Token::Num(val));
        } else {
            i += 1;
        }
    }
    tokens
}

/// Builds a reusable `ID2D1PathGeometry` from parsed SVG commands scaled into `viewbox` → `size`.
pub fn build_geometry(
    factory: &ID2D1Factory1,
    path_data: &str,
    viewbox: f32,
    size: f32,
) -> Result<ID2D1PathGeometry> {
    let cmds = parse_svg_path(path_data);
    let scale = if viewbox > 0.0 { size / viewbox } else { 1.0 };
    // SAFETY: Direct2D factory creates a COM-owned path geometry.
    let geom = unsafe { factory.CreatePathGeometry() }.map_err(|err| WinBarError::Window {
        operation: "CreatePathGeometry",
        win_error: err.code().0 as u32,
    })?;
    // SAFETY: Geometry sink is opened, populated, closed, and dropped strictly within this call.
    unsafe {
        let sink = geom.Open().map_err(|err| WinBarError::Window {
            operation: "PathGeometry::Open",
            win_error: err.code().0 as u32,
        })?;
        let mut in_figure = false;
        for cmd in cmds {
            match cmd {
                PathCmd::MoveTo(x, y) => {
                    if in_figure {
                        sink.EndFigure(D2D1_FIGURE_END_OPEN);
                    }
                    sink.BeginFigure(
                        Vector2 {
                            X: x * scale,
                            Y: y * scale,
                        },
                        D2D1_FIGURE_BEGIN_FILLED,
                    );
                    in_figure = true;
                }
                PathCmd::LineTo(x, y) => {
                    if in_figure {
                        sink.AddLine(Vector2 {
                            X: x * scale,
                            Y: y * scale,
                        });
                    }
                }
                PathCmd::CubicTo {
                    c1x,
                    c1y,
                    c2x,
                    c2y,
                    x,
                    y,
                } => {
                    if in_figure {
                        sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                            point1: Vector2 {
                                X: c1x * scale,
                                Y: c1y * scale,
                            },
                            point2: Vector2 {
                                X: c2x * scale,
                                Y: c2y * scale,
                            },
                            point3: Vector2 {
                                X: x * scale,
                                Y: y * scale,
                            },
                        });
                    }
                }
                PathCmd::QuadTo { cx, cy, x, y } => {
                    if in_figure {
                        sink.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT {
                            point1: Vector2 {
                                X: cx * scale,
                                Y: cy * scale,
                            },
                            point2: Vector2 {
                                X: x * scale,
                                Y: y * scale,
                            },
                        });
                    }
                }
                PathCmd::ArcTo {
                    rx,
                    ry,
                    x_rotation,
                    large_arc,
                    sweep,
                    x,
                    y,
                } => {
                    if in_figure {
                        sink.AddArc(&D2D1_ARC_SEGMENT {
                            point: Vector2 {
                                X: x * scale,
                                Y: y * scale,
                            },
                            size: D2D_SIZE_F {
                                width: rx * scale,
                                height: ry * scale,
                            },
                            rotationAngle: x_rotation,
                            sweepDirection: D2D1_SWEEP_DIRECTION(i32::from(sweep)),
                            arcSize: D2D1_ARC_SIZE(i32::from(large_arc)),
                        });
                    }
                }
                PathCmd::Close => {
                    if in_figure {
                        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                        in_figure = false;
                    }
                }
            }
        }
        if in_figure {
            sink.EndFigure(D2D1_FIGURE_END_OPEN);
        }
        sink.Close().map_err(|err| WinBarError::Window {
            operation: "GeometrySink::Close",
            win_error: err.code().0 as u32,
        })?;
    }
    Ok(geom.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_relative_and_absolute_svg_path_commands() {
        let cmds = parse_svg_path("M2 12h20m-10-8v16M4 4L20 20Z");
        assert!(matches!(cmds[0], PathCmd::MoveTo(2.0, 12.0)));
        assert!(matches!(cmds[1], PathCmd::LineTo(22.0, 12.0)));
        assert!(matches!(cmds[2], PathCmd::MoveTo(12.0, 4.0)));
        assert!(matches!(cmds[3], PathCmd::LineTo(12.0, 20.0)));
        assert!(matches!(cmds[4], PathCmd::MoveTo(4.0, 4.0)));
        assert!(matches!(cmds[5], PathCmd::LineTo(20.0, 20.0)));
        assert!(matches!(cmds[6], PathCmd::Close));
    }

    #[test]
    fn parses_cubic_and_quadratic_curves() {
        let cmds = parse_svg_path("M1 1C2 2 3 3 4 4Q5 5 6 6");
        assert_eq!(cmds.len(), 3);
        assert!(matches!(cmds[1], PathCmd::CubicTo { x: 4.0, y: 4.0, .. }));
        assert!(matches!(cmds[2], PathCmd::QuadTo { x: 6.0, y: 6.0, .. }));
    }

    #[test]
    fn parses_elliptical_arc_commands() {
        let cmds = parse_svg_path("M12 15.2a1.9 1.9 0 1 0 0 3.8A1.9 1.9 0 0 0 12 15.2Z");
        assert_eq!(cmds.len(), 4);
        assert!(matches!(
            cmds[1],
            PathCmd::ArcTo {
                rx: 1.9,
                ry: 1.9,
                large_arc: true,
                sweep: false,
                ..
            }
        ));
        assert!(matches!(cmds[3], PathCmd::Close));
    }
}
