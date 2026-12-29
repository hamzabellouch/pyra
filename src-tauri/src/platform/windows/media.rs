use crate::platform::common::{
    base64_encode, clean_app_id, encode_bgra_as_png_data_url, MediaInfo,
};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::core::{Interface, RuntimeType};
use windows::Foundation::TimeSpan;
use windows_future::{AsyncStatus, IAsyncInfo, IAsyncOperation};
use windows::Graphics::Imaging::{
    BitmapAlphaMode, BitmapDecoder, BitmapInterpolationMode, BitmapPixelFormat, BitmapTransform,
    ColorManagementMode, ExifOrientationMode,
};
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession,
    GlobalSystemMediaTransportControlsSessionManager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus,
};
use windows::Storage::Streams::{DataReader, IRandomAccessStreamReference};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

const MAX_COVER_RAW_BYTES: u64 = 1_500_000;
const MAX_COVER_DIM: u32 = 128;

/// Cache cover art by (app|title|artist) so we don't re-read/decode/encode thumbnails on every poll tick.
#[derive(Default)]
struct ThumbCache {
    key: String,
    data_url: Option<String>,
}

static THUMB_CACHE: Mutex<ThumbCache> = Mutex::new(ThumbCache {
    key: String::new(),
    data_url: None,
});

/// Poll a WinRT `IAsyncOperation<T>` with a timeout so a hung media app can never deadlock the thread.
pub(crate) fn await_async_timeout<T: RuntimeType>(
    op: &IAsyncOperation<T>,
    timeout: Duration,
) -> Option<T> {
    let info = op.cast::<IAsyncInfo>().ok()?;
    let deadline = Instant::now() + timeout;
    loop {
        match info.Status().ok()? {
            AsyncStatus::Completed => return op.GetResults().ok(),
            AsyncStatus::Canceled | AsyncStatus::Error => return None,
            _ => {
                if Instant::now() >= deadline {
                    let _ = info.Cancel();
                    return None;
                }
                std::thread::sleep(Duration::from_millis(8));
            }
        }
    }
}

fn read_thumbnail_data_url(thumb_ref: &IRandomAccessStreamReference) -> Option<String> {
    let open_op = thumb_ref.OpenReadAsync().ok()?;
    let stream = await_async_timeout(&open_op, Duration::from_millis(1200))?;
    let size = stream.Size().ok()?;
    if size == 0 || size > MAX_COVER_RAW_BYTES {
        let _ = stream.Close();
        return None;
    }

    // Preferred path: decode & downscale to <=128x128 directly via Windows WIC (tiny IPC & WebView2 bitmap RAM!)
    let resized = (|| -> Option<String> {
        let dec_op = BitmapDecoder::CreateAsync(&stream).ok()?;
        let decoder = await_async_timeout(&dec_op, Duration::from_millis(1500))?;
        let w = decoder.PixelWidth().ok()?;
        let h = decoder.PixelHeight().ok()?;
        if w == 0 || h == 0 {
            return None;
        }
        let max_side = w.max(h);
        let (nw, nh) = if max_side > MAX_COVER_DIM {
            let scale = MAX_COVER_DIM as f32 / max_side as f32;
            (
                ((w as f32 * scale).round() as u32).max(1),
                ((h as f32 * scale).round() as u32).max(1),
            )
        } else {
            (w, h)
        };
        let transform = BitmapTransform::new().ok()?;
        let _ = transform.SetScaledWidth(nw);
        let _ = transform.SetScaledHeight(nh);
        let _ = transform.SetInterpolationMode(BitmapInterpolationMode::Fant);

        let px_op = decoder
            .GetPixelDataTransformedAsync(
                BitmapPixelFormat::Bgra8,
                BitmapAlphaMode::Premultiplied,
                &transform,
                ExifOrientationMode::RespectExifOrientation,
                ColorManagementMode::DoNotColorManage,
            )
            .ok()?;
        let provider = await_async_timeout(&px_op, Duration::from_millis(1500))?;
        let bgra = provider.DetachPixelData().ok()?;
        encode_bgra_as_png_data_url(nw, nh, &bgra)
    })();

    if resized.is_some() {
        let _ = stream.Close();
        return resized;
    }

    // Fallback for small images (< 48 KB) if WIC decode fails
    if size > 48_000 {
        let _ = stream.Close();
        return None;
    }
    let mime = stream
        .ContentType()
        .map(|s| s.to_string_lossy())
        .ok()
        .filter(|m| m.starts_with("image/"))
        .unwrap_or_else(|| "image/png".into());

    let input = stream.GetInputStreamAt(0).ok()?;
    let reader = DataReader::CreateDataReader(&input).ok()?;
    let load_op = reader.LoadAsync(size as u32).ok()?;
    let loaded = await_async_timeout(&load_op, Duration::from_millis(1200))?;
    if loaded == 0 {
        let _ = reader.Close();
        let _ = stream.Close();
        return None;
    }
    let mut buf = vec![0u8; loaded as usize];
    let ok = reader.ReadBytes(&mut buf).is_ok();
    let _ = reader.Close();
    let _ = stream.Close();
    if !ok {
        return None;
    }
    Some(format!("data:{mime};base64,{}", base64_encode(&buf)))
}

