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
    /// Вход на экран (настройки, поиск, меню, профиль, игра).
    Enter,
    /// Выход с экрана обратно в библиотеку.
    Exit,
    /// Ошибка / недоступное действие.
    Error,
}

const SAMPLE_RATE: u32 = 22_050;

/// Ноты звука: (частота Гц, длительность с, задержка старта с).
fn notes(sound: UiSound) -> &'static [(f32, f32, f32)] {
    match sound {
        UiSound::Move => &[(740.0, 0.045, 0.0)],
        UiSound::Confirm => &[(660.0, 0.07, 0.0), (990.0, 0.09, 0.055)],
        UiSound::Back => &[(520.0, 0.07, 0.0), (360.0, 0.09, 0.055)],
        UiSound::Enter => &[(523.25, 0.09, 0.0), (783.99, 0.12, 0.07)],
        UiSound::Exit => &[(783.99, 0.09, 0.0), (523.25, 0.12, 0.07)],
        UiSound::Error => &[(196.0, 0.14, 0.0), (185.0, 0.18, 0.10)],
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
#[cfg(test)]
pub fn synth_pcm(sound: UiSound) -> Vec<i16> {
    synth_pcm_volume(sound, 1.0)
}

/// Тот же синтез с громкостью 0..=1 (слайдер в настройках).
pub fn synth_pcm_volume(sound: UiSound, volume: f32) -> Vec<i16> {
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
        .map(|s| (s.clamp(-1.0, 1.0) * volume.clamp(0.0, 1.0) * i16::MAX as f32) as i16)
        .collect()
}

/// Готовый WAV (RIFF, PCM16 mono) для воспроизведения из памяти/stdin.
#[cfg(test)]
pub fn synth_wav(sound: UiSound) -> Vec<u8> {
    synth_wav_volume(sound, 1.0)
}

pub fn synth_wav_volume(sound: UiSound, volume: f32) -> Vec<u8> {
    let pcm = synth_pcm_volume(sound, volume);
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

/// Проиграть звук с громкостью из настроек, не блокируя UI.
/// Ошибки молча игнорируются: звук — украшение, а не повод падать.
pub fn play_volume(sound: UiSound, volume: f32) {
    if volume <= 0.001 {
        return;
    }
    #[cfg(windows)]
    {
        windows::play(sound, volume);
    }
    #[cfg(target_os = "linux")]
    {
        linux::play(sound, volume);
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        let _ = (sound, volume);
    }
}

// --- Амбиент меню -------------------------------------------------------
// Тихий синтезированный пэд: медленный аккорд Am9 с дыханием
// громкости, зацикленный. Внешних файлов нет. На Windows PlaySound
// один канал: UI-звук прерывает амбиент, приложение перезапускает
// его через ensure_ambient() после паузы — честное ограничение
// без тяжёлого аудиодвижка, задокументировано в README.

/// Длина одного цикла амбиента, секунд.
pub const AMBIENT_SECS: f32 = 16.0;

/// PCM амбиента: аккорд A2-E3-B3-C#4... точнее Am9 (A, E, G, B)
/// синусами с медленным тремоло и кроссфейдом краёв цикла.
pub fn synth_ambient_pcm(volume: f32) -> Vec<i16> {
    let count = (AMBIENT_SECS * SAMPLE_RATE as f32) as usize;
    let freqs = [110.0f32, 164.81, 196.0, 246.94, 329.63];
    let mut out = vec![0f32; count];
    for (i, slot) in out.iter_mut().enumerate() {
        let t = i as f32 / SAMPLE_RATE as f32;
        // Дыхание: два медленных LFO разной частоты.
        let breath = 0.62
            + 0.22 * (2.0 * std::f32::consts::PI * 0.07 * t).sin()
            + 0.16 * (2.0 * std::f32::consts::PI * 0.043 * t + 1.7).sin();
        // Кроссфейд краёв: цикл сшивается без щелчка.
        let edge = (t / 1.5).min(1.0).min((AMBIENT_SECS - t) / 1.5).max(0.0);
        let mut sample = 0.0;
        for (k, freq) in freqs.iter().enumerate() {
            let drift = 1.0 + 0.0006 * (2.0 * std::f32::consts::PI * 0.05 * t + k as f32).sin();
            sample +=
                (2.0 * std::f32::consts::PI * freq * drift * t).sin() / (1.6 + k as f32 * 0.9);
        }
        *slot = sample * breath * edge * 0.16 * volume.clamp(0.0, 1.0);
    }
    out.iter()
        .map(|s| (s.clamp(-1.0, 1.0) * i16::MAX as f32) as i16)
        .collect()
}

fn wav_from_pcm(pcm: &[i16]) -> Vec<u8> {
    let data_len = (pcm.len() * 2) as u32;
    let mut wav = Vec::with_capacity(44 + data_len as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_len).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
    wav.extend_from_slice(&(SAMPLE_RATE * 2).to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_len.to_le_bytes());
    for sample in pcm {
        wav.extend_from_slice(&sample.to_le_bytes());
    }
    wav
}

pub fn synth_ambient_wav(volume: f32) -> Vec<u8> {
    wav_from_pcm(&synth_ambient_pcm(volume))
}

/// Кэш WAV амбиента по округлённой громкости: синтез 16 секунд
/// синусов — не работа для UI-потока на каждое включение.
/// Вызывающие всё равно синтезируют в фоне (см. set_ambient).
pub fn ambient_wav_cached(volume: f32) -> Vec<u8> {
    use std::sync::Mutex;
    type AmbientCache = Mutex<Option<(i32, Vec<u8>)>>;
    static CACHE: std::sync::OnceLock<AmbientCache> = std::sync::OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(None));
    let bucket = (volume.clamp(0.0, 1.0) * 20.0).round() as i32;
    if let Ok(guard) = cache.lock() {
        if let Some((cached_bucket, wav)) = guard.as_ref() {
            if *cached_bucket == bucket {
                return wav.clone();
            }
        }
    }
    let wav = synth_ambient_wav(bucket as f32 / 20.0);
    if let Ok(mut guard) = cache.lock() {
        *guard = Some((bucket, wav.clone()));
    }
    wav
}

use std::sync::atomic::{AtomicBool, Ordering};
static AMBIENT_ON: AtomicBool = AtomicBool::new(false);

/// Включить/выключить амбиент. Повторный вызов с тем же состоянием
/// ничего не делает; приложение зовёт ensure_ambient() периодически.
pub fn set_ambient(enabled: bool, volume: f32) {
    if enabled == AMBIENT_ON.load(Ordering::Relaxed) {
        return;
    }
    AMBIENT_ON.store(enabled, Ordering::Relaxed);
    #[cfg(windows)]
    {
        if enabled {
            // Синтез амбиента вне UI-потока; если за время синтеза
            // амбиент выключили — не запускаем.
            std::thread::spawn(move || {
                let wav = ambient_wav_cached(volume);
                if ambient_on() {
                    windows::play_ambient_wav(wav);
                }
            });
        } else {
            windows::stop();
        }
    }
    #[cfg(target_os = "linux")]
    {
        if enabled {
            linux::play_ambient(volume);
        }
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        let _ = volume;
    }
}

pub fn ambient_on() -> bool {
    AMBIENT_ON.load(Ordering::Relaxed)
}

#[cfg(windows)]
mod windows {
    use super::{synth_wav_volume, UiSound};
    use std::sync::mpsc::{channel, Sender};
    use std::sync::OnceLock;

    /// PlaySoundW синхронно на UI-потоке мог блокировать кадр на
    /// открытии/ресете wave-устройства (особенно Bluetooth/HDMI
    /// аудио) ровно в момент нажатия. Все вызовы winmm — в
    /// выделенном аудиопотоке, буферы живут там же (SND_MEMORY
    /// читает память асинхронно).
    enum Cmd {
        Play(Vec<u8>),
        Ambient(Vec<u8>),
        Stop,
    }

    #[link(name = "winmm")]
    extern "system" {
        fn PlaySoundW(sound: *const u8, module: *mut std::ffi::c_void, flags: u32) -> i32;
    }

    fn sender() -> &'static Sender<Cmd> {
        static TX: OnceLock<Sender<Cmd>> = OnceLock::new();
        TX.get_or_init(|| {
            let (tx, rx) = channel::<Cmd>();
            std::thread::Builder::new()
                .name("playdeck-audio".into())
                .spawn(move || {
                    const SND_ASYNC: u32 = 0x0001;
                    const SND_MEMORY: u32 = 0x0004;
                    const SND_NODEFAULT: u32 = 0x0002;
                    const SND_LOOP: u32 = 0x0008;
                    let mut current: Vec<u8> = Vec::new();
                    while let Ok(cmd) = rx.recv() {
                        // Остановить предыдущий до замены буфера:
                        // иначе use-after-free играющего звука.
                        unsafe {
                            PlaySoundW(std::ptr::null(), std::ptr::null_mut(), 0);
                        }
                        match cmd {
                            Cmd::Play(wav) => {
                                current = wav;
                                unsafe {
                                    PlaySoundW(
                                        current.as_ptr(),
                                        std::ptr::null_mut(),
                                        SND_ASYNC | SND_MEMORY | SND_NODEFAULT,
                                    );
                                }
                            }
                            Cmd::Ambient(wav) => {
                                current = wav;
                                unsafe {
                                    PlaySoundW(
                                        current.as_ptr(),
                                        std::ptr::null_mut(),
                                        SND_ASYNC | SND_MEMORY | SND_NODEFAULT | SND_LOOP,
                                    );
                                }
                            }
                            Cmd::Stop => {
                                current = Vec::new();
                            }
                        }
                    }
                })
                .ok();
            tx
        })
    }

    pub fn play(sound: UiSound, volume: f32) {
        let wav = synth_wav_volume(sound, volume);
        let _ = sender().send(Cmd::Play(wav));
    }

    pub fn play_ambient_wav(wav: Vec<u8>) {
        let _ = sender().send(Cmd::Ambient(wav));
    }

    pub fn stop() {
        let _ = sender().send(Cmd::Stop);
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use super::{ambient_on, ambient_wav_cached, synth_wav_volume, UiSound};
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

    /// Ошибка плеера пишется в лог один раз: звук фокуса играет
    /// часто, спамить лог на каждый тик нельзя, но и глотать
    /// молча ошибку запуска нельзя.
    fn log_player_error_once(message: String) {
        use std::sync::atomic::{AtomicBool, Ordering};
        static LOGGED: AtomicBool = AtomicBool::new(false);
        if !LOGGED.swap(true, Ordering::Relaxed) {
            crate::log::warn(message);
        }
    }

    pub fn play(sound: UiSound, volume: f32) {
        let Some(player) = player_available() else {
            return; // нет плеера — тихий фолбэк без спавна потоков
        };
        // Отдельный поток: спавн плеера не должен тормозить кадр.
        std::thread::spawn(move || {
            let wav = synth_wav_volume(sound, volume);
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
            match child {
                Ok(mut child) => {
                    if let Some(mut stdin) = child.stdin.take() {
                        if let Err(e) = stdin.write_all(&wav) {
                            log_player_error_once(format!(
                                "звук: запись в {player} не удалась: {e}"
                            ));
                        }
                    }
                    if let Err(e) = child.wait() {
                        log_player_error_once(format!("звук: ожидание {player}: {e}"));
                    }
                }
                Err(e) => {
                    log_player_error_once(format!("звук: запуск {player} не удался: {e}"));
                }
            }
        });
    }

    /// Амбиент: поток повторно играет цикл, пока флаг включён.
    /// Выключение дожидается конца текущего цикла (до 16 с) —
    /// честное ограничение внешнего плеера без управления им.
    pub fn play_ambient(volume: f32) {
        let Some(player) = player_available() else {
            return;
        };
        std::thread::spawn(move || {
            let wav = ambient_wav_cached(volume);
            while ambient_on() {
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
                match child {
                    Ok(mut child) => {
                        if let Some(mut stdin) = child.stdin.take() {
                            if let Err(e) = stdin.write_all(&wav) {
                                log_player_error_once(format!(
                                    "амбиент: запись в {player} не удалась: {e}"
                                ));
                                break;
                            }
                        }
                        if let Err(e) = child.wait() {
                            log_player_error_once(format!("амбиент: ожидание {player}: {e}"));
                            break;
                        }
                    }
                    Err(e) => {
                        log_player_error_once(format!("амбиент: запуск {player} не удался: {e}"));
                        break;
                    }
                }
            }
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
            UiSound::Enter,
            UiSound::Exit,
            UiSound::Error,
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
        // Громкость реально масштабирует амплитуду.
        let loud = synth_pcm_volume(UiSound::Confirm, 1.0)
            .iter()
            .map(|s| s.unsigned_abs())
            .max()
            .unwrap();
        let quiet = synth_pcm_volume(UiSound::Confirm, 0.25)
            .iter()
            .map(|s| s.unsigned_abs())
            .max()
            .unwrap();
        assert!(quiet < loud / 3, "тихо {quiet} против громко {loud}");
        assert!(synth_pcm_volume(UiSound::Confirm, 0.0)
            .iter()
            .all(|s| *s == 0));
    }
    #[test]
    fn ambient_is_quiet_loopable_and_not_silent() {
        let pcm = synth_ambient_pcm(0.8);
        assert_eq!(pcm.len(), (AMBIENT_SECS * SAMPLE_RATE as f32) as usize);
        let peak = pcm.iter().map(|s| s.unsigned_abs()).max().unwrap();
        // Амбиент тихий (пик заметно ниже UI-звуков), но не тишина.
        assert!(peak > 500 && peak < 12_000, "пик амбиента {peak}");
        // Края цикла почти в нуле — сшивка без щелчка.
        assert!(pcm[0].unsigned_abs() < 200);
        assert!(pcm[pcm.len() - 1].unsigned_abs() < 200);
        let wav = synth_ambient_wav(0.8);
        assert_eq!(&wav[0..4], b"RIFF");
    }
}
