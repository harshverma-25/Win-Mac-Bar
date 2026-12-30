//! Popup window & subclassed edit box Win32 procedures (split from window_proc.rs).

use super::*;

pub(super) unsafe extern "system" fn edit_subclass_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    id_subclass: usize,
    ref_data: usize,
) -> LRESULT {
    match msg {
        WM_KEYDOWN if matches!(wparam.0, VK_ESCAPE | VK_RETURN | VK_UP | VK_DOWN | VK_TAB) => {
            if ref_data != 0 {
                let bar_hwnd = HWND(ref_data as *mut _);
                unsafe {
                    let _ = SendMessageW(bar_hwnd, WM_APP_POPUP_KEY, Some(wparam), Some(lparam));
                }
                return LRESULT(0);
            }
        }
        WM_NCDESTROY => unsafe {
            let _ = RemoveWindowSubclass(hwnd, Some(edit_subclass_proc), id_subclass);
        },
        windows::Win32::UI::WindowsAndMessaging::WM_PAINT => {
            let res = unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) };
            let len = unsafe { GetWindowTextLengthW(hwnd) };
            if len == 0 {
                let cid = unsafe {
                    GetWindowLongPtrW(hwnd, windows::Win32::UI::WindowsAndMessaging::GWLP_ID)
                };
                let placeholder = match cid {
                    1 => Some("Spotlight Search"),
                    2 => Some("Search YouTube or Music folder…"),
                    3 => Some("Enter Wi-Fi password"),
                    _ => None,
                };
                if let Some(txt) = placeholder {
                    unsafe {
                        let hdc = windows::Win32::Graphics::Gdi::GetDC(Some(hwnd));
                        if !hdc.0.is_null() {
                            let hfont = SendMessageW(
                                hwnd,
                                windows::Win32::UI::WindowsAndMessaging::WM_GETFONT,
                                None,
                                None,
                            );
                            let old_font = if hfont.0 != 0 {
                                windows::Win32::Graphics::Gdi::SelectObject(
                                    hdc,
                                    HGDIOBJ(hfont.0 as *mut _),
                                )
                            } else {
                                HGDIOBJ::default()
                            };
                            let mut rc = windows::Win32::Foundation::RECT::default();
                            let _ = windows::Win32::UI::WindowsAndMessaging::GetClientRect(
                                hwnd, &mut rc,
                            );
                            let parent_hwnd =
                                windows::Win32::UI::WindowsAndMessaging::GetParent(hwnd)
                                    .unwrap_or_default();
                            let prop_d = HSTRING::from(PROP_POPUP_DARK);
                            let packed = windows::Win32::UI::WindowsAndMessaging::GetPropW(
                                parent_hwnd,
                                PCWSTR(prop_d.as_ptr()),
                            )
                            .0 as usize;
                            let is_dark = (packed & 1) != 0;
                            SetTextColor(
                                hdc,
                                windows::Win32::Foundation::COLORREF(if is_dark {
                                    0x00A8_9E98
                                } else {
                                    0x0078_7068
                                }),
                            );
                            windows::Win32::Graphics::Gdi::SetBkMode(
                                hdc,
                                windows::Win32::Graphics::Gdi::TRANSPARENT,
                            );
                            let mut wide: Vec<u16> = txt.encode_utf16().collect();
                            let _ = windows::Win32::Graphics::Gdi::DrawTextW(
                                hdc,
                                &mut wide,
                                &mut rc,
                                windows::Win32::Graphics::Gdi::DT_VCENTER
                                    | windows::Win32::Graphics::Gdi::DT_SINGLELINE
                                    | windows::Win32::Graphics::Gdi::DT_NOPREFIX,
                            );
                            if hfont.0 != 0 {
                                let _ = windows::Win32::Graphics::Gdi::SelectObject(hdc, old_font);
                            }
                            let _ = windows::Win32::Graphics::Gdi::ReleaseDC(Some(hwnd), hdc);
                        }
                    }
                }
            }
            return res;
        }
        _ => {}
    }
    // Preserve all native editing, selection, clipboard, and IME (`WM_IME_*`) handling untouched.
    unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
}

