//! 데스크톱 알림 (기존 `desktopNotification.ts`의 `showSupportedDesktopNotification`).
//!
//! 알림을 띄우는 방법은 바꿀 수 있게 trait으로 둔다. 앱은 트레이 아이콘 풍선 알림을 쓰고(Windows 10 이후 알림
//! 센터 토스트로 보인다), 테스트는 기록만 한다. 알림 방법이 없으면 아무것도 하지 않는다.
//!
//! 갤러리·거래 알림은 누르면 그 글을 연다(기존 `notification.on('click')`). 트레이 풍선은 한 번에 하나만
//! 보이므로 마지막 알림의 주소만 기억하고, 누르면 열고, 사라지거나 주소 없는 알림이 뜨면 잊는다.

use std::cell::RefCell;
use std::rc::Rc;

use gpui_kit::{App, Global};

pub trait DesktopNotifier {
    fn show(&self, title: &str, body: &str) -> Result<(), String>;
}

pub struct Notifier {
    notifier: Box<dyn DesktopNotifier>,
    /// 지금 보이는 알림을 누르면 할 일
    link: RefCell<Option<Click>>,
}

/// 알림을 누르면 할 일
#[derive(Clone)]
enum Click {
    Link(String),
    Action(Rc<dyn Fn(&mut App)>),
}
impl Global for Notifier {}

pub fn install(notifier: Box<dyn DesktopNotifier>, cx: &mut App) {
    cx.set_global(Notifier {
        notifier,
        link: RefCell::new(None),
    });
}

pub fn show(title: &str, body: &str, cx: &App) {
    show_link(title, body, None, cx);
}

/// 누르면 `link`를 여는 알림 (없으면 눌러도 아무것도 하지 않는다)
pub fn show_link(title: &str, body: &str, link: Option<&str>, cx: &App) {
    let Some(n) = cx.try_global::<Notifier>() else {
        return;
    };
    remember(n, title, body, link.map(|l| Click::Link(l.into())));
}

/// 누르면 `action`을 하는 알림 (기존 업데이트 알림: 누르면 환경 설정을 연다)
pub fn show_action(title: &str, body: &str, action: impl Fn(&mut App) + 'static, cx: &App) {
    let Some(n) = cx.try_global::<Notifier>() else {
        return;
    };
    remember(n, title, body, Some(Click::Action(Rc::new(action))));
}

fn remember(n: &Notifier, title: &str, body: &str, click: Option<Click>) {
    match n.notifier.show(title, body) {
        Ok(()) => *n.link.borrow_mut() = click,
        Err(e) => eprintln!("[알림] {e}"),
    }
}

/// 알림을 눌렀다: 기억한 주소를 열거나 할 일을 한다.
pub fn clicked(cx: &mut App) {
    let Some(click) = cx
        .try_global::<Notifier>()
        .and_then(|n| n.link.borrow_mut().take())
    else {
        return;
    };
    match click {
        Click::Link(link) => {
            if let Err(e) = crate::links::open_link(&link, cx) {
                eprintln!("[알림] 글을 열지 못했습니다: {e}");
            }
        }
        Click::Action(action) => action(cx),
    }
}

/// 알림이 사라졌다.
pub fn closed(cx: &App) {
    if let Some(n) = cx.try_global::<Notifier>() {
        n.link.borrow_mut().take();
    }
}

/// 어벤던로드 지역 10회 알림 문구 (기존과 같음)
pub fn abandoned_ten(region: &str) -> (&'static str, String) {
    (
        "어밴던로드 알림",
        format!("{region} 지역 10회 도달! 최고 효율 구간입니다."),
    )
}
