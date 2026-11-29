//! 전용 스레드 하나에서 WinEventHook과 전역 단축키를 받아 채널로 넘긴다.
//!
//! WINEVENT_OUTOFCONTEXT 콜백과 RegisterHotKey(hwnd 없음)의 WM_HOTKEY는 등록한 스레드의
//! 메시지 루프로 온다. 그래서 등록, 메시지 루프, 해제를 모두 같은 스레드에서 한다.
//! drop하면 훅과 단축키를 해제하므로 다시 시작해도 콜백이 중복되지 않는다.

use std::cell::RefCell;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::JoinHandle;

use tw_core::{HotkeyAction, KeyChord};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, RegisterHotKey,
    UnregisterHotKey,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, EVENT_OBJECT_LOCATIONCHANGE, EVENT_SYSTEM_FOREGROUND,
    EVENT_SYSTEM_MINIMIZEEND, EVENT_SYSTEM_MINIMIZESTART, GetMessageW, KillTimer, MSG,
    OBJID_WINDOW, PostThreadMessageW, SetTimer, TranslateMessage, WINEVENT_OUTOFCONTEXT,
    WINEVENT_SKIPOWNPROCESS, WM_HOTKEY, WM_QUIT, WM_TIMER,
};

/// 플랫폼 스레드가 보내는 이벤트. 창 값은 HWND다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlatformEvent {
    WindowMoved(u64),
    MinimizeStart(u64),
    MinimizeEnd(u64),
    Foreground(u64),
    Hotkey(HotkeyAction),
    /// 다른 앱이 이미 같은 단축키를 쓰고 있어 등록하지 못함
    HotkeyUnavailable(HotkeyAction),
    /// 등록하지 못했던 단축키를 다시 시도해서 등록함
    HotkeyAvailable(HotkeyAction),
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
    static SENDER: RefCell<Option<Sender<PlatformEvent>>> = const { RefCell::new(None) };
}

/// 플랫폼 이벤트 스레드 핸들.
pub struct PlatformEvents {
    thread_id: u32,
    join: Option<JoinHandle<()>>,
    receiver: Receiver<PlatformEvent>,
}

impl PlatformEvents {
    /// `bindings`의 단축키를 등록하고 창 이벤트 hook을 건다.
    pub fn start(bindings: Vec<(HotkeyAction, KeyChord)>) -> Self {
        let (tx, rx) = channel();
        let (id_tx, id_rx) = channel();
        let join = std::thread::Builder::new()
            .name("tw-win32-events".into())
            .spawn(move || run(tx, id_tx, bindings))
            .expect("spawn win32 event thread");
        let thread_id = id_rx.recv().expect("event thread id");
        Self {
            thread_id,
            join: Some(join),
            receiver: rx,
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

fn run(tx: Sender<PlatformEvent>, id_tx: Sender<u32>, bindings: Vec<(HotkeyAction, KeyChord)>) {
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

    // 단축키 id는 bindings의 순서(1부터)다. 다른 앱(예: 기존 TW-Overlay)이 먼저 쓰고 있으면
    // 등록에 실패한다. 그 앱이 꺼지면 재시작 없이 쓸 수 있도록 실패한 단축키만 주기적으로 다시 등록한다.
    let mut registered = vec![false; bindings.len()];
    for (index, (action, _)) in bindings.iter().enumerate() {
        registered[index] = try_register(index, &bindings);
        if !registered[index] {
            let _ = tx.send(PlatformEvent::HotkeyUnavailable(*action));
        }
    }
    // hwnd 없는 타이머는 이 스레드의 메시지 큐로 WM_TIMER를 보낸다.
    let retry_timer = unsafe { SetTimer(None, 0, HOTKEY_RETRY_MS, None) };

    let mut msg = MSG::default();
    while unsafe { GetMessageW(&mut msg, None, 0, 0) }.as_bool() {
        match msg.message {
            WM_HOTKEY => {
                let index = msg.wParam.0.wrapping_sub(1);
                if let Some((action, _)) = bindings.get(index) {
                    let _ = tx.send(PlatformEvent::Hotkey(*action));
                }
            }
            WM_TIMER if msg.hwnd.is_invalid() => {
                for (index, (action, _)) in bindings.iter().enumerate() {
                    if !registered[index] && try_register(index, &bindings) {
                        registered[index] = true;
                        let _ = tx.send(PlatformEvent::HotkeyAvailable(*action));
                    }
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
    for (index, ok) in registered.into_iter().enumerate() {
        if ok {
            unsafe {
                let _ = UnregisterHotKey(None, index as i32 + 1);
            }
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
            let _ = tx.send(event);
        }
    });
}
