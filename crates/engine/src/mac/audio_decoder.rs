//! The system's AAC decoder, made reachable for pages.
//!
//! Magnetite's engine carries no AAC decoder of its own: its `FFmpeg` hands
//! AAC to `AudioToolbox`. A page decodes sound in its own process, inside
//! the sandbox, and there `AudioToolbox` no longer finds its decoders unless
//! the process has made one before the sandbox started. One is enough, of
//! any kind: HE-AAC decodes after it as well.

use std::ffi::c_void;

/// `AudioStreamBasicDescription` of `<CoreAudioTypes/CoreAudioBaseTypes.h>`.
#[repr(C)]
#[derive(Default)]
struct StreamDescription {
    sample_rate: f64,
    format_id: u32,
    format_flags: u32,
    bytes_per_packet: u32,
    frames_per_packet: u32,
    bytes_per_frame: u32,
    channels_per_frame: u32,
    bits_per_channel: u32,
    reserved: u32,
}

/// `kAudioFormatMPEG4AAC` and `kAudioFormatLinearPCM`.
const AAC: u32 = u32::from_be_bytes(*b"aac ");
const PCM: u32 = u32::from_be_bytes(*b"lpcm");
/// `kAudioFormatFlagIsFloat | kAudioFormatFlagIsPacked`.
const FLOAT_PACKED: u32 = 0x1 | 0x8;

#[link(name = "AudioToolbox", kind = "framework")]
unsafe extern "C" {
    fn AudioConverterNew(
        from: *const StreamDescription,
        to: *const StreamDescription,
        converter: *mut *mut c_void,
    ) -> i32;
    fn AudioConverterDispose(converter: *mut c_void) -> i32;
}

/// Makes one AAC decoder and drops it again. Call in a page's process before
/// its sandbox starts. Without a decoder in the system nothing happens, and
/// AAC then fails to play as it would have anyway.
pub fn warm_up_aac() {
    const CHANNELS: u32 = 2;
    let aac = StreamDescription {
        sample_rate: 44_100.0,
        format_id: AAC,
        frames_per_packet: 1024,
        channels_per_frame: CHANNELS,
        ..Default::default()
    };
    let pcm = StreamDescription {
        sample_rate: aac.sample_rate,
        format_id: PCM,
        format_flags: FLOAT_PACKED,
        bytes_per_packet: 4 * CHANNELS,
        frames_per_packet: 1,
        bytes_per_frame: 4 * CHANNELS,
        channels_per_frame: CHANNELS,
        bits_per_channel: 32,
        ..Default::default()
    };
    let mut converter = std::ptr::null_mut();
    // SAFETY: both descriptions are valid for the calls, and the converter
    // is disposed of only when AudioToolbox made one.
    unsafe {
        if AudioConverterNew(&raw const aac, &raw const pcm, &raw mut converter) == 0 {
            AudioConverterDispose(converter);
        }
    }
}
