//! 전용 스레드 하나에서 WinEventHook과 전역 단축키를 받아 채널로 넘긴다.
//!
//! WINEVENT_OUTOFCONTEXT 콜백과 RegisterHotKey(hwnd 없음)의 WM_HOTKEY는 등록한 스레드의
//! 메시지 루프로 온다. 그래서 등록, 메시지 루프, 해제를 모두 같은 스레드에서 한다.
//! drop하면 훅과 단축키를 해제하므로 다시 시작해도 콜백이 중복되지 않는다.
//!
//! Windows 종료·로그오프는 최상위 창에만 알려 주므로 이 스레드에 보이지 않는 창을 하나 둔다
//! (기존 `query-session-end`·`session-end`). 끝낼 때는 앱이 저장을 마쳤다고 알릴 때까지(최대 5초) 기다린다.

use std::cell::RefCell;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use tw_core::{HotkeyAction, KeyChord};
use windows::Win32::Foundation::LRESULT;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, RegisterHotKey,
    UnregisterHotKey,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, RegisterClassW, WINDOW_EX_STYLE, WM_ENDSESSION,
    WM_QUERYENDSESSION, WNDCLASSW, WS_POPUP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, EVENT_OBJECT_LOCATIONCHANGE, EVENT_SYSTEM_FOREGROUND,
    EVENT_SYSTEM_MINIMIZEEND, EVENT_SYSTEM_MINIMIZESTART, GetMessageW, KillTimer, MSG,
    OBJID_WINDOW, PostThreadMessageW, SetTimer, TranslateMessage, WINEVENT_OUTOFCONTEXT,
    WINEVENT_SKIPOWNPROCESS, WM_APP, WM_HOTKEY, WM_QUIT, WM_TIMER,
};

/// 플랫폼 스레드가 보내는 이벤트. 창 값은 HWND다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlatformEvent {
    WindowMoved(u64),
    MinimizeStart(u64),
    MinimizeEnd(u64),
    Foreground(u64),
    Hotkey(HotkeyAction),
    /// 채팅 창 위에서 누른 Ctrl+F ([`PlatformEvents::set_chat_search_key`])
    ChatSearchKey,
    /// 다른 앱이 이미 같은 단축키를 쓰고 있어 등록하지 못함
    HotkeyUnavailable(HotkeyAction),
    /// 등록하지 못했던 단축키를 다시 시도해서 등록함
    HotkeyAvailable(HotkeyAction),
    /// Windows가 종료·로그오프해도 되는지 묻는다 (지금 상태를 저장해 둔다)
    SessionQuery,
    /// Windows가 곧 끝난다. 저장을 마치면 [`session_end_done`]을 부른다.
    SessionEnd,
}

/// 끝내기 전 저장을 마쳤는지 (종료 창이 기다린다)
static SESSION_DONE: (Mutex<bool>, std::sync::Condvar) =
    (Mutex::new(false), std::sync::Condvar::new());
/// 저장을 기다리는 최대 시간
const SESSION_WAIT: std::time::Duration = std::time::Duration::from_secs(5);

/// Windows 종료 전 저장을 마쳤다고 알린다.
pub fn session_end_done() {
    let (done, signal) = &SESSION_DONE;
    if let Ok(mut d) = done.lock() {
        *d = true;
        signal.notify_all();
    }
}

