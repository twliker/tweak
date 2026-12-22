//! 실제 Win32 창으로 z-order 규칙을 확인한다 (기존 `runtime-zorder-windows-probe.ts`를 옮김).
//!
//! - 보이지 않는 별도 데스크톱에 가짜 게임·TWeak 창·다른 프로그램 창을 만들어 시험한다. 사용자 화면에는 아무것도
//!   나타나지 않고, 사용자가 쓰는 창의 포커스도 바꾸지 않는다.
//! - 앞 창(전경)은 시험이 정한다. 실제 전경을 바꾸려면 포커스를 빼앗아야 해서다.
//! - 창 순서 읽기·옮기기와 Topmost 계층은 실제 Windows가 처리한다. 창모드(테두리 있음)와 창모드 전체화면
//!   (테두리 없음) 두 가지로 돌린다.
#![cfg(windows)]

use std::sync::atomic::{AtomicU32, Ordering};

use tw_core::{InsertAfter, Rect, ZOrderController, ZOrderNative, ZOrderState};
use tw_win32::Win32ZOrder;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::System::StationsAndDesktops::{
    CloseDesktop, CreateDesktopW, DESKTOP_CONTROL_FLAGS, SetThreadDesktop,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GW_HWNDPREV, GWL_EXSTYLE, GetWindow,
    GetWindowLongPtrW, GetWindowRect, HWND_BOTTOM, HWND_TOP, HWND_TOPMOST, RegisterClassW,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetWindowPos, WINDOW_EX_STYLE, WINDOW_STYLE, WNDCLASSW,
    WS_CAPTION, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_OVERLAPPEDWINDOW, WS_POPUP, WS_VISIBLE,
};
use windows::core::{PCWSTR, w};

const GENERIC_ALL: u32 = 0x1000_0000;

unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(h, m, w, l) }
}

/// 이 시험 스레드만 쓰는 보이지 않는 데스크톱. 스레드가 끝날 때 창과 함께 정리한다.
fn hidden_desktop() -> windows::Win32::System::StationsAndDesktops::HDESK {
    static N: AtomicU32 = AtomicU32::new(0);
    let name: Vec<u16> = format!(
        "tweak-zorder-test-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::SeqCst)
    )
    .encode_utf16()
    .chain([0])
    .collect();
    // SAFETY: 새 데스크톱을 만들고 창을 하나도 만들지 않은 이 스레드를 옮긴다.
    unsafe {
        let desk = CreateDesktopW(
            PCWSTR(name.as_ptr()),
            PCWSTR::null(),
            None,
            DESKTOP_CONTROL_FLAGS(0),
            GENERIC_ALL,
            None,
        )
        .expect("시험용 데스크톱을 만들지 못했습니다");
        SetThreadDesktop(desk).expect("시험용 데스크톱으로 옮기지 못했습니다");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(proc),
            lpszClassName: w!("TWeakZOrderTest"),
            ..Default::default()
        };
        RegisterClassW(&wc);
        desk
    }
}

fn window(ex: WINDOW_EX_STYLE, style: WINDOW_STYLE, r: Rect) -> u64 {
    // SAFETY: 이 스레드의 시험 데스크톱에 창을 만든다.
    let h = unsafe {
        CreateWindowExW(
            ex,
            w!("TWeakZOrderTest"),
            w!("Talesweaver Z-Order Test"),
            style | WS_VISIBLE,
            r.x,
            r.y,
            r.width,
            r.height,
            None,
            None,
            None,
            None,
        )
    }
    .expect("시험 창을 만들지 못했습니다");
    h.0 as u64
}

fn hwnd(id: u64) -> HWND {
    HWND(id as *mut _)
}

/// 시험 준비용 직접 배치 (컨트롤러가 아닌 "사용자·다른 프로그램"이 바꾼 순서).
fn put_after(id: u64, after: HWND) {
    // SAFETY: 시험이 만든 창만 옮긴다.
    unsafe {
        SetWindowPos(
            hwnd(id),
            Some(after),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        )
        .unwrap();
    }
}