thread_local! {
    static SMTC_MGR: std::cell::RefCell<Option<GlobalSystemMediaTransportControlsSessionManager>> =
        const { std::cell::RefCell::new(None) };
    static COM_INIT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn get_manager() -> Option<GlobalSystemMediaTransportControlsSessionManager> {
    COM_INIT.with(|init| {
        if !init.get() {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            }
            init.set(true);
        }
    });
    SMTC_MGR.with(|cell| {
        if let Some(ref mgr) = *cell.borrow() {
            return Some(mgr.clone());
        }
        let op = GlobalSystemMediaTransportControlsSessionManager::RequestAsync().ok()?;
        let mgr = await_async_timeout(&op, Duration::from_millis(1500))?;
        *cell.borrow_mut() = Some(mgr.clone());
        Some(mgr)
    })
}

fn clear_thumb_cache() {
    let mut cache = THUMB_CACHE.lock().unwrap();
    if !cache.key.is_empty() || cache.data_url.is_some() {
        cache.key.clear();
        cache.data_url = None;
    }
}

fn get_active_session(
    mgr: &GlobalSystemMediaTransportControlsSessionManager,
) -> Option<GlobalSystemMediaTransportControlsSession> {
    match mgr.GetCurrentSession() {
        Ok(s) => Some(s),
        Err(e) => {
            // Only invalidate cached manager on real RPC disconnect errors (keep it when idle)
            let code = e.code().0 as u32;
            if matches!(code, 0x8007_06BA | 0x8001_0108) {
                SMTC_MGR.with(|cell| {
                    *cell.borrow_mut() = None;
                });
            }
            None
        }
    }
}

fn ticks_to_ms(ts: TimeSpan) -> u64 {
    if ts.Duration <= 0 {
        0
    } else {
        (ts.Duration as u64) / 10_000
    }
}

pub fn get_media_info() -> MediaInfo {
    get_media_info_with_thumb_key(&mut String::new()).0
}

