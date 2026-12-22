//! The floating bar at the bottom of the screen, drawn with plain Windows calls.
//! A Rune overlay needs the graphics driver, which costs about 50 MB for this small
//! line. The bar never takes the keyboard, and clicks beside it reach the window below.

use std::cell::RefCell;
use std::ffi::c_void;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

use anyhow::{Context, Result, anyhow};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, ANTIALIASED_QUALITY, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION,
    CreateCompatibleDC, CreateDIBSection, CreateFontIndirectW, DIB_RGB_COLORS, DT_CALCRECT, DT_END_ELLIPSIS,
    DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, DeleteDC, DeleteObject, DrawTextW, GdiFlush, GetMonitorInfoW, HBITMAP,
    HDC, HGDIOBJ, LOGFONTW, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint, SelectObject, SetBkMode,
    SetTextColor, TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForMonitor, MDT_EFFECTIVE_DPI, SetThreadDpiAwarenessContext,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, HWND_TOPMOST, IDC_ARROW, KillTimer, LoadCursorW,
    MA_NOACTIVATE, MSG, PostMessageW, RegisterClassW, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SetTimer, SetWindowPos, ShowWindow, ULW_ALPHA, UpdateLayeredWindow, WM_APP, WM_DISPLAYCHANGE, WM_DPICHANGED,
    WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_SETTINGCHANGE, WM_TIMER, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};
use windows::core::w;

/// The thin line while nothing happens.
const IDLE: (f32, f32) = (40.0, 5.0);
const HEIGHT: f32 = 24.0;
const SIDE: f32 = 11.0;
const MAX_WIDTH: f32 = 400.0;
/// Space between the bar and the bottom of the work area.
const LIFT: f32 = 12.0;
const TEXT: f32 = 12.0;

const BARS: usize = 11;
const THICK: f32 = 2.0;
const WAVE: f32 = 14.0;
/// Bars keep this share of their height in silence.
const FLOOR: f32 = 0.12;

const FILL: u32 = 0x08080a;
const INK: u32 = 0xf2f2f4;
const LIVE: u32 = 0xff5f52;

const WM_NEWS: u32 = WM_APP + 1;
const EXPIRE: usize = 1;
const REDRAW: usize = 2;

#[derive(Clone, Debug, Default, PartialEq)]
pub enum BarView {
    #[default]
    Ready,
    Listening,
    Writing,
    Done(u32),
    Problem(String),
}

impl BarView {
    /// How long the bar stays before it shrinks back to the thin line.
    fn lasts(&self) -> Option<Duration> {
        match self {
            Self::Done(_) => Some(Duration::from_millis(900)),
            Self::Problem(_) => Some(Duration::from_secs(4)),
            _ => None,
        }
    }

    fn label(&self) -> Option<String> {
        match self {
            Self::Ready | Self::Listening => None,
            Self::Writing => Some("Writing".into()),
            Self::Done(1) => Some("1 word".into()),
            Self::Done(words) => Some(format!("{words} words")),
            Self::Problem(message) => Some(message.clone()),
        }
    }

    /// The view after the engine has nothing left to do. "9 words" and problems leave on their own timer.
    fn at_rest(self) -> Self {
        if self.lasts().is_some() { self } else { Self::Ready }
    }
}

enum News {
    Show(BarView),
    Level(f32),
    Rest,
}

/// Reaches the bar from any thread.
#[derive(Clone)]
pub struct Bar {
    news: Sender<News>,
    window: usize,
}

impl Bar {
    /// Shows the bar on its own thread. `open` runs when its thin line is clicked.
    pub fn start(open: impl Fn() + Send + 'static) -> Result<Self> {
        let (news, inbox) = mpsc::channel();
        let (ready, made) = mpsc::channel();
        std::thread::Builder::new().name("sonor-bar".into()).spawn(move || match create(inbox, Box::new(open)) {
            Ok(window) => {
                let _ = ready.send(Ok(window.0 as usize));
                let mut message = MSG::default();
                // SAFETY: `message` is valid for the whole loop.
                while unsafe { GetMessageW(&mut message, None, 0, 0) }.0 > 0 {
                    unsafe { DispatchMessageW(&message) };
                }
            }
            Err(error) => {
                let _ = ready.send(Err(error));
            }
        })?;
        let window = made.recv().map_err(|_| anyhow!("the bar's thread stopped"))??;
        Ok(Self { news, window })
    }