fn rect(id: u64) -> RECT {
    let mut r = RECT::default();
    // SAFETY: 읽기만 한다.
    unsafe { GetWindowRect(hwnd(id), &mut r) }.unwrap();
    r
}

fn topmost(id: u64) -> bool {
    // SAFETY: 읽기만 한다.
    let ex = unsafe { GetWindowLongPtrW(hwnd(id), GWL_EXSTYLE) };
    ex & WS_EX_TOPMOST.0 as isize != 0
}

fn above(id: u64) -> u64 {
    // SAFETY: 읽기만 한다.
    unsafe { GetWindow(hwnd(id), GW_HWNDPREV) }.map_or(0, |h| h.0 as u64)
}

/// `upper`가 `lower`보다 위에 있는지
fn is_above(upper: u64, lower: u64) -> bool {
    let mut cur = above(lower);
    while cur != 0 {
        if cur == upper {
            return true;
        }
        cur = above(cur);
    }
    false
}

/// 실제 Win32 읽기·쓰기를 쓰되 앞 창만 시험이 정한다. 쓰기 기록으로 "게임·다른 창에는 쓰지 않는다"를 확인한다.
struct Scripted {
    real: Win32ZOrder,
    foreground: u64,
    writes: Vec<u64>,
}

impl ZOrderNative for Scripted {
    fn foreground(&self) -> u64 {
        self.foreground
    }
    fn rect(&self, id: u64) -> Option<Rect> {
        self.real.rect(id)
    }
    fn window_above(&self, id: u64) -> u64 {
        self.real.window_above(id)
    }
    fn is_topmost(&self, id: u64) -> bool {
        self.real.is_topmost(id)
    }
    fn is_visible(&self, id: u64) -> bool {
        self.real.is_visible(id)
    }
    fn set_after(&mut self, id: u64, after: InsertAfter) -> bool {
        self.writes.push(id);
        self.real.set_after(id, after)
    }
}

struct Scene {
    game: u64,
    /// 위에서 아래 순서: HUD 둘과 Dock
    ours: [u64; 3],
    /// 게임 위에 떠 있던 다른 프로그램 (브라우저)
    external: u64,
    /// 다른 모니터에 있는 다른 프로그램
    other_monitor: u64,
    /// 작업 표시줄처럼 늘 맨 위인 창
    taskbar: u64,
    /// 게임과 TWeak 창 사이에 끼어 있는 숨은 창
    hidden: u64,
}

fn scene(borderless: bool) -> Scene {
    let screen = Rect::new(0, 0, 1600, 900);
    let game = if borderless {
        window(WINDOW_EX_STYLE(0), WS_POPUP, screen)
    } else {
        window(
            WINDOW_EX_STYLE(0),
            WS_OVERLAPPEDWINDOW,
            Rect::new(100, 60, 1300, 760),
        )
    };
    let tool = WS_EX_TOOLWINDOW;
    let ours = [
        window(tool, WS_POPUP, Rect::new(200, 200, 300, 120)),
        window(tool, WS_POPUP, Rect::new(220, 340, 300, 120)),
        window(tool, WS_POPUP, Rect::new(500, 780, 600, 60)),
    ];
    let hidden = window(tool, WS_POPUP, Rect::new(10, 10, 50, 50));
    // SAFETY: 시험 창을 숨긴다.
    unsafe {
        let _ = windows::Win32::UI::WindowsAndMessaging::ShowWindow(
            hwnd(hidden),
            windows::Win32::UI::WindowsAndMessaging::SW_HIDE,
        );
    }
    let external = window(
        WINDOW_EX_STYLE(0),
        WS_OVERLAPPEDWINDOW,
        Rect::new(400, 300, 700, 500),
    );
    let other_monitor = window(
        WINDOW_EX_STYLE(0),
        WS_OVERLAPPEDWINDOW,
        Rect::new(1700, 100, 600, 400),
    );
    let taskbar = window(
        WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
        WS_POPUP,
        Rect::new(0, 860, 1600, 40),
    );
    // 처음 순서(아래에서 위): TWeak 창들 < 숨은 창 < 게임 < 다른 프로그램들 < 작업 표시줄
    for id in ours.iter().rev().chain([&hidden]) {
        put_after(*id, HWND_BOTTOM);
    }
    put_after(game, HWND_TOP);
    put_after(hidden, HWND_TOP);
    put_after(game, HWND_TOP);
    put_after(other_monitor, HWND_TOP);
    put_after(external, HWND_TOP);
    put_after(taskbar, HWND_TOPMOST);
    if !borderless {
        // SAFETY: 읽기만 한다.
        let style = unsafe {
            GetWindowLongPtrW(
                hwnd(game),
                windows::Win32::UI::WindowsAndMessaging::GWL_STYLE,
            )
        };
        assert_ne!(
            style & WS_CAPTION.0 as isize,
            0,
            "창모드 게임에 제목 표시줄이 없습니다"
        );
    }
    Scene {
        game,
        ours,
        external,
        other_monitor,
        taskbar,
        hidden,
    }
}