/// Returns `(info, thumb_changed)`. When `last_emitted_key` already matches the active track,
/// the cached base64 thumbnail is NOT cloned at all (eliminates per-second heap churn).
pub fn get_media_info_with_thumb_key(last_emitted_key: &mut String) -> (MediaInfo, bool) {
    let Some(mgr) = get_manager() else {
        last_emitted_key.clear();
        return (MediaInfo::default(), false);
    };
    let Some(session) = get_active_session(&mgr) else {
        clear_thumb_cache();
        last_emitted_key.clear();
        return (MediaInfo::default(), false);
    };

    let playing = session
        .GetPlaybackInfo()
        .ok()
        .and_then(|info| info.PlaybackStatus().ok())
        .map(|s| s == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing)
        .unwrap_or(false);

    let (title, artist, thumb_ref) = session
        .TryGetMediaPropertiesAsync()
        .ok()
        .and_then(|op| await_async_timeout(&op, Duration::from_millis(1200)))
        .map(|props| {
            (
                props.Title().map(|s| s.to_string_lossy()).unwrap_or_default(),
                props
                    .Artist()
                    .map(|s| s.to_string_lossy())
                    .unwrap_or_default(),
                props.Thumbnail().ok(),
            )
        })
        .unwrap_or_default();

    let app = session
        .SourceAppUserModelId()
        .map(|s| clean_app_id(&s.to_string_lossy()))
        .unwrap_or_else(|_| "Media".into());

    let (position_ms, duration_ms) = session
        .GetTimelineProperties()
        .ok()
        .map(|tl| {
            let pos = tl.Position().map(ticks_to_ms).unwrap_or(0);
            let end = tl.EndTime().map(ticks_to_ms).unwrap_or(0);
            (pos.min(end.max(pos)), end)
        })
        .unwrap_or((0, 0));

    let active = !title.trim().is_empty() || playing;
    if !active {
        clear_thumb_cache();
        last_emitted_key.clear();
        return (
            MediaInfo {
                active: false,
                playing: false,
                title,
                artist,
                app,
                position_ms,
                duration_ms,
                thumbnail: None,
            },
            false,
        );
    }

    let key = format!("{app}|{title}|{artist}");
    let need_load = {
        let cache = THUMB_CACHE.lock().unwrap();
        cache.key != key
    };
    if need_load {
        // Decode outside the mutex so we don't block other callers during WIC decoding.
        let decoded = thumb_ref.as_ref().and_then(read_thumbnail_data_url);
        let mut cache = THUMB_CACHE.lock().unwrap();
        cache.key = key.clone();
        cache.data_url = decoded;
    }

    let (thumbnail, thumb_changed) = if *last_emitted_key != key {
        let cache = THUMB_CACHE.lock().unwrap();
        *last_emitted_key = key;
        (cache.data_url.clone(), true)
    } else {
        (None, false)
    };

    (
        MediaInfo {
            active,
            playing,
            title,
            artist,
            app,
            position_ms,
            duration_ms,
            thumbnail,
        },
        thumb_changed,
    )
}

pub fn media_action(action: &str, seek_ms: Option<u64>) -> MediaInfo {
    if let Some(mgr) = get_manager() {
        if let Some(session) = get_active_session(&mgr) {
            let timeout = Duration::from_millis(1200);
            match action {
                "toggle" => {
                    if let Ok(op) = session.TryTogglePlayPauseAsync() {
                        let _ = await_async_timeout(&op, timeout);
                    }
                }
                "play" => {
                    if let Ok(op) = session.TryPlayAsync() {
                        let _ = await_async_timeout(&op, timeout);
                    }
                }
                "pause" => {
                    if let Ok(op) = session.TryPauseAsync() {
                        let _ = await_async_timeout(&op, timeout);
                    }
                }
                "next" => {
                    if let Ok(op) = session.TrySkipNextAsync() {
                        let _ = await_async_timeout(&op, timeout);
                    }
                }
                "prev" => {
                    if let Ok(op) = session.TrySkipPreviousAsync() {
                        let _ = await_async_timeout(&op, timeout);
                    }
                }
                "seek" => {
                    if let Some(ms) = seek_ms {
                        let ticks = (ms as i64).saturating_mul(10_000);
                        if let Ok(op) = session.TryChangePlaybackPositionAsync(ticks) {
                            let _ = await_async_timeout(&op, timeout);
                        }
                    }
                }
                _ => {}
            }
        }
    }
    std::thread::sleep(Duration::from_millis(80));
    get_media_info()
}

// ---------------------------------------------------------------------------
// Real-time WASAPI Loopback 4-band audio meter (active only when visible + playing)
// ---------------------------------------------------------------------------

