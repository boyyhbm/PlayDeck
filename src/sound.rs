//! Звуки интерфейса синтезом: короткие тона с огибающей генерируются
//! в WAV прямо в памяти, внешних ассетов нет. Воспроизведение:
//! Windows — PlaySoundW (winmm, SND_MEMORY), Linux — paplay/aplay
//! через stdin, если они есть. Нет устройства/плеера — тихий фолбэк,
//! сборка и работа не падают.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiSound {
    /// Перемещение фокуса.
    Move,
    /// Подтверждение.
    Confirm,
    /// Назад / отмена.
    Back,
    /// Запуск игры.
    Launch,
}

const SAMPLE_RATE: u32 = 22_050;

/// Ноты звука: (частота Гц, длительность с, задержка старта с).
fn notes(sound: UiSound) -> &'static [(f32, f32, f32)] {
    match sound {
        UiSound::Move => &[(740.0, 0.045, 0.0)],
        UiSound::Confirm => &[(660.0, 0.07, 0.0), (990.0, 0.09, 0.055)],
        UiSound::Back => &[(520.0, 0.07, 0.0), (360.0, 0.09, 0.055)],
        UiSound::Launch => &[
            (523.25, 0.12, 0.0),
            (659.25, 0.12, 0.09),
            (783.99, 0.16, 0.18),
            (1046.5, 0.22, 0.27),
        ],
    }
}

/// Синтез 16-битного моно PCM: синус + лёгкая вторая гармоника,
/// экспоненциальное затухание и мягкая атака без щелчков.
pub fn synth_pcm(sound: UiSound) -> Vec<i16> {
    let total = notes(sound)
        .iter()
        .map(|(_, dur, delay)| delay + dur)
        .fold(0.0f32, f32::max);
    let count = (total * SAMPLE_RATE as f32).ceil() as usize;
    let mut out = vec![0f32; count];
    for &(freq, dur, delay) in notes(sound) {
        let start = (delay * SAMPLE_RATE as f32) as usize;
        let len = (dur * SAMPLE_RATE as f32) as usize;
        for i in 0..len {
            let t = i as f32 / SAMPLE_RATE as f32;
            let attack = (t / 0.006).min(1.0);
            let envelope = attack * (-t * 14.0).exp();
            let phase = 2.0 * std::f32::consts::PI * freq * t;
            let sample = phase.sin() * 0.82 + (phase * 2.0).sin() * 0.18;
            if let Some(slot) = out.get_mut(start + i) {
                *slot += sample * envelope * 0.5;
            }
        }
    }
    out.iter()
        .map(|s| (s.clamp(-1.0, 1.0) * i16::MAX as f32) as i16)
        .collect()
}

/// Готовый WAV (RIFF, PCM16 mono) для воспроизведения из памяти/stdin.
pub fn synth_wav(sound: UiSound) -> Vec<u8> {
    let pcm = synth_pcm(sound);
    let data_len = (pcm.len() * 2) as u32;
    let mut wav = Vec::with_capacity(44 + data_len as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_len).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes()); // размер fmt-чанка
    wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
    wav.extend_from_slice(&1u16.to_le_bytes()); // моно
    wav.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
    wav.extend_from_slice(&(SAMPLE_RATE * 2).to_le_bytes()); // byte rate
    wav.extend_from_slice(&2u16.to_le_bytes()); // block align
    wav.extend_from_slice(&16u16.to_le_bytes()); // биты на сэмпл
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_len.to_le_bytes());
    for sample in pcm {
        wav.extend_from_slice(&sample.to_le_bytes());
    }
    wav
}

/// Проиграть звук, не блокируя UI. Ошибки молча игнорируются:
/// звук — украшение, а не повод падать.
pub fn play(sound: UiSound) {
    #[cfg(windows)]
    {
        windows::play(sound);
    }
    #[cfg(target_os = "linux")]
    {
        linux::play(sound);
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        let _ = sound;
    }
}

#[cfg(windows)]
mod windows {
    use super::{synth_wav, UiSound};
    use std::sync::Mutex;

    // PlaySound с SND_MEMORY читает буфер асинхронно: держим последний
    // WAV живым в статике до следующего звука.
    static CURRENT: Mutex<Vec<u8>> = Mutex::new(Vec::new());

    #[link(name = "winmm")]
    extern "system" {
        fn PlaySoundW(sound: *const u8, module: *mut std::ffi::c_void, flags: u32) -> i32;
    }

    pub fn play(sound: UiSound) {
        const SND_ASYNC: u32 = 0x0001;
        const SND_MEMORY: u32 = 0x0004;
        const SND_NODEFAULT: u32 = 0x0002;
        if let Ok(mut current) = CURRENT.lock() {
            *current = synth_wav(sound);
            unsafe {
                PlaySoundW(
                    current.as_ptr(),
                    std::ptr::null_mut(),
                    SND_ASYNC | SND_MEMORY | SND_NODEFAULT,
                );
            }
        }
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use super::{synth_wav, UiSound};
    use std::io::Write;
    use std::process::{Command, Stdio};

    fn player_available() -> Option<&'static str> {
        use std::sync::OnceLock;
        static PLAYER: OnceLock<Option<&'static str>> = OnceLock::new();
        *PLAYER.get_or_init(|| {
            let path = std::env::var_os("PATH")?;
            for player in ["paplay", "aplay"] {
                for dir in std::env::split_paths(&path) {
                    if dir.join(player).exists() {
                        return Some(player);
                    }
                }
            }
            None
        })
    }

    pub fn play(sound: UiSound) {
        let Some(player) = player_available() else {
            return; // нет плеера — тихий фолбэк без спавна потоков
        };
        // Отдельный поток: спавн плеера не должен тормозить кадр.
        std::thread::spawn(move || {
            let wav = synth_wav(sound);
            let child = Command::new(player)
                .args(if player == "aplay" {
                    vec!["-q", "-"]
                } else {
                    vec![]
                })
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn();
            if let Ok(mut child) = child {
                if let Some(mut stdin) = child.stdin.take() {
                    let _ = stdin.write_all(&wav);
                }
                let _ = child.wait();
            }
            // Плеер не запустился — тихо, без ошибок в UI.
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn synth_produces_valid_non_silent_wav() {
        for sound in [
            UiSound::Move,
            UiSound::Confirm,
            UiSound::Back,
            UiSound::Launch,
        ] {
            let wav = synth_wav(sound);
            assert_eq!(&wav[0..4], b"RIFF");
            assert_eq!(&wav[8..12], b"WAVE");
            assert_eq!(&wav[36..40], b"data");
            let data_len = u32::from_le_bytes(wav[40..44].try_into().unwrap()) as usize;
            assert_eq!(wav.len(), 44 + data_len);
            let pcm = synth_pcm(sound);
            assert!(
                pcm.iter().any(|s| s.abs() > 1000),
                "звук не должен быть тишиной"
            );
            // Короткие UI-звуки: не дольше секунды.
            assert!(pcm.len() < SAMPLE_RATE as usize);
        }
        // Запуск длиннее перемещения фокуса.
        assert!(synth_pcm(UiSound::Launch).len() > synth_pcm(UiSound::Move).len());
    }
}
