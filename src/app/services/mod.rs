//! Сервисы PlayDeck: логика, вынесенная из god-struct `PlayDeck`.
//!
//! `PlayDeck` остаётся владельцем UI-состояния (фокус, ряды,
//! диалоги, анимации) и оркестрирует сервисы, а каждый сервис
//! владеет своими данными и явным интерфейсом:
//!
//! - [`LibraryService`] — профили, библиотека и настройки активного
//!   профиля, сохранение, сверка со сканом, статистика;
//! - [`ArtService`] — текстуры обложек и фонов, кэш арта, очереди
//!   загрузки/декодирования через пул задач;
//! - [`ScanService`] — фоновый скан источников игр;
//! - [`UpdateService`] — проверка обновлений.
//!
//! Фоновую работу все сервисы ставят в общий [`crate::tasks::TaskPool`]
//! (приоритеты, отмена, учёт ошибок), а результаты получают через
//! свои каналы и отдают приложению событиями из `poll()`.

mod art;
mod library;
mod scan;
mod update;

pub(crate) use art::{ArtEvent, ArtService, LoadedBackdrop};
pub(crate) use library::LibraryService;
pub(crate) use scan::{ScanBundle, ScanService};
pub(crate) use update::{SelfUpdateState, UpdateService};