unsafe extern "system" fn session_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_QUERYENDSESSION => {
            send(PlatformEvent::SessionQuery);
            LRESULT(1)
        }
        WM_ENDSESSION if wparam.0 != 0 => {
            let (done, signal) = &SESSION_DONE;
            if let Ok(mut d) = done.lock() {
                *d = false;
            }
            send(PlatformEvent::SessionEnd);
            if let Ok(d) = done.lock() {
                let _ = signal.wait_timeout_while(d, SESSION_WAIT, |d| !*d);
            }
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

fn send(event: PlatformEvent) {
    SENDER.with(|s| {
        if let Some(tx) = s.borrow().as_ref() {
            tx.send(event);
        }
    });
}

/// 시험에서 종료 알림을 직접 보내려고 기억해 둔 창
#[cfg(test)]
static SESSION_HWND: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

/// 종료 알림을 받을 보이지 않는 최상위 창
fn session_window() -> Option<HWND> {
    let class = windows::core::w!("TWeakSessionWatch");
    // SAFETY: 이 스레드에서 만들고 이 스레드에서 없앤다.
    unsafe {
        let wc = WNDCLASSW {
            lpfnWndProc: Some(session_proc),
            lpszClassName: class,
            ..Default::default()
        };
        RegisterClassW(&wc);
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            class,
            windows::core::w!("TWeak"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            None,
            None,
        )
        .ok()
        .inspect(|_h| {
            #[cfg(test)]
            SESSION_HWND.store(_h.0 as isize, std::sync::atomic::Ordering::SeqCst);
        })
    }
}

fn chord_to_win32(chord: KeyChord) -> (HOT_KEY_MODIFIERS, u32) {
    let mut mods = MOD_NOREPEAT;
    if chord.ctrl {
        mods |= MOD_CONTROL;
    }
    if chord.shift {
        mods |= MOD_SHIFT;
    }
    if chord.alt {
        mods |= MOD_ALT;
    }
    // 영문 대문자·숫자의 가상 키 코드는 ASCII 값과 같다.
    (mods, chord.key.to_ascii_uppercase() as u32)
}

/// 등록에 실패한 단축키를 다시 시도하는 간격.
const HOTKEY_RETRY_MS: u32 = 3000;

fn try_register(index: usize, bindings: &[(HotkeyAction, KeyChord)]) -> bool {
    let (mods, vk) = chord_to_win32(bindings[index].1);
    unsafe { RegisterHotKey(None, index as i32 + 1, mods, vk) }.is_ok()
}

thread_local! {
    static SENDER: RefCell<Option<EventTx>> = const { RefCell::new(None) };
}

/// 이벤트가 오면 부를 함수 (받는 쪽 감시 루프를 바로 깨운다).
type Waker = Arc<Mutex<Option<Arc<dyn Fn() + Send + Sync>>>>;

/// 이벤트를 보내고 받는 쪽을 깨운다.
#[derive(Clone)]
struct EventTx {
    tx: Sender<PlatformEvent>,
    wake: Waker,
}

impl EventTx {
    fn send(&self, event: PlatformEvent) {
        if self.tx.send(event).is_err() {
            return;
        }
        let wake = self.wake.lock().ok().and_then(|w| w.clone());
        if let Some(wake) = wake {
            wake();
        }
    }
}

type PendingBindings = Arc<Mutex<Option<Vec<(HotkeyAction, KeyChord)>>>>;

/// 플랫폼 이벤트 스레드 핸들.
pub struct PlatformEvents {
    thread_id: u32,
    join: Option<JoinHandle<()>>,
    receiver: Receiver<PlatformEvent>,
    pending: PendingBindings,
    wake: Waker,
}

impl PlatformEvents {
    /// `bindings`의 단축키를 등록하고 창 이벤트 hook을 건다.
    pub fn start(bindings: Vec<(HotkeyAction, KeyChord)>) -> Self {
        let (tx, rx) = channel();
        let (id_tx, id_rx) = channel();
        let pending: PendingBindings = Arc::default();
        let thread_pending = pending.clone();
        let wake: Waker = Arc::default();
        let tx = EventTx {
            tx,
            wake: wake.clone(),
        };
        let join = std::thread::Builder::new()
            .name("tw-win32-events".into())
            .spawn(move || run(tx, id_tx, bindings, thread_pending))
            .expect("spawn win32 event thread");
        let thread_id = id_rx.recv().expect("event thread id");
        Self {
            thread_id,
            join: Some(join),
            receiver: rx,
            pending,
            wake,
        }
    }

    /// 이벤트가 쌓일 때마다 `wake`를 부른다 (이벤트 스레드에서). 받는 쪽이 정해진 간격을 기다리지 않고 바로 꺼내게 한다.
    pub fn set_waker(&self, wake: impl Fn() + Send + Sync + 'static) {
        if let Ok(mut w) = self.wake.lock() {
            *w = Some(Arc::new(wake));
        }
    }

    /// 단축키 목록을 바꾼다. 이전 단축키를 모두 해제하고 새 목록을 등록한다.
    /// 결과는 `HotkeyAvailable`/`HotkeyUnavailable` 이벤트로 온다.
    pub fn set_bindings(&self, bindings: Vec<(HotkeyAction, KeyChord)>) {
        if let Ok(mut pending) = self.pending.lock() {
            *pending = Some(bindings);
        }
        unsafe {
            let _ = PostThreadMessageW(self.thread_id, WM_REBIND, WPARAM(0), LPARAM(0));
        }
    }

    /// 채팅 검색 키(Ctrl+F)를 받거나 그만 받는다. 채팅 창은 키보드 포커스가 없어 마우스가 그 위에 있는 동안만 받는다.
    /// 다른 곳에서 이미 쓰는 키면 조용히 받지 않는다.
    pub fn set_chat_search_key(&self, on: bool) {
        unsafe {
            let _ = PostThreadMessageW(
                self.thread_id,
                WM_CHAT_SEARCH_KEY,
                WPARAM(on as usize),
                LPARAM(0),
            );
        }
    }

    /// 쌓인 이벤트를 모두 꺼낸다. 막히지 않는다.
    pub fn drain(&self) -> impl Iterator<Item = PlatformEvent> + '_ {
        self.receiver.try_iter()
    }
}