    pub fn show(&self, view: BarView) {
        self.send(News::Show(view));
    }

    pub fn rest(&self) {
        self.send(News::Rest);
    }

    /// The bar redraws on its own timer while it listens, so this wakes nothing.
    pub fn level(&self, level: f32) {
        let _ = self.news.send(News::Level(level));
    }

    fn send(&self, news: News) {
        if self.news.send(news).is_ok() {
            // SAFETY: posting to a window that is gone only returns an error.
            let _ = unsafe { PostMessageW(HWND(self.window as *mut c_void), WM_NEWS, WPARAM(0), LPARAM(0)) };
        }
    }
}

struct State {
    window: HWND,
    inbox: Receiver<News>,
    view: BarView,
    levels: [f32; BARS],
    open: std::rc::Rc<dyn Fn()>,
}

thread_local! {
    /// Only posted messages use this. Messages Windows sends in the middle of another
    /// call never do, so it is never borrowed twice.
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

fn create(inbox: Receiver<News>, open: Box<dyn Fn()>) -> Result<HWND> {
    // SAFETY: plain window creation; every pointer lives until its call returns.
    let window = unsafe {
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let module = GetModuleHandleW(None)?;
        let class = WNDCLASSW {
            lpfnWndProc: Some(on_message),
            hInstance: module.into(),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: w!("SonorBar"),
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 {
            return Err(windows::core::Error::from_win32()).context("could not register the bar");
        }
        CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
            w!("SonorBar"),
            w!("Sonor bar"),
            WS_POPUP,
            0,
            0,
            1,
            1,
            None,
            None,
            module,
            None,
        )?
    };
    let state = State { window, inbox, view: BarView::Ready, levels: [FLOOR; BARS], open: open.into() };
    state.present()?;
    STATE.set(Some(state));
    // SAFETY: `window` was made above on this thread.
    let _ = unsafe { ShowWindow(window, SW_SHOWNOACTIVATE) };
    Ok(window)
}

unsafe extern "system" fn on_message(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match message {
        WM_NEWS => with_state(State::read_news),
        WM_TIMER if wparam.0 == EXPIRE => with_state(|state| state.change(BarView::Ready)),
        WM_TIMER => with_state(State::read_news),
        WM_LBUTTONUP => {
            let open = STATE.with_borrow(|state| {
                state.as_ref().filter(|state| state.view == BarView::Ready).map(|state| state.open.clone())
            });
            if let Some(open) = open {
                open();
            }
        }
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        // Another screen size or taskbar place. Handled as a posted message, see `STATE`.
        WM_DISPLAYCHANGE | WM_SETTINGCHANGE | WM_DPICHANGED => {
            let _ = unsafe { PostMessageW(window, WM_NEWS, WPARAM(0), LPARAM(0)) };
        }
        _ => return unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
    LRESULT(0)
}

fn with_state(act: impl FnOnce(&mut State)) {
    STATE.with_borrow_mut(|state| {
        if let Some(state) = state {
            act(state);
        }
    });
}

impl State {
    fn read_news(&mut self) {
        while let Ok(news) = self.inbox.try_recv() {
            match news {
                News::Show(view) => self.change(view),
                News::Rest => {
                    let view = self.view.clone().at_rest();
                    if view != self.view {
                        self.change(view);
                    }
                }
                News::Level(level) => {
                    self.levels.rotate_left(1);
                    self.levels[BARS - 1] = level.clamp(FLOOR, 1.0);
                }
            }
        }
        self.draw();
    }

    fn change(&mut self, view: BarView) {
        if view == BarView::Listening {
            self.levels = [FLOOR; BARS];
        }
        // SAFETY: the timers belong to this thread's own window.
        unsafe {
            let _ = KillTimer(self.window, EXPIRE);
            let _ = KillTimer(self.window, REDRAW);
            if let Some(time) = view.lasts() {
                SetTimer(self.window, EXPIRE, time.as_millis() as u32, None);
            }
            if view == BarView::Listening {
                SetTimer(self.window, REDRAW, 33, None);
            }
            // Another window that is always on top may have covered the bar.
            let _ = SetWindowPos(self.window, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
        self.view = view;
        self.draw();
    }

    fn draw(&self) {
        if let Err(error) = self.present() {
            eprintln!("[sonor] could not draw the bar: {error:#}");
        }
    }

    /// Draws the bar at the bottom centre of the main screen.
    fn present(&self) -> Result<()> {
        // SAFETY: every pointer is to a local that outlives its call.
        unsafe {
            let monitor = MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY);
            let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            GetMonitorInfoW(monitor, &mut info).ok()?;
            let (mut dpi, mut dpi_y) = (96, 96);
            GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut dpi_y)?;
            let scale = dpi as f32 / 96.0;

            let picture = paint(&self.view, &self.levels, scale)?;
            let canvas = Canvas::new(picture.width, picture.height)?;
            canvas.pixels().copy_from_slice(&picture.pixels);
            let work = info.rcWork;
            let place = POINT {
                x: (work.left + work.right - picture.width) / 2,
                y: work.bottom - picture.height - (LIFT * scale).round() as i32,
            };
            let size = SIZE { cx: picture.width, cy: picture.height };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
                ..Default::default()
            };
            UpdateLayeredWindow(
                self.window,
                None,
                Some(&place),
                Some(&size),
                canvas.dc,
                Some(&POINT::default()),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            )?;
        }
        Ok(())
    }
}

/// Memory Windows can draw text into and copy to the screen.
struct Canvas {
    dc: HDC,
    bitmap: HBITMAP,
    before: HGDIOBJ,
    bits: *mut u32,
    len: usize,
}

impl Canvas {
    fn new(width: i32, height: i32) -> Result<Self> {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                // Negative: the first row is the top one.
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut::<c_void>();
        // SAFETY: `info` describes the bitmap, and `bits` receives its memory.
        unsafe {
            let dc = CreateCompatibleDC(None);
            let bitmap = match CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, None, 0) {
                Ok(bitmap) => bitmap,
                Err(error) => {
                    let _ = DeleteDC(dc);
                    return Err(error.into());
                }
            };
            let before = SelectObject(dc, bitmap);
            Ok(Self { dc, bitmap, before, bits: bits.cast(), len: (width * height) as usize })
        }
    }

    #[allow(clippy::mut_from_ref)] // Windows owns the memory. Each caller uses one slice at a time.
    fn pixels(&self) -> &mut [u32] {
        // SAFETY: `bits` holds `len` pixels until `drop`, and drawing into them has finished.
        unsafe {
            let _ = GdiFlush();
            std::slice::from_raw_parts_mut(self.bits, self.len)
        }
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        // SAFETY: all three were made in `new` and are used nowhere else.
        unsafe {
            SelectObject(self.dc, self.before);
            let _ = DeleteObject(self.bitmap);
            let _ = DeleteDC(self.dc);
        }
    }
}

