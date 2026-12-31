//! D3D11 + DXGI + Direct2D + DirectWrite GPU device ownership and loss recovery.

use windows::Win32::Graphics::Direct2D::{
    D2D1_FACTORY_OPTIONS, D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1CreateFactory, ID2D1Device,
    ID2D1Factory1,
};
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_UNKNOWN, D3D_DRIVER_TYPE_WARP,
    D3D_FEATURE_LEVEL_10_0, D3D_FEATURE_LEVEL_10_1, D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_11_1,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION, D3D11CreateDevice, ID3D11Device,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWriteCreateFactory, IDWriteFactory,
};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, DXGI_ERROR_DEVICE_REMOVED, DXGI_ERROR_DEVICE_RESET,
    DXGI_GPU_PREFERENCE_MINIMUM_POWER, IDXGIAdapter1, IDXGIDevice, IDXGIFactory6,
};
use windows::core::Interface;

use crate::error::{Result, WinBarError};

/// Checks whether a COM HRESULT indicates GPU device loss requiring recreation.
pub fn is_device_lost(hr: i32) -> bool {
    hr == DXGI_ERROR_DEVICE_REMOVED.0 || hr == DXGI_ERROR_DEVICE_RESET.0
}

/// Owns the D3D11 device, Direct2D factory/device, and DirectWrite factory on the UI thread.
pub struct GpuDevice {
    pub _d3d_device: ID3D11Device,
    pub _dxgi_device: IDXGIDevice,
    pub d2d_factory: ID2D1Factory1,
    pub d2d_device: ID2D1Device,
    pub dwrite_factory: IDWriteFactory,
    pub adapter_name: String,
    pub is_software: bool,
}

impl GpuDevice {
    /// Creates a BGRA-capable D3D11/D2D/DWrite stack preferring low-power hardware,
    /// falling back to default hardware and finally WARP software rendering.
    pub fn create() -> Result<Self> {
        let (d3d_device, adapter_name, is_software) = create_d3d11_device()?;
        let dxgi_device: IDXGIDevice = d3d_device.cast().map_err(|err| WinBarError::ComInit {
            hresult: err.code().0,
            context: "ID3D11Device -> IDXGIDevice",
        })?;

        let options = D2D1_FACTORY_OPTIONS::default();
        // SAFETY: Single-threaded D2D1 factory strictly owned by the UI thread.
        let d2d_factory: ID2D1Factory1 =
            unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, Some(&options)) }
                .map_err(|err| WinBarError::ComInit {
                    hresult: err.code().0,
                    context: "D2D1CreateFactory",
                })?;

        // SAFETY: Valid DXGI device matching BGRA support requirement.
        let d2d_device = unsafe { d2d_factory.CreateDevice(&dxgi_device) }.map_err(|err| {
            WinBarError::ComInit {
                hresult: err.code().0,
                context: "ID2D1Factory1::CreateDevice",
            }
        })?;

        // SAFETY: Shared DirectWrite factory.
        let dwrite_factory: IDWriteFactory = unsafe {
            DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)
        }
        .map_err(|err| WinBarError::ComInit {
            hresult: err.code().0,
            context: "DWriteCreateFactory",
        })?;

        tracing::info!(
            adapter = %adapter_name,
            software = is_software,
            "GPU device initialized (D3D11 + Direct2D + DirectWrite)"
        );

        Ok(Self {
            _d3d_device: d3d_device,
            _dxgi_device: dxgi_device,
            d2d_factory,
            d2d_device,
            dwrite_factory,
            adapter_name,
            is_software,
        })
    }

    /// Recreates the GPU stack after device removal/reset or display reconfiguration.
    pub fn recreate() -> Result<Self> {
        tracing::warn!("Recreating GPU device after device loss or reset");
        Self::create()
    }
}

fn create_d3d11_device() -> Result<(ID3D11Device, String, bool)> {
    let levels = [
        D3D_FEATURE_LEVEL_11_1,
        D3D_FEATURE_LEVEL_11_0,
        D3D_FEATURE_LEVEL_10_1,
        D3D_FEATURE_LEVEL_10_0,
    ];
    let flags = D3D11_CREATE_DEVICE_BGRA_SUPPORT;

    // 1. Prefer low-power hardware adapter via IDXGIFactory6.
    if let Ok(factory) = unsafe { CreateDXGIFactory1::<IDXGIFactory6>() } {
        let mut idx = 0u32;
        while let Ok(adapter) = unsafe {
            factory
                .EnumAdapterByGpuPreference::<IDXGIAdapter1>(idx, DXGI_GPU_PREFERENCE_MINIMUM_POWER)
        } {
            idx += 1;
            let desc = unsafe { adapter.GetDesc1() }.ok();
            let name = desc
                .as_ref()
                .map(|d| utf16_z(&d.Description))
                .unwrap_or_else(|| "Hardware Adapter".to_owned());
            let mut device = None;
            let res = unsafe {
                D3D11CreateDevice(
                    &adapter,
                    D3D_DRIVER_TYPE_UNKNOWN,
                    Default::default(),
                    flags,
                    Some(&levels),
                    D3D11_SDK_VERSION,
                    Some(&mut device),
                    None,
                    None,
                )
            };
            if res.is_ok()
                && let Some(dev) = device
            {
                return Ok((dev, name, false));
            }
        }
    }

    // 2. Fallback: default hardware driver.
    let mut device = None;
    if unsafe {
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            Default::default(),
            flags,
            Some(&levels),
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            None,
        )
    }
    .is_ok()
        && let Some(dev) = device
    {
        return Ok((dev, "Default Hardware GPU".to_owned(), false));
    }

    // 3. Final fallback: WARP software rasterizer.
    let mut warp_device = None;
    unsafe {
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_WARP,
            Default::default(),
            flags,
            Some(&levels),
            D3D11_SDK_VERSION,
            Some(&mut warp_device),
            None,
            None,
        )
    }
    .map_err(|err| WinBarError::ComInit {
        hresult: err.code().0,
        context: "D3D11CreateDevice(WARP)",
    })?;
    let dev = warp_device.ok_or(WinBarError::ComInit {
        hresult: -1,
        context: "D3D11CreateDevice returned null",
    })?;
    tracing::warn!("Using WARP software D3D11 fallback");
    Ok((dev, "Microsoft Basic Render (WARP)".to_owned(), true))
}

fn utf16_z(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_device_lost_hresults() {
        assert!(is_device_lost(DXGI_ERROR_DEVICE_REMOVED.0));
        assert!(is_device_lost(DXGI_ERROR_DEVICE_RESET.0));
        assert!(!is_device_lost(0));
        assert!(!is_device_lost(0x8000_4005u32 as i32));
    }
}