fn controller(foreground: u64) -> ZOrderController<Scripted> {
    ZOrderController::new(Scripted {
        real: Win32ZOrder,
        foreground,
        writes: Vec::new(),
    })
}

fn set_foreground(c: &mut ZOrderController<Scripted>, id: u64) {
    // 포트의 앞 창만 바꾼다 (실제 포커스는 건드리지 않는다).
    c.native_mut().foreground = id;
}

/// TWeak 창들이 위에서 아래로 붙어 있는지 (사이의 숨은 창은 건너뛴다)
fn stacked(ours: &[u64]) -> bool {
    ours.windows(2).all(|p| {
        let mut cur = above(p[1]);
        // SAFETY: 읽기만 한다.
        while cur != 0
            && !unsafe { windows::Win32::UI::WindowsAndMessaging::IsWindowVisible(hwnd(cur)) }
                .as_bool()
        {
            cur = above(cur);
        }
        cur == p[0]
    })
}

fn visible_above(id: u64) -> u64 {
    let mut cur = above(id);
    // SAFETY: 읽기만 한다.
    while cur != 0
        && !unsafe { windows::Win32::UI::WindowsAndMessaging::IsWindowVisible(hwnd(cur)) }.as_bool()
    {
        cur = above(cur);
    }
    cur
}