/// How much of each pixel the words cover, 0 to 255.
struct Words {
    width: i32,
    height: i32,
    /// Pixels in one row of `cover`. The words may be narrower.
    stride: i32,
    cover: Vec<u8>,
}

fn write_words(words: &str, scale: f32) -> Result<Words> {
    let height = (HEIGHT * scale).round() as i32;
    let stride = ((MAX_WIDTH - 2.0 * SIDE) * scale).floor() as i32;
    let canvas = Canvas::new(stride, height)?;
    let mut font = LOGFONTW {
        lfHeight: -(TEXT * scale).round() as i32,
        lfWeight: 500,
        lfQuality: ANTIALIASED_QUALITY,
        ..Default::default()
    };
    for (to, from) in font.lfFaceName.iter_mut().zip("Segoe UI".encode_utf16()) {
        *to = from;
    }
    let mut utf16: Vec<u16> = words.encode_utf16().collect();
    let format = DT_SINGLELINE | DT_NOPREFIX;
    let mut size = RECT::default();
    // SAFETY: the font is selected only while it exists, and the text and rectangles are locals.
    unsafe {
        let font = CreateFontIndirectW(&font);
        let before = SelectObject(canvas.dc, font);
        SetBkMode(canvas.dc, TRANSPARENT);
        SetTextColor(canvas.dc, COLORREF(0xffffff));
        DrawTextW(canvas.dc, &mut utf16, &mut size, format | DT_CALCRECT);
        let mut area = RECT { left: 0, top: 0, right: stride, bottom: height };
        DrawTextW(canvas.dc, &mut utf16, &mut area, format | DT_VCENTER | DT_END_ELLIPSIS);
        SelectObject(canvas.dc, before);
        let _ = DeleteObject(font);
    }
    let cover = canvas.pixels().iter().map(|pixel| *pixel as u8).collect();
    Ok(Words { width: size.right.min(stride), height, stride, cover })
}

