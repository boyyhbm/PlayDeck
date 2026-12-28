//! Вывод собственного окна на передний план после возврата
//! из игры («кнопка PS»).
//!
//! egui `ViewportCommand::Focus` на Windows — это winit
//! `focus_window`, который упирается в foreground lock: пока
//! передний план держит игра, ОС не даёт фоновому процессу
//! забрать его, и PlayDeck открывался оконным позади игры или
//! поверх неё без фокуса. Здесь нативный путь: найти своё окно
//! по заголовку, восстановить, AttachThreadInput к потоку
//! текущего foreground-окна (классический обход lock),
//! SetForegroundWindow/BringWindowToTop/SetActiveWindow, при
//! неудаче — Alt-трюк keybd_event. Результат честно пишется
//! в лог с проверкой GetForegroundWindow.

/// Поднять окно PlayDeck на передний план. `true`, если ОС
/// подтвердила, что foreground теперь наше окно.
pub fn bring_own_window_to_front() -> bool {
    #[cfg(windows)]
    {
        windows::bring_to_front()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

#[cfg(windows)]
mod windows {
    #[link(name = "user32")]
    extern "system" {
        fn FindWindowW(class_name: *const u16, window_name: *const u16) -> isize;
        fn ShowWindow(hwnd: isize, cmd: i32) -> i32;
        fn IsIconic(hwnd: isize) -> i32;
        fn BringWindowToTop(hwnd: isize) -> i32;
        fn SetForegroundWindow(hwnd: isize) -> i32;
        fn SetActiveWindow(hwnd: isize) -> isize;
        fn GetForegroundWindow() -> isize;
        fn GetWindowThreadProcessId(window: isize, process_id: *mut u32) -> u32;
        fn AttachThreadInput(attach: u32, attach_to: u32, input: i32) -> i32;
        fn keybd_event(vk: u8, scan: u8, flags: u32, extra: usize);
        fn GetLastError() -> u32;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentThreadId() -> u32;
    }

    const SW_SHOW: i32 = 5;
    const SW_RESTORE: i32 = 9;
    const VK_MENU: u8 = 0x12; // Alt
    const KEYEVENTF_KEYUP: u32 = 0x0002;

    fn wide(s: &str) -> Vec<u16> {
        use std::os::windows::ffi::OsStrExt;
        std::ffi::OsStr::new(s)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    pub fn bring_to_front() -> bool {
        unsafe {
            let title = wide("PlayDeck");
            let hwnd = FindWindowW(std::ptr::null(), title.as_ptr());
            if hwnd == 0 {
                crate::log::warn("кнопка PS: окно PlayDeck не найдено по заголовку для foreground");
                return false;
            }
            if IsIconic(hwnd) != 0 {
                ShowWindow(hwnd, SW_RESTORE);
            } else {
                ShowWindow(hwnd, SW_SHOW);
            }
            // AttachThreadInput к потоку foreground-окна снимает
            // foreground lock: наш поток временно делит очередь
            // ввода с игрой, и SetForegroundWindow разрешают.
            let foreground = GetForegroundWindow();
            let mut fg_pid: u32 = 0;
            let fg_thread = if foreground != 0 {
                GetWindowThreadProcessId(foreground, &mut fg_pid)
            } else {
                0
            };
            let own_thread = GetCurrentThreadId();
            let attached = fg_thread != 0
                && fg_thread != own_thread
                && AttachThreadInput(own_thread, fg_thread, 1) != 0;
            BringWindowToTop(hwnd);
            let mut ok = SetForegroundWindow(hwnd) != 0;
            SetActiveWindow(hwnd);
            if attached {
                AttachThreadInput(own_thread, fg_thread, 0);
            }
            if !ok || GetForegroundWindow() != hwnd {
                // Alt-трюк: синтетический Alt делает процесс
                // «получившим ввод» в глазах foreground lock.
                keybd_event(VK_MENU, 0, 0, 0);
                keybd_event(VK_MENU, 0, KEYEVENTF_KEYUP, 0);
                BringWindowToTop(hwnd);
                ok = SetForegroundWindow(hwnd) != 0;
                SetActiveWindow(hwnd);
            }
            let confirmed = GetForegroundWindow() == hwnd;
            crate::log::info(format!(
                "кнопка PS: foreground PlayDeck: SetForegroundWindow={ok}, \
                 подтверждено ОС={confirmed}, ошибка {}",
                GetLastError()
            ));
            confirmed
        }
    }
}
