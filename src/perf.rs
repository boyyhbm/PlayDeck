//! Профилировщик кадра: кольцевой буфер последних кадров с
//! разбивкой CPU-времени по фазам (подготовка/опросы, ввод,
//! отрисовка). Питает экран диагностики (FPS, среднее/p95 время
//! кадра) и лог медленных кадров: кадр дольше 25 мс пишется в
//! playdeck.log с самой дорогой фазой, чтобы пользователь мог
//! прислать цифры вместо «лагает».
//!
//! Замер — только CPU-время update() на UI-потоке; GPU-время и
//! ожидание vsync сюда не входят (интервал между кадрами
//! хранится отдельно и показывает реальный темп).

use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// Сколько кадров помним (при 60 fps — 8 секунд, при 240 — 2).
const RING: usize = 480;
/// Порог «медленного» кадра для лога.
pub const SLOW_FRAME_MS: f32 = 25.0;
/// Не чаще одного медленного кадра в лог за этот интервал:
/// шторм лагов не должен заливать лог и сам тормозить.
const SLOW_LOG_THROTTLE: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, Debug, Default)]
pub struct FrameSample {
    /// Интервал от начала прошлого кадра до начала этого, мс.
    pub interval_ms: f32,
    /// CPU-время update() целиком, мс.
    pub cpu_ms: f32,
    /// Фаза подготовки: тема, опросы сервисов, события арта,
    /// загрузка текстур, наблюдатели.
    pub pre_ms: f32,
    /// Фаза ввода: геймпад, клавиатура, навигация.
    pub input_ms: f32,
    /// Фаза отрисовки: сцена и все оверлеи (построение egui-форм;
    /// растеризация GPU — после update, в интервал кадра).
    pub draw_ms: f32,
    /// Полный CPU прошлого кадра по eframe (update, тесселяция
    /// и рендер, без ожидания vsync), мс; 0 — неизвестно.
    /// Приписывается текущему кадру, потому что eframe отдаёт цифру только
    /// на следующем. Без неё диагностика врала бы на 240 Гц,
    /// где update 1 мс при тесселяции 3 мс в бюджет не влезает.
    pub total_ms: f32,
}

impl FrameSample {
    /// Самая дорогая фаза — «причина» для лога медленного кадра.
    pub fn worst_phase(&self) -> (&'static str, f32) {
        let mut worst = ("подготовка/опросы", self.pre_ms);
        if self.input_ms > worst.1 {
            worst = ("ввод", self.input_ms);
        }
        if self.draw_ms > worst.1 {
            worst = ("отрисовка", self.draw_ms);
        }
        worst
    }
}

#[derive(Clone, Copy, Debug, Default)]
#[allow(dead_code)] // поля сводки читает диагностика/лог; часть — запас для экрана
pub struct PerfSummary {
    pub frames: usize,
    /// Реальный темп по интервалам между кадрами.
    pub fps: f32,
    pub cpu_avg_ms: f32,
    pub cpu_p95_ms: f32,
    pub cpu_max_ms: f32,
    pub interval_p95_ms: f32,
    pub total_avg_ms: f32,
    pub total_p95_ms: f32,
    pub pre_avg_ms: f32,
    pub input_avg_ms: f32,
    pub draw_avg_ms: f32,
    /// Кадров дольше порога за всё время работы.
    pub slow_frames: u64,
    pub total_frames: u64,
}

pub struct Perf {
    samples: VecDeque<FrameSample>,
    last_frame_start: Option<Instant>,
    last_slow_log: Option<Instant>,
    slow_frames: u64,
    total_frames: u64,
}

impl Default for Perf {
    fn default() -> Self {
        Self::new()
    }
}

impl Perf {
    pub fn new() -> Self {
        Self {
            samples: VecDeque::with_capacity(RING),
            last_frame_start: None,
            last_slow_log: None,
            slow_frames: 0,
            total_frames: 0,
        }
    }

    /// Начало кадра: возвращает интервал от прошлого кадра, мс
    /// (0 для первого).
    pub fn frame_start(&mut self, now: Instant) -> f32 {
        let interval = self
            .last_frame_start
            .map(|prev| now.duration_since(prev).as_secs_f32() * 1000.0)
            .unwrap_or(0.0);
        self.last_frame_start = Some(now);
        interval
    }

    /// Записать завершённый кадр. Медленный кадр (>25 мс CPU)
    /// пишется в лог с разбивкой по фазам, с троттлингом.
    pub fn record(&mut self, sample: FrameSample) {
        self.total_frames += 1;
        if sample.cpu_ms > SLOW_FRAME_MS {
            self.slow_frames += 1;
            let now = Instant::now();
            let due = self
                .last_slow_log
                .map(|at| now.duration_since(at) >= SLOW_LOG_THROTTLE)
                .unwrap_or(true);
            if due {
                self.last_slow_log = Some(now);
                let (phase, phase_ms) = sample.worst_phase();
                crate::log::warn(format!(
                    "медленный кадр: CPU {:.1} мс (подготовка {:.1}, ввод {:.1}, отрисовка {:.1}), \
                     интервал {:.1} мс; самая дорогая фаза — {phase} ({phase_ms:.1} мс)",
                    sample.cpu_ms, sample.pre_ms, sample.input_ms, sample.draw_ms,
                    sample.interval_ms
                ));
            }
        }
        if self.samples.len() >= RING {
            self.samples.pop_front();
        }
        self.samples.push_back(sample);
    }

