//! Voice input for the launcher.
//!
//! Two engines:
//!  * Groq Whisper (preferred): records the microphone with WinMM, encodes a
//!    WAV in memory, and transcribes it with Groq's
//!    `whisper-large-v3-turbo` speech-to-text API using the saved Groq key.
//!  * Windows built-in speech recognizer (WinRT `Windows.Media.SpeechRecognition`)
//!    as the fallback when no Groq key is configured.
//!
//! Both engines report results through `voice://result`, `voice://error` and
//! `voice://state` events and respect microphone privacy settings.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};
use windows::core::{PSTR, HSTRING};
use windows::Foundation::TypedEventHandler;
use windows::Media::SpeechRecognition::{
    SpeechContinuousRecognitionCompletedEventArgs, SpeechContinuousRecognitionResultGeneratedEventArgs,
    SpeechContinuousRecognitionSession, SpeechRecognitionResultStatus, SpeechRecognitionScenario,
    SpeechRecognitionTopicConstraint, SpeechRecognizer,
};
use windows::Win32::Media::Audio::{
    waveInAddBuffer, waveInClose, waveInOpen, waveInPrepareHeader, waveInReset, waveInStart, waveInStop,
    waveInUnprepareHeader, HWAVEIN, WAVEHDR, WAVE_FORMAT_PCM, WAVE_MAPPER, CALLBACK_NULL, WAVEFORMATEX,
};

pub const VOICE_RESULT_EVENT: &str = "voice://result";
pub const VOICE_ERROR_EVENT: &str = "voice://error";
pub const VOICE_STATE_EVENT: &str = "voice://state";

/// Groq's fast Whisper model, verified against GET /openai/v1/models.
pub const GROQ_STT_MODEL: &str = "whisper-large-v3-turbo";
const GROQ_TRANSCRIBE_URL: &str = "https://api.groq.com/openai/v1/audio/transcriptions";

const SAMPLE_RATE: u32 = 16_000;
const CHANNELS: u16 = 1;
const BITS_PER_SAMPLE: u16 = 16;
const BUFFER_COUNT: usize = 8;
const BUFFER_MS: u32 = 100;
const MAX_RECORDING_MS: u64 = 15_000;
const NO_SPEECH_TIMEOUT_MS: u64 = 10_000;
const SILENCE_TO_STOP_MS: u64 = 1_050;