impl Drop for PlatformEvents {
    fn drop(&mut self) {
        unsafe {
            let _ = PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0));
        }
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

/// 등록한 단축키 목록. 단축키 id는 bindings의 순서(1부터)다.
///
/// 다른 앱(예: 기존 TW-Overlay)이 먼저 쓰고 있으면 등록에 실패한다. 그 앱이 꺼지면 재시작 없이
/// 쓸 수 있도록 실패한 단축키만 주기적으로 다시 등록한다(`retry`).
struct HotkeyTable {
    bindings: Vec<(HotkeyAction, KeyChord)>,
    registered: Vec<bool>,
}

impl HotkeyTable {
    fn new(bindings: Vec<(HotkeyAction, KeyChord)>, tx: &EventTx) -> Self {
        let registered: Vec<bool> = (0..bindings.len())
            .map(|i| try_register(i, &bindings))
            .collect();
        for (i, (action, _)) in bindings.iter().enumerate() {
            let event = if registered[i] {
                PlatformEvent::HotkeyAvailable(*action)
            } else {
                PlatformEvent::HotkeyUnavailable(*action)
            };
            tx.send(event);
        }
        Self {
            bindings,
            registered,
        }
    }

    fn action_for(&self, id: usize) -> Option<HotkeyAction> {
        self.bindings.get(id.wrapping_sub(1)).map(|(a, _)| *a)
    }

    fn retry(&mut self, tx: &EventTx) {
        for i in 0..self.bindings.len() {
            if !self.registered[i] && try_register(i, &self.bindings) {
                self.registered[i] = true;
                tx.send(PlatformEvent::HotkeyAvailable(self.bindings[i].0));
            }
        }
    }

    fn unregister_all(&mut self) {
        for (i, ok) in self.registered.iter_mut().enumerate() {
            if *ok {
                unsafe {
                    let _ = UnregisterHotKey(None, i as i32 + 1);
                }
                *ok = false;
            }
        }
    }
}

/// 단축키 목록을 바꾸라는 스레드 메시지. 새 목록은 `pending`에 담아 둔다.
const WM_REBIND: u32 = WM_APP + 1;
/// 채팅 검색 키를 받을지 바꾸라는 스레드 메시지 (wParam 1이면 받는다)
const WM_CHAT_SEARCH_KEY: u32 = WM_APP + 2;
/// 채팅 검색 키의 단축키 id. 설정 단축키 id(1부터)와 겹치지 않게 멀리 둔다.
const CHAT_SEARCH_ID: i32 = 1000;

fn set_chat_search(on: bool) {
    // SAFETY: 이 스레드의 단축키만 등록하고 푼다. 등록하지 않은 것을 풀면 실패할 뿐이다.
    unsafe {
        let _ = if on {
            let mods = MOD_CONTROL | MOD_NOREPEAT;
            RegisterHotKey(None, CHAT_SEARCH_ID, mods, 'F' as u32)
        } else {
            UnregisterHotKey(None, CHAT_SEARCH_ID)
        };
    }
}