    /// Сбросить образцы (dev-замеры после прогрева: старт и
    /// загрузка текстур не должны загрязнять p95 установившегося
    /// кадра). Счётчики медленных/всех кадров сохраняются.
    #[cfg(any(debug_assertions, feature = "dev-hooks"))]
    pub fn reset_samples(&mut self) {
        self.samples.clear();
        self.last_frame_start = None;
    }

    pub fn summary(&self) -> PerfSummary {
        let n = self.samples.len();
        if n == 0 {
            return PerfSummary {
                slow_frames: self.slow_frames,
                total_frames: self.total_frames,
                ..Default::default()
            };
        }
        let mut cpu: Vec<f32> = self.samples.iter().map(|s| s.cpu_ms).collect();
        cpu.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let p95_idx = ((n as f32 * 0.95) as usize).min(n - 1);
        let intervals: Vec<f32> = self
            .samples
            .iter()
            .map(|s| s.interval_ms)
            .filter(|ms| *ms > 0.0 && *ms < 1000.0)
            .collect();
        let avg_interval = if intervals.is_empty() {
            0.0
        } else {
            intervals.iter().sum::<f32>() / intervals.len() as f32
        };
        let mut sorted_intervals = intervals.clone();
        sorted_intervals.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let interval_p95_ms = if sorted_intervals.is_empty() {
            0.0
        } else {
            sorted_intervals
                [((sorted_intervals.len() as f32 * 0.95) as usize).min(sorted_intervals.len() - 1)]
        };
        let avg = |f: fn(&FrameSample) -> f32| self.samples.iter().map(f).sum::<f32>() / n as f32;
        let mut totals: Vec<f32> = self
            .samples
            .iter()
            .map(|s| s.total_ms)
            .filter(|ms| *ms > 0.0)
            .collect();
        totals.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let total_avg_ms = if totals.is_empty() {
            0.0
        } else {
            totals.iter().sum::<f32>() / totals.len() as f32
        };
        let total_p95_ms = if totals.is_empty() {
            0.0
        } else {
            totals[((totals.len() as f32 * 0.95) as usize).min(totals.len() - 1)]
        };
        PerfSummary {
            frames: n,
            fps: if avg_interval > 0.0 {
                1000.0 / avg_interval
            } else {
                0.0
            },
            cpu_avg_ms: avg(|s| s.cpu_ms),
            cpu_p95_ms: cpu[p95_idx],
            cpu_max_ms: *cpu.last().unwrap_or(&0.0),
            interval_p95_ms,
            total_avg_ms,
            total_p95_ms,
            pre_avg_ms: avg(|s| s.pre_ms),
            input_avg_ms: avg(|s| s.input_ms),
            draw_avg_ms: avg(|s| s.draw_ms),
            slow_frames: self.slow_frames,
            total_frames: self.total_frames,
        }
    }

    /// Одна строка сводки для лога/диагностики.
    pub fn summary_line(&self) -> String {
        let s = self.summary();
        format!(
            "кадр: {:.0} fps (интервал p95 {:.1} мс), CPU update среднее {:.2} мс, p95 {:.2} мс, макс {:.2} мс \
             (подготовка {:.2}, ввод {:.2}, отрисовка {:.2}), с рендером среднее {:.2} мс, p95 {:.2} мс; \
             медленных кадров {} из {}",
            s.fps,
            s.interval_p95_ms,
            s.cpu_avg_ms,
            s.cpu_p95_ms,
            s.cpu_max_ms,
            s.pre_avg_ms,
            s.input_avg_ms,
            s.draw_avg_ms,
            s.total_avg_ms,
            s.total_p95_ms,
            s.slow_frames,
            s.total_frames
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(cpu: f32) -> FrameSample {
        FrameSample {
            interval_ms: 16.7,
            cpu_ms: cpu,
            pre_ms: cpu * 0.2,
            input_ms: cpu * 0.1,
            draw_ms: cpu * 0.7,
            total_ms: cpu * 1.4,
        }
    }

    #[test]
    fn summary_computes_fps_and_percentiles() {
        let mut perf = Perf::new();
        for i in 0..100 {
            perf.record(sample(if i == 99 { 40.0 } else { 5.0 }));
        }
        let s = perf.summary();
        assert_eq!(s.frames, 100);
        assert!((s.fps - 59.9).abs() < 1.0, "fps {}", s.fps);
        assert!((s.cpu_avg_ms - 5.35).abs() < 0.01);
        assert!((s.cpu_max_ms - 40.0).abs() < 0.01);
        assert_eq!(s.slow_frames, 1);
        assert_eq!(s.total_frames, 100);
    }

    #[test]
    fn ring_is_bounded() {
        let mut perf = Perf::new();
        for _ in 0..1000 {
            perf.record(sample(3.0));
        }
        assert_eq!(perf.summary().frames, RING);
        assert_eq!(perf.summary().total_frames, 1000);
    }

    #[test]
    fn worst_phase_names_draw() {
        assert_eq!(sample(10.0).worst_phase().0, "отрисовка");
    }
}