use windows::core::GUID;
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{
    eConsole, eRender, IAudioCaptureClient, IAudioClient, IMMDevice, IMMDeviceEnumerator,
    MMDeviceEnumerator, AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED,
    AUDCLNT_STREAMFLAGS_LOOPBACK, WAVEFORMATEX, WAVEFORMATEXTENSIBLE, WAVE_FORMAT_PCM,
};
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_ALL};

const WAVE_FORMAT_IEEE_FLOAT_TAG: u16 = 3;
const WAVE_FORMAT_EXTENSIBLE_TAG: u16 = 0xFFFE;
const KSDATAFORMAT_SUBTYPE_PCM: GUID =
    GUID::from_u128(0x00000001_0000_0010_8000_00aa00389b71);
const KSDATAFORMAT_SUBTYPE_IEEE_FLOAT: GUID =
    GUID::from_u128(0x00000003_0000_0010_8000_00aa00389b71);

#[derive(Clone, Copy)]
enum SampleKind {
    F32,
    I16,
    I32,
}

#[derive(Clone, Copy)]
struct MixFormat {
    sample_rate: f32,
    channels: usize,
    block_align: usize,
    kind: SampleKind,
}

struct AudioLoopback {
    device_id: String,
    client: IAudioClient,
    capture: IAudioCaptureClient,
    endpoint_vol: Option<IAudioEndpointVolume>,
    format: MixFormat,
    a_low: f32,
    a_mid: f32,
    a_hi: f32,
    lp1: f32,
    lp2: f32,
    lp3: f32,
    smoothed: [f32; 4],
    tick: u32,
}

impl Drop for AudioLoopback {
    fn drop(&mut self) {
        unsafe {
            let _ = self.client.Stop();
        }
    }
}

fn read_device_id(device: &IMMDevice) -> Option<String> {
    unsafe {
        let pwstr = device.GetId().ok()?;
        let id = pwstr.to_string().ok();
        CoTaskMemFree(Some(pwstr.0 as *const _));
        id
    }
}

fn default_render_device() -> Option<(IMMDevice, String)> {
    unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let device = enumerator.GetDefaultAudioEndpoint(eRender, eConsole).ok()?;
        let id = read_device_id(&device).unwrap_or_default();
        Some((device, id))
    }
}

fn parse_mix_format(ptr: *const WAVEFORMATEX) -> Option<MixFormat> {
    if ptr.is_null() {
        return None;
    }
    let fmt = unsafe { std::ptr::read_unaligned(ptr) };
    let channels = fmt.nChannels as usize;
    let sample_rate = fmt.nSamplesPerSec as f32;
    let block_align = fmt.nBlockAlign as usize;
    let bits = fmt.wBitsPerSample;
    if channels == 0 || sample_rate <= 0.0 || block_align == 0 {
        return None;
    }

    let kind = if fmt.wFormatTag == WAVE_FORMAT_IEEE_FLOAT_TAG && bits == 32 {
        SampleKind::F32
    } else if fmt.wFormatTag == WAVE_FORMAT_PCM as u16 && bits == 16 {
        SampleKind::I16
    } else if fmt.wFormatTag == WAVE_FORMAT_PCM as u16 && bits == 32 {
        SampleKind::I32
    } else if fmt.wFormatTag == WAVE_FORMAT_EXTENSIBLE_TAG && fmt.cbSize >= 22 {
        let ext = unsafe { std::ptr::read_unaligned(ptr as *const WAVEFORMATEXTENSIBLE) };
        let sub_format = unsafe { std::ptr::read_unaligned(std::ptr::addr_of!(ext.SubFormat)) };
        if sub_format == KSDATAFORMAT_SUBTYPE_IEEE_FLOAT && bits == 32 {
            SampleKind::F32
        } else if sub_format == KSDATAFORMAT_SUBTYPE_PCM && bits == 16 {
            SampleKind::I16
        } else if sub_format == KSDATAFORMAT_SUBTYPE_PCM && bits == 32 {
            SampleKind::I32
        } else {
            return None;
        }
    } else {
        return None;
    };

    Some(MixFormat {
        sample_rate,
        channels,
        block_align,
        kind,
    })
}