pub(super) unsafe extern "system" fn popup_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let bar_raw = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) };
    if bar_raw != 0 {
        let bar_hwnd = HWND(bar_raw as *mut _);
        match msg {
            WM_ERASEBKGND => {
                return LRESULT(1);
            }
            WM_CTLCOLOREDIT => {
                let hdc = HDC(wparam.0 as *mut _);
                let prop_d = HSTRING::from(PROP_POPUP_DARK);
                let prop_b = HSTRING::from(PROP_POPUP_BRUSH);
                let packed = unsafe {
                    windows::Win32::UI::WindowsAndMessaging::GetPropW(hwnd, PCWSTR(prop_d.as_ptr()))
                }
                .0 as usize;
                let is_dark = (packed & 1) != 0;
                let fg_raw = (packed >> 1) as u32;
                let brush = unsafe {
                    windows::Win32::UI::WindowsAndMessaging::GetPropW(hwnd, PCWSTR(prop_b.as_ptr()))
                };
                unsafe {
                    if fg_raw != 0 {
                        SetTextColor(hdc, windows::Win32::Foundation::COLORREF(fg_raw));
                    } else if is_dark {
                        SetTextColor(hdc, windows::Win32::Foundation::COLORREF(0x00F7_F5F5));
                    } else {
                        SetTextColor(hdc, windows::Win32::Foundation::COLORREF(0x001F_1A18));
                    }
                    windows::Win32::Graphics::Gdi::SetBkMode(
                        hdc,
                        windows::Win32::Graphics::Gdi::TRANSPARENT,
                    );
                    if !brush.0.is_null() {
                        return LRESULT(brush.0 as isize);
                    }
                }
                return LRESULT(0);
            }
            WM_SETCURSOR if (lparam.0 & 0xFFFF) == 1 => {
                let kind = unsafe {
                    SendMessageW(bar_hwnd, WM_APP_POPUP_SETCURSOR, None, None).0
                };
                let idc = match kind {
                    2 => IDC_IBEAM,
                    1 => IDC_HAND,
                    _ => IDC_ARROW,
                };
                if let Ok(cur) = unsafe { LoadCursorW(None, idc) } {
                    unsafe {
                        let _ = windows::Win32::UI::WindowsAndMessaging::SetCursor(Some(cur));
                    }
                    return LRESULT(1);
                }
            }
            WM_MOUSEMOVE => {
                unsafe {
                    use windows::Win32::UI::Input::KeyboardAndMouse::{
                        TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent,
                    };
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    let _ = TrackMouseEvent(&mut tme);
                    let _ = SendMessageW(bar_hwnd, WM_APP_POPUP_MOVE, Some(wparam), Some(lparam));
                }
                return LRESULT(0);
            }
            0x02A3 /* WM_MOUSELEAVE */ => {
                // Send out-of-bounds coords (-1, -1) so every popup cleanly clears hover states.
                let offscreen = LPARAM(((-1i16 as u16 as usize) | ((-1i16 as u16 as usize) << 16)) as isize);
                unsafe {
                    let _ = SendMessageW(bar_hwnd, WM_APP_POPUP_MOVE, Some(WPARAM(0)), Some(offscreen));
                }
                return LRESULT(0);
            }
            WM_LBUTTONDOWN => {
                unsafe {
                    let _ = windows::Win32::UI::Input::KeyboardAndMouse::SetFocus(Some(hwnd));
                    let _ = SendMessageW(bar_hwnd, WM_APP_POPUP_DOWN, Some(wparam), Some(lparam));
                }
                return LRESULT(0);
            }
            WM_LBUTTONUP => {
                unsafe {
                    let _ = SendMessageW(bar_hwnd, WM_APP_POPUP_UP, Some(wparam), Some(lparam));
                }
                return LRESULT(0);
            }
            WM_CAPTURECHANGED => {
                // Never fire click actions on capture loss; cancel active drags/pending clicks.
                unsafe {
                    let _ = SendMessageW(
                        bar_hwnd,
                        WM_APP_POPUP_CAPTURE_LOST,
                        Some(wparam),
                        Some(lparam),
                    );
                }
                return LRESULT(0);
            }
            WM_KEYDOWN => {
                unsafe {
                    let _ = SendMessageW(bar_hwnd, WM_APP_POPUP_KEY, Some(wparam), Some(lparam));
                }
                return LRESULT(0);
            }
            0x0102 /* WM_CHAR */ => {
                unsafe {
                    let _ = SendMessageW(bar_hwnd, WM_APP_POPUP_CHAR, Some(wparam), Some(lparam));
                }
                return LRESULT(0);
            }
            0x020A /* WM_MOUSEWHEEL */ => {
                unsafe {
                    let _ = SendMessageW(bar_hwnd, WM_APP_POPUP_WHEEL, Some(wparam), Some(lparam));
                }
                return LRESULT(0);
            }
            WM_COMMAND if ((wparam.0 >> 16) & 0xFFFF) as u32 == EN_CHANGE => {
                unsafe {
                    let _ = PostMessageW(Some(bar_hwnd), WM_APP_SPOTLIGHT_QUERY, WPARAM(0), lparam);
                }
                return LRESULT(0);
            }
            0x0233 /* WM_DROPFILES */ => {
                unsafe {
                    #[link(name = "shell32")]
                    unsafe extern "system" {
                        fn DragQueryFileW(
                            h_drop: *mut core::ffi::c_void,
                            i_file: u32,
                            lpsz_file: *mut u16,
                            cch: u32,
                        ) -> u32;
                        fn DragFinish(h_drop: *mut core::ffi::c_void);
                    }
                    let hdrop = wparam.0 as *mut core::ffi::c_void;
                    let count = DragQueryFileW(hdrop, u32::MAX, std::ptr::null_mut(), 0).min(32);
                    let mut paths = Vec::with_capacity(count as usize);
                    for i in 0..count {
                        let len = DragQueryFileW(hdrop, i, std::ptr::null_mut(), 0);
                        if len > 0 {
                            let mut buf = vec![0u16; (len as usize) + 1];
                            let got = DragQueryFileW(hdrop, i, buf.as_mut_ptr(), buf.len() as u32);
                            if got > 0 {
                                paths.push(String::from_utf16_lossy(&buf[..got as usize]));
                            }
                        }
                    }
                    DragFinish(hdrop);
                    if !paths.is_empty() {
                        let boxed = Box::into_raw(Box::new(paths));
                        if PostMessageW(
                            Some(bar_hwnd),
                            WM_APP_POPUP_DROPFILES,
                            WPARAM(boxed as usize),
                            LPARAM(0),
                        )
                        .is_err()
                        {
                            // Reclaim heap payload if posting failed (WB-12).
                            drop(Box::from_raw(boxed));
                        }
                    }
                }
                return LRESULT(0);
            }
            WM_ACTIVATE if (wparam.0 & 0xFFFF) as u32 == WA_INACTIVE => {
                unsafe {
                    let _ =
                        PostMessageW(Some(bar_hwnd), WM_APP_POPUP_DEACTIVATE, WPARAM(0), lparam);
                }
                return LRESULT(0);
            }
            _ => {}
        }
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}
