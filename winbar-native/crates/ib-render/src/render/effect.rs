//! Minimal COM effect graph nodes for `CompositionEffectFactory`.
//!
//! Used to run Direct2D's `Saturation` effect directly on Windows' live `HostBackdropBrush`
//! inside the compositor, turning flat washed-out blur into vibrant liquid glass.

use windows::Foundation::{IPropertyValue, PropertyValue};
use windows::Graphics::Effects::{
    IGraphicsEffect, IGraphicsEffect_Impl, IGraphicsEffectSource, IGraphicsEffectSource_Impl,
};
use windows::Win32::Foundation::E_INVALIDARG;
use windows::Win32::Graphics::Direct2D::{CLSID_D2D1GaussianBlur, CLSID_D2D1Saturation};
use windows::Win32::System::WinRT::Graphics::Direct2D::{
    GRAPHICS_EFFECT_PROPERTY_MAPPING, IGraphicsEffectD2D1Interop, IGraphicsEffectD2D1Interop_Impl,
};
use windows::core::{GUID, HSTRING, Interface, PCWSTR, Result, implement};

pub enum EffectValue {
    F32(f32),
    U32(u32),
}

#[implement(IGraphicsEffect, IGraphicsEffectSource, IGraphicsEffectD2D1Interop)]
pub struct Effect {
    id: GUID,
    values: Vec<EffectValue>,
    source: IGraphicsEffectSource,
}

impl Effect {
    /// Boosts or reduces saturation (`1.0` = neutral, `1.55` dark / `1.35` light for vibrant glass).
    pub fn saturation(source: IGraphicsEffectSource, amount: f32) -> IGraphicsEffect {
        Effect {
            id: CLSID_D2D1Saturation,
            values: vec![EffectValue::F32(amount)],
            source,
        }
        .into()
    }

    /// Gaussian blur with hard border mode (prevents transparent edges creeping in).
    pub fn blur(source: IGraphicsEffectSource, sigma: f32) -> IGraphicsEffect {
        Effect {
            id: CLSID_D2D1GaussianBlur,
            values: vec![
                EffectValue::F32(sigma),
                EffectValue::U32(1), // balanced optimization
                EffectValue::U32(1), // hard border
            ],
            source,
        }
        .into()
    }
}

impl IGraphicsEffect_Impl for Effect_Impl {
    fn Name(&self) -> Result<HSTRING> {
        Ok(HSTRING::new())
    }

    fn SetName(&self, _: &HSTRING) -> Result<()> {
        Ok(())
    }
}

impl IGraphicsEffectSource_Impl for Effect_Impl {}

impl IGraphicsEffectD2D1Interop_Impl for Effect_Impl {
    fn GetEffectId(&self) -> Result<GUID> {
        Ok(self.id)
    }

    fn GetNamedPropertyMapping(
        &self,
        _: &PCWSTR,
        _: *mut u32,
        _: *mut GRAPHICS_EFFECT_PROPERTY_MAPPING,
    ) -> Result<()> {
        Err(E_INVALIDARG.into())
    }

    fn GetPropertyCount(&self) -> Result<u32> {
        Ok(self.values.len() as u32)
    }

    fn GetProperty(&self, index: u32) -> Result<IPropertyValue> {
        match self.values.get(index as usize) {
            Some(EffectValue::F32(v)) => PropertyValue::CreateSingle(*v)?.cast(),
            Some(EffectValue::U32(v)) => PropertyValue::CreateUInt32(*v)?.cast(),
            None => Err(E_INVALIDARG.into()),
        }
    }

    fn GetSource(&self, _: u32) -> Result<IGraphicsEffectSource> {
        Ok(self.source.clone())
    }

    fn GetSourceCount(&self) -> Result<u32> {
        Ok(1)
    }
}

