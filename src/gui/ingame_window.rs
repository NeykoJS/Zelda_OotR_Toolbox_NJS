//! The window that carries the notifications: a layered Windows window (its picture has an alpha
//! channel of its own, so nothing is ever painted black), laid just above the game's window in the
//! z-order, inside its client area, never taking the mouse, the keyboard or the focus.
//! It lives in its own thread: it keeps following the game while the Toolbox is minimized.
use super::ingame::Msg;
use std::sync::mpsc::{channel, Sender};

/// Sends notifications to the window; the thread starts with the first one.
#[derive(Default)]
pub struct Overlay { tx: Option<Sender<Msg>> }

impl Overlay {
    pub fn send(&mut self, msg: Msg) {
        let msg = match &self.tx { Some(tx) => match tx.send(msg) { Ok(()) => return, Err(e) => e.0 }, None => msg };
        if matches!(msg, Msg::Clear) || !cfg!(windows) { return; }
        let (tx, rx) = channel();
        let _ = tx.send(msg);
        #[cfg(windows)]
        let started = std::thread::Builder::new().name("ingame-overlay".into()).stack_size(8 << 20).spawn(move || win::run(rx, None)).is_ok();
        #[cfg(not(windows))]
        let started = { drop(rx); false };
        self.tx = started.then_some(tx);
    }
}

#[cfg(windows)]
pub mod win {
    use super::super::ingame::{layout, Bitmap, Msg, Painter, Stack};
    use std::sync::mpsc::{Receiver, RecvTimeoutError};
    use std::time::{Duration, Instant};
    use windows_sys::Win32::Foundation::{HWND, LPARAM, POINT, RECT, SIZE};
    use windows_sys::Win32::Graphics::Gdi::*;
    use windows_sys::Win32::System::Threading::GetCurrentProcessId;
    use windows_sys::Win32::UI::WindowsAndMessaging::*;

    pub fn wide(s: &str) -> Vec<u16> { s.encode_utf16().chain([0]).collect() }

    /// Client area on screen, in pixels: (x, y, width, height).
    pub fn client(hwnd: HWND) -> Option<(i32, i32, i32, i32)> {
        unsafe {
            let mut r: RECT = std::mem::zeroed();
            let mut o = POINT { x: 0, y: 0 };
            if GetClientRect(hwnd, &mut r) == 0 || ClientToScreen(hwnd, &mut o) == 0 { return None; }
            Some((o.x, o.y, r.right - r.left, r.bottom - r.top))
        }
    }

    struct Search { title: Option<String>, own: u32, seen: std::collections::HashMap<u32, bool>, best: Option<(i64, HWND)> }