fn run(
    tx: EventTx,
    id_tx: Sender<u32>,
    bindings: Vec<(HotkeyAction, KeyChord)>,
    pending: PendingBindings,
) {
    SENDER.with(|s| *s.borrow_mut() = Some(tx.clone()));
    let _ = id_tx.send(unsafe { GetCurrentThreadId() });

    // 위치·최소화는 우리 창 이벤트가 필요 없다. 전경 변경은 TWeak 창을 누른 경우도
    // z-order 판정(overlay-active)에 필요하므로 자기 프로세스 이벤트도 받는다.
    let skip_own = WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS;
    let hooks: Vec<HWINEVENTHOOK> = [
        (
            EVENT_OBJECT_LOCATIONCHANGE,
            EVENT_OBJECT_LOCATIONCHANGE,
            skip_own,
        ),
        (
            EVENT_SYSTEM_MINIMIZESTART,
            EVENT_SYSTEM_MINIMIZEEND,
            skip_own,
        ),
        (
            EVENT_SYSTEM_FOREGROUND,
            EVENT_SYSTEM_FOREGROUND,
            WINEVENT_OUTOFCONTEXT,
        ),
    ]
    .into_iter()
    .map(|(min, max, flags)| unsafe {
        SetWinEventHook(min, max, None, Some(win_event_proc), 0, 0, flags)
    })
    .filter(|h| !h.is_invalid())
    .collect();

    let session = session_window();
    let mut hotkeys = HotkeyTable::new(bindings, &tx);
    // hwnd 없는 타이머는 이 스레드의 메시지 큐로 WM_TIMER를 보낸다.
    let retry_timer = unsafe { SetTimer(None, 0, HOTKEY_RETRY_MS, None) };

    let mut msg = MSG::default();
    while unsafe { GetMessageW(&mut msg, None, 0, 0) }.as_bool() {
        match msg.message {
            WM_HOTKEY if msg.wParam.0 == CHAT_SEARCH_ID as usize => {
                tx.send(PlatformEvent::ChatSearchKey)
            }
            WM_CHAT_SEARCH_KEY => set_chat_search(msg.wParam.0 != 0),
            WM_HOTKEY => {
                if let Some(action) = hotkeys.action_for(msg.wParam.0) {
                    tx.send(PlatformEvent::Hotkey(action));
                }
            }
            WM_TIMER if msg.hwnd.is_invalid() => hotkeys.retry(&tx),
            WM_REBIND => {
                let next = pending.lock().ok().and_then(|mut p| p.take());
                if let Some(next) = next {
                    hotkeys.unregister_all();
                    hotkeys = HotkeyTable::new(next, &tx);
                }
            }
            _ => unsafe {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            },
        }
    }

    unsafe {
        let _ = KillTimer(None, retry_timer);
    }
    hotkeys.unregister_all();
    set_chat_search(false);
    if let Some(hwnd) = session {
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
    }
    for hook in hooks {
        unsafe {
            let _ = UnhookWinEvent(hook);
        }
    }
    SENDER.with(|s| *s.borrow_mut() = None);
}

unsafe extern "system" fn win_event_proc(
    _hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    id_object: i32,
    id_child: i32,
    _thread: u32,
    _time: u32,
) {
    if hwnd.is_invalid() || id_object != OBJID_WINDOW.0 || id_child != 0 {
        return;
    }
    let id = hwnd.0 as u64;
    let event = match event {
        EVENT_OBJECT_LOCATIONCHANGE => PlatformEvent::WindowMoved(id),
        EVENT_SYSTEM_MINIMIZESTART => PlatformEvent::MinimizeStart(id),
        EVENT_SYSTEM_MINIMIZEEND => PlatformEvent::MinimizeEnd(id),
        EVENT_SYSTEM_FOREGROUND => PlatformEvent::Foreground(id),
        _ => return,
    };
    SENDER.with(|s| {
        if let Some(tx) = s.borrow().as_ref() {
            tx.send(event);
        }
    });
}

#[cfg(test)]
mod session_tests {
    use super::*;
    use windows::Win32::UI::WindowsAndMessaging::SendMessageW;

    #[test]
    fn session_end_waits_for_the_app_to_save() {
        let events = PlatformEvents::start(Vec::new());
        let hwnd = (0..200)
            .find_map(|_| {
                let h = SESSION_HWND.load(std::sync::atomic::Ordering::SeqCst);
                if h == 0 {
                    std::thread::sleep(std::time::Duration::from_millis(10));
                    None
                } else {
                    Some(h)
                }
            })
            .expect("session window");
        let send = move |msg: u32, w: usize| {
            // SAFETY: 이 시험이 만든 창에만 보낸다.
            unsafe { SendMessageW(HWND(hwnd as *mut _), msg, Some(WPARAM(w)), Some(LPARAM(0))) }
        };
        assert_eq!(send(WM_QUERYENDSESSION, 0).0, 1);
        let wait = |want: PlatformEvent| {
            (0..200).any(|_| {
                let got = events.drain().any(|e| e == want);
                if !got {
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
                got
            })
        };
        assert!(wait(PlatformEvent::SessionQuery));
        // 끝낼 때는 저장을 마쳤다고 알릴 때까지 돌아오지 않는다.
        let started = std::time::Instant::now();
        let ender = std::thread::spawn(move || send(WM_ENDSESSION, 1));
        assert!(wait(PlatformEvent::SessionEnd));
        std::thread::sleep(std::time::Duration::from_millis(100));
        assert!(!ender.is_finished());
        session_end_done();
        ender.join().unwrap();
        assert!(started.elapsed() < SESSION_WAIT);
    }
}