#[derive(Debug, Clone, Serialize)]
pub struct VoiceResult {
    pub text: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct VoiceError {
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct VoiceState {
    pub state: &'static str,
}

/// Active voice session. Windows keeps the WinRT recognizer alive for the
/// continuous session; Groq keeps the stop flag for the recorder thread.
pub enum VoiceSession {
    Windows {
        recognizer: SpeechRecognizer,
        session: SpeechContinuousRecognitionSession,
    },
    Groq {
        id: u64,
        stop: Arc<AtomicBool>,
        finished: Arc<AtomicBool>,
    },
}

impl VoiceSession {
    /// True while this session is still listening or recording. A finished
    /// Groq recording (auto-stopped after speech) is no longer active.
    pub fn is_active(&self) -> bool {
        match self {
            VoiceSession::Windows { .. } => true,
            VoiceSession::Groq { finished, .. } => !finished.load(Ordering::SeqCst),
        }
    }
}

static NEXT_GROQ_SESSION: AtomicU64 = AtomicU64::new(1);
/// Id of the most recently started Groq recording; 0 when Windows speech is in
/// use. Events from an older Groq task are dropped after a new recording starts.
static CURRENT_VOICE_SESSION: AtomicU64 = AtomicU64::new(0);

fn is_current(id: u64) -> bool {
    CURRENT_VOICE_SESSION.load(Ordering::SeqCst) == id
}

/* -------------------------------------------------------------------------- */
/* Groq Whisper engine                                                        */
/* -------------------------------------------------------------------------- */

fn build_wav(pcm: &[u8]) -> Vec<u8> {
    let data_len = pcm.len() as u32;
    let byte_rate = SAMPLE_RATE * CHANNELS as u32 * (BITS_PER_SAMPLE as u32 / 8);
    let block_align = CHANNELS * BITS_PER_SAMPLE / 8;
    let mut out = Vec::with_capacity(44 + pcm.len());
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&CHANNELS.to_le_bytes());
    out.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
    out.extend_from_slice(&byte_rate.to_le_bytes());
    out.extend_from_slice(&block_align.to_le_bytes());
    out.extend_from_slice(&BITS_PER_SAMPLE.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    out.extend_from_slice(pcm);
    out
}

pub fn wav_is_valid(wav: &[u8]) -> bool {
    wav.len() > 44 && &wav[0..4] == b"RIFF" && &wav[8..12] == b"WAVE"
}

/// Root-mean-square loudness of 16-bit little-endian PCM samples.
fn rms_level(bytes: &[u8]) -> f32 {
    if bytes.len() < 2 {
        return 0.0;
    }
    let mut sum = 0.0f64;
    let mut count = 0u64;
    for sample in bytes.chunks_exact(2) {
        let value = i16::from_le_bytes([sample[0], sample[1]]) as f64;
        sum += value * value;
        count += 1;
    }
    if count == 0 {
        0.0
    } else {
        (sum / count as f64).sqrt() as f32
    }
}

fn clear_session_if_current(app: &AppHandle, id: u64) {
    if let Some(state) = app.try_state::<crate::AppState>() {
        let mut slot = state.voice.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let matches_session = matches!(slot.as_ref(), Some(VoiceSession::Groq { id: current, .. }) if *current == id);
        if matches_session {
            slot.take();
        }
    }
}

/// Runs on its own thread: captures PCM until the user stops it, speech ends,
/// or the timeout expires, then hands the WAV bytes to the async transcriber.
fn record_wav(
    stop: Arc<AtomicBool>,
    finished: Arc<AtomicBool>,
    ready: mpsc::SyncSender<Result<(), String>>,
    done: tokio::sync::oneshot::Sender<Result<Vec<u8>, String>>,
) {
    let bytes_per_second = SAMPLE_RATE * CHANNELS as u32 * (BITS_PER_SAMPLE as u32 / 8);
    let bytes_per_buffer = (bytes_per_second * BUFFER_MS / 1000) as usize;

    let format = WAVEFORMATEX {
        wFormatTag: WAVE_FORMAT_PCM as u16,
        nChannels: CHANNELS,
        nSamplesPerSec: SAMPLE_RATE,
        nAvgBytesPerSec: bytes_per_second,
        nBlockAlign: CHANNELS * BITS_PER_SAMPLE / 8,
        wBitsPerSample: BITS_PER_SAMPLE,
        cbSize: 0,
    };

    let mut handle = HWAVEIN::default();
    let opened = unsafe { waveInOpen(Some(&mut handle as *mut HWAVEIN), WAVE_MAPPER, &format, 0, 0, CALLBACK_NULL) };
    if opened != 0 {
        let message = if opened == 2 || opened == 4 {
            // MMSYSERR_BADDEVICEID / MMSYSERR_ALLOCATED (microphone busy or blocked)
            "The microphone could not be opened. Close any app using it, check Windows microphone privacy settings, or type your command.".to_string()
        } else {
            format!(
                "No usable microphone was found (audio error {opened}). Connect a microphone and check Windows Settings > Privacy & security > Microphone, or type your command."
            )
        };
        let _ = ready.send(Err(message.clone()));
        let _ = done.send(Err(message));
        finished.store(true, Ordering::SeqCst);
        return;
    }

    let buffers: Vec<Box<[u8]>> = (0..BUFFER_COUNT).map(|_| vec![0u8; bytes_per_buffer].into_boxed_slice()).collect();
    let mut headers: Vec<WAVEHDR> = (0..BUFFER_COUNT)
        .map(|index| WAVEHDR {
            lpData: PSTR(buffers[index].as_ptr() as *mut u8),
            dwBufferLength: bytes_per_buffer as u32,
            dwBytesRecorded: 0,
            dwUser: 0,
            dwFlags: 0,
            dwLoops: 0,
            lpNext: std::ptr::null_mut(),
            reserved: 0,
        })
        .collect();

    let header_size = std::mem::size_of::<WAVEHDR>() as u32;
    let mut setup_error: Option<String> = None;
    for index in 0..BUFFER_COUNT {
        let prepared = unsafe { waveInPrepareHeader(handle, &mut headers[index], header_size) };
        if prepared != 0 {
            setup_error = Some(format!("The microphone buffers could not be prepared (audio error {prepared})."));
            break;
        }
        let added = unsafe { waveInAddBuffer(handle, &mut headers[index], header_size) };
        if added != 0 {
            setup_error = Some(format!("The microphone is not accepting audio (audio error {added}). Try again or type your command."));
            break;
        }
    }
    if setup_error.is_none() {
        let started = unsafe { waveInStart(handle) };
        if started != 0 {
            setup_error = Some(format!("The microphone could not start recording (audio error {started}). Try again or type your command."));
        }
    }
    if let Some(message) = setup_error {
        unsafe {
            let _ = waveInReset(handle);
            for index in 0..BUFFER_COUNT {
                let _ = waveInUnprepareHeader(handle, &mut headers[index], header_size);
            }
            let _ = waveInClose(handle);
        }
        let _ = ready.send(Err(message.clone()));
        let _ = done.send(Err(message));
        finished.store(true, Ordering::SeqCst);
        return;
    }

    let _ = ready.send(Ok(()));

    const WHDR_DONE: u32 = 0x0000_0001;
    let mut pcm: Vec<u8> = Vec::with_capacity((bytes_per_second * 4) as usize);
    let mut noise_floor: Option<f32> = None;
    let mut noise_sum = 0f32;
    let mut noise_chunks = 0u32;
    let mut speech_seen = false;
    let mut quiet_ms: u64 = 0;
    let clock = Instant::now();
    let mut manual_stop = false;

    loop {
        let mut got_buffer = false;
        for index in 0..BUFFER_COUNT {
            if headers[index].dwFlags & WHDR_DONE == 0 {
                continue;
            }
            got_buffer = true;
            let recorded = (headers[index].dwBytesRecorded as usize).min(bytes_per_buffer);
            if recorded > 0 {
                pcm.extend_from_slice(&buffers[index][..recorded]);
                let level = rms_level(&buffers[index][..recorded]);
                let floor = match noise_floor {
                    None => {
                        noise_sum += level;
                        noise_chunks += 1;
                        if noise_chunks >= 3 {
                            let measured = (noise_sum / noise_chunks as f32).clamp(10.0, 60.0);
                            noise_floor = Some(measured);
                            measured
                        } else {
                            25.0
                        }
                    }
                    Some(existing) => existing,
                };
                let speech_threshold = (floor * 2.2).max(90.0);
                let silence_threshold = (floor * 1.5).max(55.0);
                if level > speech_threshold {
                    speech_seen = true;
                    quiet_ms = 0;
                } else if speech_seen {
                    if level < silence_threshold {
                        quiet_ms += BUFFER_MS as u64;
                    } else {
                        quiet_ms = 0;
                    }
                } else if noise_floor.is_some() {
                    // Gently follow the room noise while nobody is speaking.
                    noise_floor = Some((floor * 0.95 + level * 0.05).clamp(10.0, 60.0));
                }
            }
            headers[index].dwBytesRecorded = 0;
            headers[index].dwFlags = 0;
            unsafe {
                let _ = waveInAddBuffer(handle, &mut headers[index], header_size);
            }
        }

        if stop.load(Ordering::SeqCst) {
            manual_stop = true;
            break;
        }
        let elapsed = clock.elapsed().as_millis() as u64;
        if speech_seen && quiet_ms >= SILENCE_TO_STOP_MS {
            break;
        }
        if elapsed >= MAX_RECORDING_MS {
            break;
        }
        if elapsed >= NO_SPEECH_TIMEOUT_MS && !speech_seen {
            break;
        }
        if !got_buffer {
            thread::sleep(Duration::from_millis(12));
        }
    }

    unsafe {
        let _ = waveInStop(handle);
        let _ = waveInReset(handle);
        for index in 0..BUFFER_COUNT {
            let _ = waveInUnprepareHeader(handle, &mut headers[index], header_size);
        }
        let _ = waveInClose(handle);
    }

    let no_speech = "No speech was detected. Check that the right microphone is selected and try again, or type your command.";
    let outcome = if pcm.len() < 3200 {
        Err(no_speech.to_string())
    } else if !speech_seen && !manual_stop {
        Err(no_speech.to_string())
    } else {
        Ok(build_wav(&pcm))
    };
    // Mark finished before waking the async task so a new recording can start
    // immediately after an auto-stop.
    finished.store(true, Ordering::SeqCst);
    let _ = done.send(outcome);
}

/// Starts recording for Groq transcription. Returns once the microphone is
/// open; the recording then runs until speech ends, the user stops it, or the
/// maximum duration is reached.
pub fn start_groq(app: &AppHandle, api_key: String) -> Result<VoiceSession, String> {
    let id = NEXT_GROQ_SESSION.fetch_add(1, Ordering::SeqCst);
    CURRENT_VOICE_SESSION.store(id, Ordering::SeqCst);

    let stop = Arc::new(AtomicBool::new(false));
    let finished = Arc::new(AtomicBool::new(false));
    let (ready_tx, ready_rx) = mpsc::sync_channel::<Result<(), String>>(1);
    let (done_tx, done_rx) = tokio::sync::oneshot::channel::<Result<Vec<u8>, String>>();

    let stop_thread = Arc::clone(&stop);
    let finished_thread = Arc::clone(&finished);
    thread::Builder::new()
        .name("aero-voice-recorder".to_string())
        .spawn(move || record_wav(stop_thread, finished_thread, ready_tx, done_tx))
        .map_err(|_| "Could not start the microphone recorder. Try again or type your command.".to_string())?;

    match ready_rx.recv_timeout(Duration::from_secs(4)) {
        Ok(Ok(())) => {}
        Ok(Err(message)) => return Err(message),
        Err(_) => return Err("The microphone did not start in time. Check Windows microphone privacy settings or type your command.".to_string()),
    }

    let app_for_task = app.clone();
    tauri::async_runtime::spawn(async move {
        let outcome = match done_rx.await {
            Ok(result) => result,
            Err(_) => Err("Voice recording stopped unexpectedly. Try again or type your command.".to_string()),
        };
        clear_session_if_current(&app_for_task, id);
        // A newer recording has replaced this one: its events win.
        if !is_current(id) {
            return;
        }
        let _ = app_for_task.emit(VOICE_STATE_EVENT, VoiceState { state: "stopped" });

        let wav = match outcome {
            Ok(wav) => wav,
            Err(message) => {
                let _ = app_for_task.emit(VOICE_ERROR_EVENT, VoiceError { message });
                return;
            }
        };
        let _ = app_for_task.emit(VOICE_STATE_EVENT, VoiceState { state: "transcribing" });
        let result = transcribe_groq(&api_key, wav).await;
        if !is_current(id) {
            return;
        }
        match result {
            Ok(text) => {
                let _ = app_for_task.emit(VOICE_RESULT_EVENT, VoiceResult { text });
            }
            Err(message) => {
                let _ = app_for_task.emit(VOICE_ERROR_EVENT, VoiceError { message });
            }
        }
        let _ = app_for_task.emit(VOICE_STATE_EVENT, VoiceState { state: "stopped" });
    });

    Ok(VoiceSession::Groq { id, stop, finished })
}

#[derive(Deserialize)]
struct GroqTranscript {
    text: String,
}

fn groq_error_message(status: u16, body: &str) -> String {
    match status {
        401 | 403 => "Groq rejected the voice API key. Update the Groq key in AERO Settings or type your command.".to_string(),
        413 => "That recording was too long for Groq transcription. Try a shorter command or type it.".to_string(),
        429 => "Groq's voice transcription limit was reached. Wait a moment and try again, or type your command.".to_string(),
        500..=599 => "Groq's speech service is temporarily unavailable. Try again in a moment or type your command.".to_string(),
        _ => {
            let detail = serde_json::from_str::<serde_json::Value>(body)
                .ok()
                .and_then(|value| {
                    value
                        .get("error")
                        .and_then(|error| error.get("message"))
                        .and_then(|message| message.as_str())
                        .map(|message| message.to_string())
                })
                .map(|message| {
                    let collapsed = message.split_whitespace().collect::<Vec<_>>().join(" ");
                    collapsed.chars().take(160).collect::<String>()
                })
                .filter(|message| !message.is_empty());
            match detail {
                Some(detail) => format!("Groq voice transcription failed (HTTP {status}): {detail} Or type your command."),
                None => format!("Groq voice transcription failed (HTTP {status}). Try again or type your command."),
            }
        }
    }
}

async fn transcribe_groq(api_key: &str, wav: Vec<u8>) -> Result<String, String> {
    if !wav_is_valid(&wav) {
        return Err("The recording could not be prepared for transcription. Try again or type your command.".to_string());
    }
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(45))
        .connect_timeout(Duration::from_secs(10))
        .user_agent(format!("AERO/{} (Windows)", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|_| "AERO could not prepare the speech connection. Try again or type your command.".to_string())?;

    let part = reqwest::multipart::Part::bytes(wav)
        .file_name("aero-voice.wav")
        .mime_str("audio/wav")
        .map_err(|_| "The recording could not be prepared for transcription.".to_string())?;
    let form = reqwest::multipart::Form::new()
        .part("file", part)
        .text("model", GROQ_STT_MODEL)
        .text("language", "en")
        .text("response_format", "json");

    let response = client
        .post(GROQ_TRANSCRIBE_URL)
        .bearer_auth(api_key)
        .multipart(form)
        .send()
        .await
        .map_err(|error| {
            if error.is_timeout() {
                "Groq voice transcription timed out. Check your connection, try again, or type your command.".to_string()
            } else {
                "Could not reach Groq for voice transcription. Check your internet connection, try again, or type your command.".to_string()
            }
        })?;

    let status = response.status().as_u16();
    let body = response.text().await.unwrap_or_default();
    if !(200..300).contains(&status) {
        return Err(groq_error_message(status, &body));
    }
    let parsed: GroqTranscript = serde_json::from_str(&body)
        .map_err(|_| "Groq returned a transcription AERO could not read. Try again or type your command.".to_string())?;
    let text = parsed.text.trim().to_string();
    if text.is_empty() {
        return Err("No speech was detected. Check that the right microphone is selected and try again, or type your command.".to_string());
    }
    Ok(text)
}

/* -------------------------------------------------------------------------- */
/* Windows built-in speech recognizer (fallback)                              */
/* -------------------------------------------------------------------------- */

fn status_message(status: SpeechRecognitionResultStatus) -> String {
    if status == SpeechRecognitionResultStatus::MicrophoneUnavailable {
        "No microphone is available. Connect a microphone and check Windows microphone privacy settings, or type your command.".to_string()
    } else if status == SpeechRecognitionResultStatus::TopicLanguageNotSupported
        || status == SpeechRecognitionResultStatus::GrammarLanguageMismatch
    {
        "Windows speech recognition does not have a language pack for your speech language. Add one in Settings > Time & Language > Speech, or type your command.".to_string()
    } else if status == SpeechRecognitionResultStatus::NetworkFailure {
        "Windows online speech recognition is unavailable right now. Check your connection or type your command.".to_string()
    } else if status == SpeechRecognitionResultStatus::AudioQualityFailure {
        "The microphone audio was not clear enough to recognise speech. Check your microphone and try again, or type your command.".to_string()
    } else if status == SpeechRecognitionResultStatus::GrammarCompilationFailure {
        "Windows speech recognition could not prepare dictation. Make sure a speech language pack is installed, or type your command.".to_string()
    } else {
        "Voice input stopped unexpectedly. Check your microphone and Windows speech privacy settings, or type your command.".to_string()
    }
}

fn start_error(error: &windows::core::Error) -> String {
    // E_ACCESSDENIED: microphone access disabled in Windows privacy settings.
    if error.code().0 as u32 == 0x8007_0005 {
        "Microphone access is blocked. Turn on microphone access for desktop apps in Windows Settings > Privacy & security > Microphone, or type your command.".to_string()
    } else if error.code().0 as u32 == 0x8004_5509 {
        "Windows speech privacy has not been accepted. Turn on Online speech recognition in Windows Settings > Privacy & security > Speech, or type your command.".to_string()
    } else {
        format!(
            "Windows speech recognition could not start. Turn on Online speech recognition in Windows Settings > Privacy & security > Speech, check your microphone, or add a Groq key in AERO Settings for cloud transcription. ({})",
            error.code().0 as u32
        )
    }
}

fn start_windows(app: &AppHandle) -> Result<VoiceSession, String> {
    CURRENT_VOICE_SESSION.store(0, Ordering::SeqCst);

    let recognizer = SpeechRecognizer::new().map_err(|error| {
        format!(
            "Windows speech recognition is not available on this PC. Add a Groq key in AERO Settings for cloud transcription, or type your command. ({})",
            error.code().0 as u32
        )
    })?;

    let constraint = SpeechRecognitionTopicConstraint::Create(
        SpeechRecognitionScenario::Dictation,
        &HSTRING::from("AERO desktop commands"),
    )
    .map_err(|error| start_error(&error))?;
    recognizer
        .Constraints()
        .map_err(|error| start_error(&error))?
        .Append(&constraint)
        .map_err(|error| start_error(&error))?;

    let compilation = recognizer
        .CompileConstraintsAsync()
        .map_err(|error| start_error(&error))?
        .get()
        .map_err(|error| start_error(&error))?;
    let compile_status = compilation.Status().map_err(|error| start_error(&error))?;
    if compile_status != SpeechRecognitionResultStatus::Success {
        return Err(status_message(compile_status));
    }

    let session = recognizer
        .ContinuousRecognitionSession()
        .map_err(|error| start_error(&error))?;

    let result_app = app.clone();
    let result_handler = TypedEventHandler::<
        SpeechContinuousRecognitionSession,
        SpeechContinuousRecognitionResultGeneratedEventArgs,
    >::new(move |_sender, args| {
        if let Some(args) = args {
            if let Ok(result) = args.Result() {
                if let Ok(text) = result.Text() {
                    let text = text.to_string();
                    let text = text.trim();
                    if !text.is_empty() {
                        let _ = result_app.emit(VOICE_RESULT_EVENT, VoiceResult { text: text.to_string() });
                    }
                }
            }
        }
        Ok(())
    });
    session
        .ResultGenerated(&result_handler)
        .map_err(|error| start_error(&error))?;

    let completed_app = app.clone();
    let completed_handler = TypedEventHandler::<
        SpeechContinuousRecognitionSession,
        SpeechContinuousRecognitionCompletedEventArgs,
    >::new(move |_sender, args| {
        let status = args.as_ref().and_then(|args| args.Status().ok());
        if let Some(status) = status {
            if status != SpeechRecognitionResultStatus::Success
                && status != SpeechRecognitionResultStatus::UserCanceled
                && status != SpeechRecognitionResultStatus::TimeoutExceeded
                && status != SpeechRecognitionResultStatus::PauseLimitExceeded
            {
                let _ = completed_app.emit(
                    VOICE_ERROR_EVENT,
                    VoiceError { message: status_message(status) },
                );
            }
        }
        let _ = completed_app.emit(VOICE_STATE_EVENT, VoiceState { state: "stopped" });
        Ok(())
    });
    session
        .Completed(&completed_handler)
        .map_err(|error| start_error(&error))?;

    session
        .StartAsync()
        .map_err(|error| start_error(&error))?
        .get()
        .map_err(|error| start_error(&error))?;

    Ok(VoiceSession::Windows { recognizer, session })
}

/// Starts the Windows recognizer on a blocking worker thread.
pub fn start(app: &AppHandle) -> Result<VoiceSession, String> {
    start_windows(app)
}

/// Stops the active session and releases the microphone. For Groq, the WAV is
/// finalized on the recorder thread and then transcribed asynchronously.
pub fn stop(session: VoiceSession) {
    match session {
        VoiceSession::Windows { recognizer, session } => {
            if session.StopAsync().and_then(|action| action.get()).is_err() {
                let _ = session.CancelAsync().and_then(|action| action.get());
            }
            let _ = recognizer.Close();
        }
        VoiceSession::Groq { stop, .. } => {
            stop.store(true, Ordering::SeqCst);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wav_header_is_valid_and_sized_for_groq() {
        let pcm = vec![0u8; 32_000]; // one second of 16 kHz mono 16-bit
        let wav = build_wav(&pcm);
        assert!(wav_is_valid(&wav));
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
        assert_eq!(u32::from_le_bytes([wav[24], wav[25], wav[26], wav[27]]), 16_000);
        assert_eq!(u16::from_le_bytes([wav[22], wav[23]]), 1);
        assert_eq!(u16::from_le_bytes([wav[34], wav[35]]), 16);
        assert_eq!(u32::from_le_bytes([wav[40], wav[41], wav[42], wav[43]]), 32_000);
        assert_eq!(wav.len(), 44 + 32_000);
        assert!(!wav_is_valid(&wav[..20]));
    }

    #[test]
    fn rms_distinguishes_silence_from_speech_level_audio() {
        assert_eq!(rms_level(&[]), 0.0);
        let silence = vec![0u8; 400];
        assert_eq!(rms_level(&silence), 0.0);
        let loud: Vec<u8> = (0..200).flat_map(|_| 1000i16.to_le_bytes()).collect();
        assert!((rms_level(&loud) - 1000.0).abs() < 0.5);
    }

    #[test]
    fn groq_errors_are_actionable() {
        assert!(groq_error_message(401, "").contains("rejected the voice API key"));
        assert!(groq_error_message(429, "").contains("limit"));
        assert!(groq_error_message(400, r#"{"error":{"message":"model is not supported"}}"#).contains("model is not supported"));
        assert!(groq_error_message(503, "").contains("temporarily unavailable"));
    }
}
