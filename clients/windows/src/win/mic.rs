//! The microphone (WASAPI). It is open from [`Mic::open`] until
//! [`Mic::finish`], or until the [`Mic`] is dropped. The sound goes into a
//! [`Recording`] in memory and nowhere else.
//!
//! Windows converts to PCM16, 24 kHz, mono itself. A thread of its own reads:
//! a driver that hangs never holds up the caller, who hears by [`Heard`].

use std::sync::Arc;
use std::sync::atomic::{AtomicU8, AtomicU32, Ordering};

use freefall_client_core::voice::{self, RATE, Recording};
use windows::Win32::Foundation::{CloseHandle, E_ACCESSDENIED, ERROR_NOT_FOUND, HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT};
use windows::Win32::Media::Audio::{
    AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_E_DEVICE_INVALIDATED, AUDCLNT_SHAREMODE_SHARED,
    AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM, AUDCLNT_STREAMFLAGS_EVENTCALLBACK, AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
    IAudioCaptureClient, IAudioClient, IMMDeviceEnumerator, MMDeviceEnumerator, WAVE_FORMAT_PCM, WAVEFORMATEX,
    eCapture, eConsole,
};
use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize};
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
use windows::core::HRESULT;

/// What the microphone says, from its own thread. After [`Heard::Open`] or
/// instead of it comes exactly one of the others, and then it is closed.
pub enum Heard {
    Open,
    /// It was asked to finish, or the recording is as long as it may be.
    Finished(Recording),
    /// It was dropped: what was said is gone.
    Dropped,
    /// A sentence for the user.
    Failed(String),
}

const RECORD: u8 = 0;
const FINISH: u8 = 1;
const DROP: u8 = 2;

const BLOCKED: &str = "Windows is blocking the microphone. Open Windows Settings, Privacy & security, \
     Microphone, and let desktop apps use it.";
const NONE: &str = "No microphone was found. Connect one, then try again.";
const GONE: &str = "The microphone was disconnected, so what you said was dropped.";

struct Shared {
    want: AtomicU8,
    /// The bits of an f32, 0 to 1.
    level: AtomicU32,
}

pub struct Mic(Arc<Shared>);

impl Mic {
    /// Open the default microphone. Only for a press by the user, and only
    /// while the screen says that Parachute listens.
    pub fn open(tell: impl Fn(Heard) + Send + 'static) -> Mic {
        let shared = Arc::new(Shared {
            want: AtomicU8::new(RECORD),
            level: AtomicU32::new(0),
        });
        let on = shared.clone();
        std::thread::spawn(move || {
            let end = record(&on, &tell);
            tell(match end {
                _ if on.want.load(Ordering::SeqCst) == DROP => Heard::Dropped,
                Ok(recording) => Heard::Finished(recording),
                Err(why) => Heard::Failed(why),
            });
        });
        Mic(shared)
    }

    /// Close it and hand over what was said.
    pub fn finish(&self) {
        let _ = self
            .0
            .want
            .compare_exchange(RECORD, FINISH, Ordering::SeqCst, Ordering::SeqCst);
    }

    /// How loud it is now, 0 to 1.
    pub fn level(&self) -> f32 {
        f32::from_bits(self.0.level.load(Ordering::Relaxed))
    }
}

/// Closed without keeping anything.
impl Drop for Mic {
    fn drop(&mut self) {
        self.0.want.store(DROP, Ordering::SeqCst);
    }
}

fn say(e: &windows::core::Error) -> String {
    match e.code() {
        E_ACCESSDENIED => BLOCKED.into(),
        c if c == HRESULT::from_win32(ERROR_NOT_FOUND.0) => NONE.into(),
        AUDCLNT_E_DEVICE_INVALIDATED => GONE.into(),
        _ => format!("The microphone does not work: {}", e.message().trim()),
    }
}

struct Apartment;

impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: made only after CoInitializeEx succeeded on this thread.
        unsafe { CoUninitialize() };
    }
}

struct Signal(HANDLE);

impl Drop for Signal {
    fn drop(&mut self) {
        // SAFETY: this struct's own handle.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// Stops the stream however the thread leaves, before its objects go.
struct Running<'a>(&'a IAudioClient);

impl Drop for Running<'_> {
    fn drop(&mut self) {
        // SAFETY: a live interface.
        let _ = unsafe { self.0.Stop() };
    }
}

fn record(on: &Shared, tell: &dyn Fn(Heard)) -> Result<Recording, String> {
    let format = WAVEFORMATEX {
        wFormatTag: WAVE_FORMAT_PCM as u16,
        nChannels: 1,
        nSamplesPerSec: RATE,
        nAvgBytesPerSec: RATE * 2,
        nBlockAlign: 2,
        wBitsPerSample: 16,
        cbSize: 0,
    };
    let flags = AUDCLNT_STREAMFLAGS_EVENTCALLBACK
        | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
        | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
    // SAFETY: COM on this thread, left by `Apartment` after every interface
    // below is gone; `format` and the event outlive the calls that take them.
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok().map_err(|e| say(&e))?;
        let _apartment = Apartment;
        let open = || -> windows::core::Result<(Signal, IAudioClient, IAudioCaptureClient)> {
            let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let device = devices.GetDefaultAudioEndpoint(eCapture, eConsole)?;
            let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
            // A fifth of a second of room, in units of 100 ns.
            client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 2_000_000, 0, &format, None)?;
            let signal = Signal(CreateEventW(None, false, false, None)?);
            client.SetEventHandle(signal.0)?;
            let packets = client.GetService()?;
            Ok((signal, client, packets))
        };
        let (signal, client, packets) = open().map_err(|e| say(&e))?;
        let mut recording = Recording::default();
        // Let go of while it was opening: it never starts.
        if on.want.load(Ordering::SeqCst) != RECORD {
            return Ok(recording);
        }
        client.Start().map_err(|e| say(&e))?;
        let running = Running(&client);
        tell(Heard::Open);
        loop {
            let more = on.want.load(Ordering::SeqCst) == RECORD;
            match WaitForSingleObject(signal.0, if more { 20 } else { 0 }) {
                WAIT_OBJECT_0 | WAIT_TIMEOUT => {}
                _ => return Err(say(&windows::core::Error::from_thread())),
            }
            let room = read(&packets, &mut recording, on).map_err(|e| say(&e))?;
            // Once more after the end: the last word may still be on its way.
            if !more || !room {
                break;
            }
        }
        drop(running);
        Ok(recording)
    }
}

/// Take every packet that is there. False: the recording is full.
fn read(packets: &IAudioCaptureClient, recording: &mut Recording, on: &Shared) -> windows::core::Result<bool> {
    // SAFETY: between GetBuffer and ReleaseBuffer the packet holds `frames`
    // samples of two bytes, as the format says.
    unsafe {
        while packets.GetNextPacketSize()? > 0 {
            let (mut data, mut frames, mut flags) = (std::ptr::null_mut(), 0u32, 0u32);
            packets.GetBuffer(&mut data, &mut frames, &mut flags, None, None)?;
            let silent = flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null();
            let (room, level) = if silent {
                (recording.push_silence(frames as usize), 0.0)
            } else {
                let pcm = std::slice::from_raw_parts(data, frames as usize * 2);
                (recording.push(pcm), voice::level(pcm))
            };
            packets.ReleaseBuffer(frames)?;
            on.level.store(level.to_bits(), Ordering::Relaxed);
            if !room {
                return Ok(false);
            }
        }
    }
    Ok(true)
}
