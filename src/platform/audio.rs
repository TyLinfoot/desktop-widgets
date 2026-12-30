//! Volume, mute and level of the default speakers and microphone.

use windows::Win32::Media::Audio::Endpoints::{IAudioEndpointVolume, IAudioMeterInformation};
use windows::Win32::Media::Audio::{
    EDataFlow, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator, eCapture, eMultimedia, eRender,
};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
use windows::core::Result;

#[derive(Clone, Copy, PartialEq)]
pub enum Device {
    Speakers,
    Microphone,
}

fn device(which: Device) -> Result<IMMDevice> {
    let flow: EDataFlow = if which == Device::Speakers { eRender } else { eCapture };
    unsafe {
        let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        all.GetDefaultAudioEndpoint(flow, eMultimedia)
    }
}

fn endpoint(which: Device) -> Result<IAudioEndpointVolume> {
    unsafe { device(which)?.Activate(CLSCTX_ALL, None) }
}

/// Volume from 0 to 1, and whether it is muted. `None` without such a device.
pub fn volume(which: Device) -> Option<(f32, bool)> {
    let e = endpoint(which).ok()?;
    unsafe { Some((e.GetMasterVolumeLevelScalar().ok()?, e.GetMute().ok()?.as_bool())) }
}

pub fn set_volume(which: Device, level: f32) {
    if let Ok(e) = endpoint(which) {
        let _ = unsafe { e.SetMasterVolumeLevelScalar(level.clamp(0.0, 1.0), std::ptr::null()) };
    }
}

pub fn toggle_mute(which: Device) {
    if let (Ok(e), Some((_, muted))) = (endpoint(which), volume(which)) {
        let _ = unsafe { e.SetMute(!muted, std::ptr::null()) };
    }
}

/// Reads how loud the speakers are right now. It never records any sound.
pub struct Meter(IAudioMeterInformation);

impl Meter {
    pub fn new() -> Option<Self> {
        unsafe { device(Device::Speakers).ok()?.Activate(CLSCTX_ALL, None).ok().map(Self) }
    }

    pub fn peak(&self) -> f32 {
        unsafe { self.0.GetPeakValue().unwrap_or(0.0) }
    }
}