fn open_loopback() -> Option<AudioLoopback> {
    let (device, device_id) = default_render_device()?;
    unsafe {
        let endpoint_vol = device
            .Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None)
            .ok();
        let client: IAudioClient = device.Activate(CLSCTX_ALL, None).ok()?;
        let fmt_ptr = client.GetMixFormat().ok()?;
        let parsed = parse_mix_format(fmt_ptr);
        let Some(format) = parsed else {
            CoTaskMemFree(Some(fmt_ptr as *const _));
            return None;
        };

        // 100 ms shared loopback buffer (100ns units)
        let init_res = client.Initialize(
            AUDCLNT_SHAREMODE_SHARED,
            AUDCLNT_STREAMFLAGS_LOOPBACK,
            1_000_000,
            0,
            fmt_ptr,
            None,
        );
        CoTaskMemFree(Some(fmt_ptr as *const _));
        init_res.ok()?;

        let capture: IAudioCaptureClient = client.GetService().ok()?;
        client.Start().ok()?;

        let two_pi_over_fs = (std::f32::consts::TAU) / format.sample_rate;
        let a_low = (1.0 - (-two_pi_over_fs * 220.0).exp()).clamp(0.0, 1.0);
        let a_mid = (1.0 - (-two_pi_over_fs * 900.0).exp()).clamp(0.0, 1.0);
        let a_hi = (1.0 - (-two_pi_over_fs * 3200.0).exp()).clamp(0.0, 1.0);

        Some(AudioLoopback {
            device_id,
            client,
            capture,
            endpoint_vol,
            format,
            a_low,
            a_mid,
            a_hi,
            lp1: 0.0,
            lp2: 0.0,
            lp3: 0.0,
            smoothed: [0.0; 4],
            tick: 0,
        })
    }
}