/// Colours are multiplied by their alpha, as Windows wants them: 0xAARRGGBB.
struct Picture {
    width: i32,
    height: i32,
    pixels: Vec<u32>,
}

impl Picture {
    fn new(width: i32, height: i32) -> Self {
        Self { width, height, pixels: vec![0; (width * height) as usize] }
    }

    fn put(&mut self, x: i32, y: i32, color: u32, alpha: f32) {
        if alpha <= 0.0 || x < 0 || y < 0 || x >= self.width || y >= self.height {
            return;
        }
        let pixel = &mut self.pixels[(y * self.width + x) as usize];
        let mix = |shift: u32, new: f32| {
            let old = (*pixel >> shift & 0xff) as f32;
            ((new * alpha + old * (1.0 - alpha)).round() as u32) << shift
        };
        let channel = |shift: u32| (color >> shift & 0xff) as f32;
        *pixel = mix(24, 255.0) | mix(16, channel(16)) | mix(8, channel(8)) | mix(0, channel(0));
    }

    /// A shape with round ends. `shade` turns the distance to its edge into an alpha; inside is negative.
    fn pill(&mut self, [left, top, width, height]: [f32; 4], color: u32, shade: impl Fn(f32) -> f32) {
        let radius = width.min(height) / 2.0;
        let (middle_x, middle_y) = (left + width / 2.0, top + height / 2.0);
        for y in top.floor() as i32..(top + height).ceil() as i32 {
            for x in left.floor() as i32..(left + width).ceil() as i32 {
                let beyond = |at: i32, middle: f32, size: f32| ((at as f32 + 0.5 - middle).abs() - size / 2.0 + radius).max(0.0);
                let distance = beyond(x, middle_x, width).hypot(beyond(y, middle_y, height)) - radius;
                self.put(x, y, color, shade(distance));
            }
        }
    }
}

fn covered(distance: f32) -> f32 {
    (0.5 - distance).clamp(0.0, 1.0)
}

fn paint(view: &BarView, levels: &[f32; BARS], scale: f32) -> Result<Picture> {
    let words = view.label().map(|label| write_words(&label, scale)).transpose()?;
    let px = |points: f32| (points * scale).round() as i32;
    let (width, height) = match (&words, view) {
        (Some(words), _) => (words.width + 2 * px(SIDE), px(HEIGHT)),
        (None, BarView::Listening) => (px(wave_width() + 2.0 * SIDE), px(HEIGHT)),
        (None, _) => (px(IDLE.0), px(IDLE.1)),
    };
    let mut picture = Picture::new(width, height);
    let shape = [0.0, 0.0, width as f32, height as f32];
    picture.pill(shape, FILL, |distance| 0.96 * covered(distance));
    // A thin light edge, so the bar is visible on a dark screen.
    picture.pill(shape, 0xffffff, |distance| 0.16 * (covered(distance) - covered(distance + scale)));

    if let Some(words) = words {
        for y in 0..words.height {
            for x in 0..words.width {
                let cover = words.cover[(y * words.stride + x) as usize];
                picture.put(x + px(SIDE), y, INK, f32::from(cover) / 255.0);
            }
        }
    } else if *view == BarView::Listening {
        let start = (width as f32 - wave_width() * scale) / 2.0;
        for (i, level) in levels.iter().enumerate() {
            let tall = (WAVE * level).max(THICK) * scale;
            let left = start + i as f32 * 2.0 * THICK * scale;
            picture.pill([left, (height as f32 - tall) / 2.0, THICK * scale, tall], LIVE, covered);
        }
    }
    Ok(picture)
}