fn run(borderless: bool) {
    let mode = if borderless {
        "창모드 전체화면"
    } else {
        "창모드"
    };
    let s = scene(borderless);
    let game_rect = rect(s.game);
    let lowest = s.ours[2];
    let mut c = controller(s.game);

    // 1. 게임이 앞에 있으면 TWeak 창만 Topmost로 올라가 게임 위에 순서대로 붙는다.
    assert_eq!(
        c.reconcile(s.game, &s.ours),
        ZOrderState::GameActive,
        "{mode}"
    );
    assert!(
        s.ours.iter().all(|&h| topmost(h)),
        "{mode}: 게임 활성 때 Topmost가 아님"
    );
    assert!(stacked(&s.ours), "{mode}: TWeak 창 순서가 틀림");
    assert!(
        is_above(lowest, s.game),
        "{mode}: TWeak 창이 게임 아래에 있음"
    );
    assert!(
        topmost(s.taskbar) && !topmost(s.game) && !topmost(s.external),
        "{mode}"
    );
    // 이미 맞으면 더 쓰지 않는다.
    let before = c.native().writes.len();
    c.reconcile(s.game, &s.ours);
    assert_eq!(
        c.native().writes.len(),
        before,
        "{mode}: 맞는 순서를 다시 고침"
    );

    // 2. TWeak 창이 앞이어도 같다.
    set_foreground(&mut c, s.ours[0]);
    assert_eq!(
        c.reconcile(s.game, &s.ours),
        ZOrderState::OverlayActive,
        "{mode}"
    );
    assert!(
        s.ours.iter().all(|&h| topmost(h)) && stacked(&s.ours),
        "{mode}"
    );

    // 3. 다른 프로그램이 앞에 오면 게임 바로 위로 내려가고, 그 프로그램은 TWeak 창보다 위에 남는다.
    set_foreground(&mut c, s.external);
    assert_eq!(
        c.reconcile(s.game, &s.ours),
        ZOrderState::ExternalGameMonitor,
        "{mode}"
    );
    assert!(
        s.ours.iter().all(|&h| !topmost(h)),
        "{mode}: Topmost가 남음"
    );
    assert!(stacked(&s.ours), "{mode}");
    assert_eq!(
        visible_above(s.game),
        lowest,
        "{mode}: 게임 바로 위가 TWeak 창이 아님"
    );
    assert!(
        is_above(s.external, s.ours[0]),
        "{mode}: 다른 프로그램이 TWeak 창 아래로 감"
    );
    assert!(
        is_above(s.other_monitor, s.ours[0]),
        "{mode}: 다른 모니터 창이 TWeak 창 아래로 감"
    );
    assert!(
        is_above(s.external, s.other_monitor),
        "{mode}: 다른 프로그램끼리 순서가 바뀜"
    );
    assert!(topmost(s.taskbar) && !topmost(s.external), "{mode}");

    // 4. 그 상태에서 누가 TWeak 창 하나를 게임 아래로 흩트려도 다시 맞춘다.
    put_after(s.ours[1], hwnd(s.game));
    assert!(!stacked(&s.ours));
    c.reconcile(s.game, &s.ours);
    assert!(
        stacked(&s.ours) && visible_above(s.game) == lowest,
        "{mode}: 흩어진 순서를 못 고침"
    );
    assert!(is_above(s.external, s.ours[0]), "{mode}");

    // 5. 다른 모니터의 프로그램이 앞이어도 똑같이 내린다 (모니터별 예외 없음).
    set_foreground(&mut c, s.other_monitor);
    assert_eq!(
        c.reconcile(s.game, &s.ours),
        ZOrderState::ExternalOtherMonitor,
        "{mode}"
    );
    assert!(
        s.ours.iter().all(|&h| !topmost(h)) && visible_above(s.game) == lowest,
        "{mode}"
    );

    // 6. 작업 표시줄이 앞이면(Topmost 창) 그 뒤에 넣지 않는다. 넣으면 TWeak 창도 Topmost가 된다.
    set_foreground(&mut c, s.game);
    c.reconcile(s.game, &s.ours);
    put_after(s.taskbar, HWND_TOPMOST);
    set_foreground(&mut c, s.taskbar);
    c.reconcile(s.game, &s.ours);
    assert!(
        s.ours.iter().all(|&h| !topmost(h)),
        "{mode}: 작업 표시줄의 Topmost가 옮음"
    );
    assert!(stacked(&s.ours) && is_above(lowest, s.game), "{mode}");

    // 7. 끝낼 때 Topmost를 모두 푼다.
    set_foreground(&mut c, s.game);
    c.reconcile(s.game, &s.ours);
    assert!(s.ours.iter().all(|&h| topmost(h)));
    c.release();
    assert!(
        s.ours.iter().all(|&h| !topmost(h)),
        "{mode}: 끝낸 뒤 Topmost가 남음"
    );

    // 게임·다른 창에는 한 번도 쓰지 않았고, 게임 자리·계층도 그대로다.
    let writes = &c.native().writes;
    assert!(
        writes.iter().all(|w| s.ours.contains(w)),
        "{mode}: TWeak 창이 아닌 창을 옮김"
    );
    let r = rect(s.game);
    assert_eq!(
        (r.left, r.top, r.right, r.bottom),
        (
            game_rect.left,
            game_rect.top,
            game_rect.right,
            game_rect.bottom
        ),
        "{mode}: 게임 창이 움직임"
    );
    assert!(!topmost(s.game), "{mode}: 게임 계층이 바뀜");
    assert!(!topmost(s.hidden));
    for id in [
        s.ours[0],
        s.ours[1],
        s.ours[2],
        s.external,
        s.other_monitor,
        s.taskbar,
        s.hidden,
        s.game,
    ] {
        // SAFETY: 시험이 만든 창을 없앤다.
        let _ = unsafe { DestroyWindow(hwnd(id)) };
    }
}