impl AudioLoopback {
    fn sample(&mut self) -> Result<[f32; 4], ()> {
        self.tick = self.tick.wrapping_add(1);
        if self.tick % 60 == 0 {
            if let Some((_, curr_id)) = default_render_device() {
                if curr_id != self.device_id {
                    return Err(());
                }
            }
        }

        let mut sum_sq = [0.0_f64; 4];
        let mut total_frames: u64 = 0;

        loop {
            let next_frames = unsafe { self.capture.GetNextPacketSize().map_err(|_| ())? };
            if next_frames == 0 {
                break;
            }
            let mut data_ptr: *mut u8 = std::ptr::null_mut();
            let mut frames: u32 = 0;
            let mut flags: u32 = 0;
            unsafe {
                self.capture
                    .GetBuffer(&mut data_ptr, &mut frames, &mut flags, None, None)
                    .map_err(|_| ())?;
            }

            let silent = (flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32) != 0 || data_ptr.is_null();
            if !silent && frames > 0 {
                let bytes_len = (frames as usize) * self.format.block_align;
                let data = unsafe { std::slice::from_raw_parts(data_ptr, bytes_len) };
                let ch = self.format.channels;
                let inv_ch = 1.0_f32 / ch as f32;
                let step = self.format.block_align;

                for f in 0..(frames as usize) {
                    let frame_bytes = &data[f * step..(f + 1) * step];
                    let mut mono = 0.0_f32;
                    match self.format.kind {
                        SampleKind::F32 => {
                            for c in 0..ch {
                                let off = c * 4;
                                if off + 4 <= frame_bytes.len() {
                                    let s = f32::from_le_bytes([
                                        frame_bytes[off],
                                        frame_bytes[off + 1],
                                        frame_bytes[off + 2],
                                        frame_bytes[off + 3],
                                    ]);
                                    if s.is_finite() {
                                        mono += s;
                                    }
                                }
                            }
                        }
                        SampleKind::I16 => {
                            for c in 0..ch {
                                let off = c * 2;
                                if off + 2 <= frame_bytes.len() {
                                    let s = i16::from_le_bytes([
                                        frame_bytes[off],
                                        frame_bytes[off + 1],
                                    ]);
                                    mono += s as f32 / 32768.0;
                                }
                            }
                        }
                        SampleKind::I32 => {
                            for c in 0..ch {
                                let off = c * 4;
                                if off + 4 <= frame_bytes.len() {
                                    let s = i32::from_le_bytes([
                                        frame_bytes[off],
                                        frame_bytes[off + 1],
                                        frame_bytes[off + 2],
                                        frame_bytes[off + 3],
                                    ]);
                                    mono += s as f32 / 2_147_483_648.0;
                                }
                            }
                        }
                    }

                    let x = (mono * inv_ch).clamp(-1.0, 1.0);
                    // 4-band RC crossover filter bank: <220Hz, 220-900Hz, 900-3200Hz, >3200Hz
                    self.lp1 += self.a_low * (x - self.lp1);
                    self.lp2 += self.a_mid * (x - self.lp2);
                    self.lp3 += self.a_hi * (x - self.lp3);
                    let b0 = self.lp1 as f64;
                    let b1 = (self.lp2 - self.lp1) as f64;
                    let b2 = (self.lp3 - self.lp2) as f64;
                    let b3 = (x - self.lp3) as f64;
                    sum_sq[0] += b0 * b0;
                    sum_sq[1] += b1 * b1;
                    sum_sq[2] += b2 * b2;
                    sum_sq[3] += b3 * b3;
                }
                total_frames += frames as u64;
            } else if silent && frames > 0 {
                // Keep filters settling smoothly during silent frames
                total_frames += frames as u64;
            }

            unsafe {
                let _ = self.capture.ReleaseBuffer(frames);
            }
        }

        // Apply Windows endpoint mute & gentle master volume scaling
        let vol_scale = match &self.endpoint_vol {
            Some(ep) => unsafe {
                let muted = ep.GetMute().map(|b| b.as_bool()).unwrap_or(false);
                if muted {
                    0.0
                } else {
                    ep.GetMasterVolumeLevelScalar()
                        .map(|v| v.clamp(0.0, 1.0).powf(0.45))
                        .unwrap_or(1.0)
                }
            },
            None => 1.0,
        };

        // Per-band tilt compensation calibrated for real-world -14 LUFS loudness
        let gains = [3.2_f32, 4.5_f32, 6.0_f32, 8.5_f32];
        for i in 0..4 {
            let target = if total_frames == 0 || vol_scale == 0.0 {
                if total_frames == 0 {
                    // No new packet arrived yet this tick: gently decay previous level
                    self.smoothed[i] * 0.80
                } else {
                    0.0
                }
            } else {
                let rms = (sum_sq[i] / total_frames as f64).sqrt() as f32;
                if rms < 0.0025 {
                    0.0
                } else {
                    ((rms * gains[i]).min(1.0).powf(0.62) * vol_scale).clamp(0.0, 1.0)
                }
            };

            let alpha = if target > self.smoothed[i] { 0.68 } else { 0.26 };
            let next = self.smoothed[i] + (target - self.smoothed[i]) * alpha;
            self.smoothed[i] = if next < 0.01 { 0.0 } else { next };
        }

        Ok(self.smoothed)
    }
}

thread_local! {
    static AUDIO_LOOPBACK: std::cell::RefCell<Option<AudioLoopback>> =
        const { std::cell::RefCell::new(None) };
    static AUDIO_COM_INIT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub fn sample_audio_levels() -> Option<[f32; 4]> {
    AUDIO_COM_INIT.with(|init| {
        if !init.get() {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            }
            init.set(true);
        }
    });
    AUDIO_LOOPBACK.with(|cell| {
        let mut guard = cell.borrow_mut();
        if guard.is_none() {
            *guard = open_loopback();
        }
        let meter = guard.as_mut()?;
        match meter.sample() {
            Ok(levels) => Some(levels),
            Err(()) => {
                // Output device invalidated or switched — close and reopen on next tick
                *guard = None;
                Some([0.0; 4])
            }
        }
    })
}

pub fn stop_audio_meter() {
    AUDIO_LOOPBACK.with(|cell| {
        *cell.borrow_mut() = None;
    });
}