    unsafe extern "system" fn visit(hwnd: HWND, l: LPARAM) -> i32 {
        let s = &mut *(l as *mut Search);
        if IsWindowVisible(hwnd) == 0 { return 1; }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, &mut pid);
        let game = match &s.title {
            Some(t) => { let mut b = [0u16; 256]; let n = GetWindowTextW(hwnd, b.as_mut_ptr(), 256); String::from_utf16_lossy(&b[..n.max(0) as usize]) == *t }
            None => pid != s.own && *s.seen.entry(pid).or_insert_with(|| crate::winapi::process_image(pid).is_some_and(|i| crate::randomizer::save_patch::running_game_in(&[i]).is_some())),
        };
        if game {
            // A minimized window has no client area: keep it as a last resort, it will come back.
            let area = client(hwnd).map(|(_, _, w, h)| w as i64 * h as i64).unwrap_or(0);
            if s.best.is_none_or(|b| area > b.0) { s.best = Some((area, hwnd)); }
        }
        1
    }

    /// The game's largest window (or the window of that title, for trials).
    pub fn find_game(title: Option<&str>) -> Option<HWND> {
        let mut s = Search { title: title.map(String::from), own: unsafe { GetCurrentProcessId() }, seen: Default::default(), best: None };
        unsafe { EnumWindows(Some(visit), &mut s as *mut Search as LPARAM); }
        s.best.map(|b| b.1)
    }

    const CLASS: &str = "OotToolboxNotifications";
    fn is_layer(hwnd: HWND) -> bool {
        let mut b = [0u16; 64];
        let n = unsafe { GetClassNameW(hwnd, b.as_mut_ptr(), 64) };
        String::from_utf16_lossy(&b[..n.max(0) as usize]) == CLASS
    }

    /// The layered window and the picture it shows.
    pub struct Layer { hwnd: HWND, shown: bool }

    impl Layer {
        pub fn new() -> Option<Layer> {
            unsafe {
                let class = wide(CLASS);
                let mut c: WNDCLASSW = std::mem::zeroed();
                c.lpfnWndProc = Some(DefWindowProcW);
                c.lpszClassName = class.as_ptr();
                RegisterClassW(&c);
                let hwnd = CreateWindowExW(WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, class.as_ptr(), wide("Toolbox · notifications").as_ptr(),
                    WS_POPUP, 0, 0, 1, 1, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null());
                if hwnd.is_null() { return None; }
                Some(Layer { hwnd, shown: false })
            }
        }

        /// Give the window this picture and this place.
        pub fn draw(&self, b: &Bitmap, x: i32, y: i32) -> bool {
            unsafe {
                let screen = GetDC(std::ptr::null_mut());
                let dc = CreateCompatibleDC(screen);
                let mut info: BITMAPINFO = std::mem::zeroed();
                info.bmiHeader = BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: b.w as i32, biHeight: -(b.h as i32), biPlanes: 1, biBitCount: 32, ..std::mem::zeroed() };
                let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
                let dib = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
                let mut ok = false;
                if !dib.is_null() && !bits.is_null() {
                    let out = std::slice::from_raw_parts_mut(bits as *mut [u8; 4], b.w * b.h);
                    for (o, p) in out.iter_mut().zip(&b.px) { *o = [p[2], p[1], p[0], p[3]]; }
                    let old = SelectObject(dc, dib);
                    let (at, size, from) = (POINT { x, y }, SIZE { cx: b.w as i32, cy: b.h as i32 }, POINT { x: 0, y: 0 });
                    let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
                    ok = UpdateLayeredWindow(self.hwnd, screen, &at, &size, dc, &from, 0, &blend, ULW_ALPHA) != 0;
                    SelectObject(dc, old);
                }
                if !dib.is_null() { DeleteObject(dib); }
                DeleteDC(dc);
                ReleaseDC(std::ptr::null_mut(), screen);
                ok
            }
        }

        pub fn hide(&mut self) { if self.shown { unsafe { ShowWindow(self.hwnd, SW_HIDE); } self.shown = false; } }

        /// « Show the desktop » reduces this window like the others: bring it back. True: draw it again.
        pub fn restored(&mut self) -> bool {
            unsafe {
                if IsIconic(self.hwnd) == 0 { return false; }
                ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
                self.shown = true;
            }
            true
        }

        /// Shown just above the game: over it, but under whatever the player puts in front of it.
        pub fn above(&mut self, game: HWND) {
            unsafe {
                let before = GetWindow(game, GW_HWNDPREV);
                // The notifications and the minimap's checks share that place, in any order.
                let mut w = before;
                for _ in 0..3 {
                    // Already there. Hidden, it only has to come back: it cannot be placed above itself.
                    if w == self.hwnd {
                        if !self.shown { ShowWindow(self.hwnd, SW_SHOWNOACTIVATE); self.shown = true; }
                        return;
                    }
                    if w.is_null() || !is_layer(w) { break; }
                    w = GetWindow(w, GW_HWNDPREV);
                }
                let top = GetWindowLongPtrW(game, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0;
                let after = if top { HWND_TOPMOST } else if before.is_null() { HWND_TOP } else { before };
                SetWindowPos(self.hwnd, after, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_SHOWWINDOW);
                self.shown = true;
            }
        }
    }

    impl Drop for Layer { fn drop(&mut self) { unsafe { DestroyWindow(self.hwnd); } } }

    /// Until the Toolbox closes. `title`: follow the window of that name instead of the game (trials).
    pub fn run(rx: Receiver<Msg>, title: Option<String>) {
        let Some(mut layer) = Layer::new() else { return crate::paths::write_error_log("Notifications en jeu : la fenêtre n'a pas pu être créée.") };
        let mut painter = Painter::new();
        let mut stack = Stack::default();
        let mut game: Option<HWND> = None;
        let mut looked = Instant::now() - Duration::from_secs(10);
        // The clock of the cards stops while the game cannot be seen.
        let (mut clock, mut last) = (0.0f64, Instant::now());
        let mut drawn: Option<(i32, i32, i32, i32)> = None;
        loop {
            unsafe {
                let mut m: MSG = std::mem::zeroed();
                while PeekMessageW(&mut m, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 { TranslateMessage(&m); DispatchMessageW(&m); }
            }
            let idle = stack.is_empty();
            match rx.recv_timeout(if idle { Duration::from_millis(250) } else { Duration::from_millis(8) }) {
                Ok(msg) => { if idle { last = Instant::now(); } stack.handle(msg, clock); drawn = None; while let Ok(m) = rx.try_recv() { stack.handle(m, clock); } }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            let dt = last.elapsed().as_secs_f64();
            last = Instant::now();
            if stack.is_empty() { layer.hide(); continue; }
            if game.is_some_and(|g| unsafe { IsWindow(g) } == 0) { game = None; }
            if looked.elapsed() > Duration::from_secs(if game.is_some() { 2 } else { 1 }) { looked = Instant::now(); game = find_game(title.as_deref()); }
            let place = game.filter(|g| unsafe { IsIconic(*g) == 0 && IsWindowVisible(*g) != 0 }).and_then(|g| client(g).map(|c| (g, c)));
            let Some((g, (gx, gy, w, h))) = place else { layer.hide(); drawn = None; std::thread::sleep(Duration::from_millis(60)); continue };
            let Some((ppp, x, y, max_h)) = layout(w, h) else { layer.hide(); drawn = None; std::thread::sleep(Duration::from_millis(60)); continue };
            clock += dt.min(0.25);
            let here = (gx, gy, w, h);
            if layer.restored() { drawn = None; }
            let Some(f) = stack.frame(&mut painter, clock, ppp, max_h) else { layer.hide(); drawn = None; continue };
            // Nothing moved since the last picture: leave the window alone.
            if (f.moving || drawn != Some(here)) && layer.draw(&f.picture, gx + x, gy + y) { drawn = if f.moving { None } else { Some(here) }; }
            layer.above(g);
        }
    }
}

/// `--dev overlay png <folder>`: the cards as pictures; `--dev overlay show [seconds] [window title]`:
/// over the running game (or that window); `--dev overlay icons <game.nup>`: the game's item pictures.
pub fn dev(args: &[String]) -> anyhow::Result<()> {
    use super::ingame::*;
    match args.get(1).map(|s| s.as_str()) {
        Some("png") => {
            let dir = std::path::Path::new(args.get(2).map(|s| s.as_str()).unwrap_or("."));
            std::fs::create_dir_all(dir)?;
            let mut p = Painter::new();
            for (i, n) in samples().iter().enumerate() { p.card(n, 2.0).save_png(&dir.join(format!("carte-{}.png", i + 1)))?; }
            // Two screens of the game: the size of its window, and the full screen.
            for (w, h) in [(1280, 720), (1920, 1080)] {
                for (k, part) in samples().chunks(3).enumerate() {
                    let (ppp, x, y, max) = layout(w, h).unwrap();
                    let mut s = Stack::default();
                    for n in part { s.handle(Msg::Show(n.clone()), 0.0); }
                    s.frame(&mut p, 0.0, ppp, max);
                    if let Some(f) = s.frame(&mut p, 1.0, ppp, max) { let mut b = Bitmap::new(w as usize, h as usize); b.blend(&f.picture, x, y, 1.0); b.save_png(&dir.join(format!("ecran-{h}-{}.png", k + 1)))?; }
                }
            }
            println!("{}", dir.display());
            Ok(())
        }
        Some("icons") => {
            let g = crate::game::gamefs::GameFs::open(std::path::Path::new(&args[2]))?;
            for m in g.members.keys().filter(|m| m.starts_with("UI/Tex/Icon/")) { println!("{m}"); }
            Ok(())
        }
        #[cfg(windows)]
        Some("show") => {
            let secs: u64 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(40);
            let (tx, rx) = std::sync::mpsc::channel();
            let title = args.get(3).cloned();
            let t = std::thread::spawn(move || win::run(rx, title));
            let start = std::time::Instant::now();
            for n in samples().into_iter().cycle() {
                if start.elapsed().as_secs() >= secs { break; }
                let _ = tx.send(Msg::Show(n));
                std::thread::sleep(std::time::Duration::from_millis(2600));
            }
            drop(tx);
            let _ = t.join();
            Ok(())
        }
        _ => anyhow::bail!("overlay png <folder> | show [seconds] [window title] | icons <game.nup>"),
    }
}