const fn wave_width() -> f32 {
    (BARS * 2 - 1) as f32 * THICK
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEVELS: [f32; BARS] = [0.3, 0.7, 0.45, 0.9, 1.0, 0.6, 0.8, 0.35, 0.65, 0.4, 0.2];

    fn views() -> [(&'static str, BarView); 6] {
        let long = "Could not start the microphone because another app is using it right now, so nothing was recorded, sorry";
        [
            ("ready", BarView::Ready),
            ("listening", BarView::Listening),
            ("writing", BarView::Writing),
            ("done", BarView::Done(9)),
            ("problem", BarView::Problem("No microphone found. Plug one in and try again.".into())),
            ("long", BarView::Problem(long.into())),
        ]
    }

    #[test]
    fn every_state_has_the_right_size_and_clear_corners() {
        for scale in [1.0, 1.5, 2.0] {
            for (name, view) in views() {
                let picture = paint(&view, &LEVELS, scale).unwrap();
                let (width, height) = (picture.width as f32 / scale, picture.height as f32 / scale);
                match view {
                    BarView::Ready => assert!((width - IDLE.0).abs() < 1.0 && height < 6.0, "{name}"),
                    BarView::Listening => assert!((width - 64.0).abs() < 1.0, "{name} is {width} wide"),
                    _ => assert!(width > 50.0 && width <= MAX_WIDTH + 1.0, "{name} is {width} wide"),
                }
                // Clear pixels let a click through to the window below.
                assert!(picture.pixels[0] >> 24 < 128, "{name}: the corner is round");
                let middle = (picture.height / 2 * picture.width + picture.width / 2) as usize;
                assert!(picture.pixels[middle] >> 24 > 200, "{name}: the middle is solid");
            }
        }
    }

    #[test]
    fn the_words_are_drawn() {
        let picture = paint(&BarView::Done(9), &LEVELS, 1.5).unwrap();
        let light = picture.pixels.iter().filter(|pixel| **pixel & 0xff > 150).count();
        assert!(light > 40, "only {light} light pixels");
    }

    #[test]
    fn results_and_problems_stay_until_their_time_is_over() {
        assert_eq!(BarView::Listening.at_rest(), BarView::Ready);
        assert_eq!(BarView::Writing.at_rest(), BarView::Ready);
        assert_eq!(BarView::Done(3).at_rest(), BarView::Done(3));
        assert_eq!(BarView::Done(1).label().unwrap(), "1 word");
    }

    /// Writes pictures of the bar on a grey background to the folder in `SONOR_BAR_PICTURES`.
    #[test]
    #[ignore = "makes pictures to look at"]
    fn pictures() {
        let folder = std::path::PathBuf::from(std::env::var_os("SONOR_BAR_PICTURES").expect("a folder"));
        for (name, view) in views() {
            let picture = paint(&view, &LEVELS, 3.0).unwrap();
            let mut file = format!("P6 {} {} 255\n", picture.width, picture.height).into_bytes();
            for pixel in picture.pixels {
                let clear = 255 - (pixel >> 24);
                file.extend([16, 8, 0].map(|shift| ((pixel >> shift & 0xff) + clear * 0x80 / 255) as u8));
            }
            std::fs::write(folder.join(format!("{name}.ppm")), file).unwrap();
        }
    }
}