/// 게임이 Topmost이면(일부 전체화면) 다른 프로그램이 앞이어도 TWeak 창은 Topmost로 게임 바로 위에 남는다.
fn run_topmost_game() {
    let s = scene(true);
    put_after(s.game, HWND_TOPMOST);
    let mut c = controller(s.external);
    c.reconcile(s.game, &s.ours);
    assert!(
        s.ours.iter().all(|&h| topmost(h)),
        "게임이 Topmost인데 TWeak 창을 내림"
    );
    assert!(stacked(&s.ours) && visible_above(s.game) == s.ours[2]);
    assert!(c.native().writes.iter().all(|w| s.ours.contains(w)));
    for id in [
        s.ours[0],
        s.ours[1],
        s.ours[2],
        s.external,
        s.other_monitor,
        s.taskbar,
        s.hidden,
        s.game,
    ] {
        // SAFETY: 시험이 만든 창을 없앤다.
        let _ = unsafe { DestroyWindow(hwnd(id)) };
    }
}

/// 시험마다 새 스레드에서 보이지 않는 데스크톱으로 옮겨 돌린다.
fn on_hidden_desktop(f: fn()) {
    std::thread::spawn(move || {
        let desk = hidden_desktop();
        f();
        // SAFETY: 이 스레드의 창을 모두 없앤 뒤 닫는다. 실패해도 프로세스가 끝나면 정리된다.
        let _ = unsafe { CloseDesktop(desk) };
    })
    .join()
    .expect("시험 스레드가 실패했습니다");
}

#[test]
fn windowed_game_keeps_the_order_rules() {
    on_hidden_desktop(|| run(false));
}

#[test]
fn borderless_fullscreen_game_keeps_the_order_rules() {
    on_hidden_desktop(|| run(true));
}

#[test]
fn topmost_game_keeps_overlays_topmost() {
    on_hidden_desktop(run_topmost_game);
}

/// 다른 프로그램을 쓰다가 작업 표시줄에서 TWeak 창을 고르면 게임이 그 창 바로 뒤, 다른 프로그램 앞으로 온다.
fn run_app_picked(borderless: bool) {
    let s = scene(borderless);
    let mut c = controller(s.external);
    c.reconcile(s.game, &s.ours);
    assert!(is_above(s.external, s.game));
    let at = rect(s.game);

    // 앱과 같은 순서: 창 순서를 맞추고 게임을 올린다
    set_foreground(&mut c, s.ours[0]);
    assert_eq!(c.reconcile(s.game, &s.ours), ZOrderState::OverlayActive);
    assert!(tw_win32::raise_game(s.game));
    assert!(is_above(s.game, s.external) && is_above(s.game, s.other_monitor));
    assert!(s.ours.iter().all(|&h| is_above(h, s.game)) && stacked(&s.ours));
    assert!(!topmost(s.game), "게임이 늘 위 창이 되면 안 된다");
    assert_eq!(rect(s.game), at);
    // 다음 확인에서 순서를 또 바꾸지 않는다
    let writes = c.native().writes.len();
    c.reconcile(s.game, &s.ours);
    assert_eq!(c.native().writes.len(), writes);

    // 최소화한 게임은 올리지 않는다
    // SAFETY: 시험 창을 최소화한다.
    unsafe {
        let _ = windows::Win32::UI::WindowsAndMessaging::ShowWindow(
            hwnd(s.game),
            windows::Win32::UI::WindowsAndMessaging::SW_MINIMIZE,
        );
    }
    assert!(!tw_win32::raise_game(s.game));
}

#[test]
fn picking_an_app_window_brings_the_game_behind_it() {
    on_hidden_desktop(|| {
        run_app_picked(false);
        run_app_picked(true);
    });
}
