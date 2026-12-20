//! 1:1 메신저 상대와 닮은 랭킹 아이디 경고 (TWeak 추가, 판정은 [`tw_core::lookalike`]).
//!
//! 기능 계약
//! - 채팅 로그 폴더 옆 `MsgerLog` 폴더를 [`INTERVAL`]마다 본다. 켠 뒤 처음 본 파일은 기준으로만 삼고,
//!   그 뒤 새로 생기거나 커진·바뀐 `.html` 파일만 읽는다(사용자 기록은 읽기만 한다).
//! - 파일에서 상대 아이디를 꺼내 내 서버(`userServer`) 에타 랭킹 자료와 견준다. 닮은 아이디가 있으면
//!   토스트와 알람 이력으로 알린다. 같은 상대는 앱을 켜 둔 동안 한 번만 알린다.
//! - 랭킹 자료가 없거나 폴더가 없으면 아무것도 하지 않는다. 이 PC 설정 [`ENABLED_KEY`]로 끈다(기본 켬).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use gpui_kit::App;
use serde_json::Value;
use tw_core::lookalike::{Likeness, messenger_partners};
use tw_core::tools::eta_ranking::Entry;

use crate::device_settings::DeviceSettings;

/// 메신저 폴더를 보는 간격
pub const INTERVAL: Duration = Duration::from_secs(3);
/// 켜기·끄기 (이 PC 설정)
pub const ENABLED_KEY: &str = "messengerLookalikeWarning";
/// 알람 이력 제목
pub const TITLE: &str = "닮은 아이디 경고";

/// 폴더에서 본 파일 (크기, 고친 시각).
#[derive(Default)]
pub struct Seen {
    dir: Option<PathBuf>,
    files: HashMap<PathBuf, (u64, Option<SystemTime>)>,
    warned: HashSet<String>,
}

impl Seen {
    /// 폴더 목록을 받아 지난번과 달라진 파일을 돌려준다. 폴더가 바뀌면(처음 포함) 기준만 잡는다.
    pub fn changed(
        &mut self,
        dir: &Path,
        listing: Vec<(PathBuf, u64, Option<SystemTime>)>,
    ) -> Vec<PathBuf> {
        let first = self.dir.as_deref() != Some(dir);
        if first {
            self.dir = Some(dir.to_path_buf());
            self.files.clear();
        }
        let mut out = Vec::new();
        for (path, len, modified) in listing {
            let before = self.files.insert(path.clone(), (len, modified));
            if !first && before != Some((len, modified)) {
                out.push(path);
            }
        }
        out
    }

    /// 이 상대를 처음 알리는지 (알린 것으로 적는다)
    pub fn first_warning(&mut self, partner: &str) -> bool {
        self.warned.insert(partner.to_string())
    }
}

/// 토스트·알람 이력 문구
pub fn warning_text(partner: &str, found: &[(Entry, Likeness)]) -> String {
    let names = found
        .iter()
        .map(|(e, k)| format!("{}({}위·{})", e.nickname, e.rank, k.label()))
        .collect::<Vec<_>>()
        .join(", ");
    format!("1:1 대화 상대 \"{partner}\"와 닮은 랭킹 아이디: {names}")
}

fn listing(dir: &Path) -> Vec<(PathBuf, u64, Option<SystemTime>)> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter(|e| {
            e.path()
                .extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("html"))
        })
        .filter_map(|e| {
            let meta = e.metadata().ok()?;
            Some((e.path(), meta.len(), meta.modified().ok()))
        })
        .collect()
}

/// 채팅 로그 폴더 옆의 메신저 폴더
pub fn messenger_dir(chat_log_dir: &Path) -> PathBuf {
    chat_log_dir
        .parent()
        .unwrap_or(chat_log_dir)
        .join("MsgerLog")
}

struct Watch(Seen);
impl gpui_kit::Global for Watch {}

/// 켤 때 부른다.
pub fn start(cx: &mut App) {
    cx.set_global(Watch(Seen::default()));
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(INTERVAL).await;
            cx.update(|cx| {
                tick(cx);
            });
        }
    })
    .detach();
}

/// 한 번 본다. 알린 상대 수.
pub fn tick(cx: &mut App) -> usize {
    if DeviceSettings::values(cx)
        .get(ENABLED_KEY)
        .and_then(Value::as_bool)
        == Some(false)
    {
        return 0;
    }
    let Some(dir) = crate::recording::current_log_dir(cx).map(|d| messenger_dir(&d)) else {
        return 0;
    };
    let changed = cx.global_mut::<Watch>().0.changed(&dir, listing(&dir));
    if changed.is_empty() {
        return 0;
    }
    let (Some(index), Some(server)) = (
        crate::eta_levels::index(cx),
        crate::recording::user_server(cx),
    ) else {
        return 0;
    };
    let mut warned = 0;
    for path in changed {
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        let (html, ..) = tw_store::chatlog::decode_chat_log_buffer(&bytes);
        for partner in messenger_partners(&html) {
            let found = index.lookalikes(server, &partner);
            if found.is_empty() || !cx.global_mut::<Watch>().0.first_warning(&partner) {
                continue;
            }
            let text = warning_text(&partner, &found);
            crate::recording::add_alarm_log("custom", TITLE, &text, cx);
            crate::alert_toast::show(tw_core::alert_toast::Request::message(text), cx);
            warned += 1;
        }
    }
    warned
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(nickname: &str, rank: usize) -> Entry {
        Entry {
            rank,
            character: "",
            nickname: nickname.into(),
            level: 100.,
            point: 0.,
        }
    }

    #[test]
    fn first_listing_is_only_a_baseline() {
        let mut seen = Seen::default();
        let dir = Path::new("C:/game/MsgerLog");
        let a = PathBuf::from("C:/game/MsgerLog/a.html");
        let b = PathBuf::from("C:/game/MsgerLog/b.html");
        assert!(seen.changed(dir, vec![(a.clone(), 10, None)]).is_empty());
        assert!(seen.changed(dir, vec![(a.clone(), 10, None)]).is_empty());
        // 커진 파일과 새 파일만
        assert_eq!(
            seen.changed(dir, vec![(a.clone(), 20, None), (b.clone(), 5, None)]),
            [a.clone(), b]
        );
        // 폴더가 바뀌면 다시 기준만
        assert!(
            seen.changed(Path::new("D:/MsgerLog"), vec![(a, 99, None)])
                .is_empty()
        );
    }

    #[test]
    fn warns_each_partner_once_with_rank_and_reason() {
        let mut seen = Seen::default();
        assert!(seen.first_warning("YuILin"));
        assert!(!seen.first_warning("YuILin"));
        let text = warning_text(
            "YuILin",
            &[
                (entry("YulLin", 3), Likeness::Confusable),
                (entry("YuILin1", 40), Likeness::OneEdit),
            ],
        );
        assert_eq!(
            text,
            "1:1 대화 상대 \"YuILin\"와 닮은 랭킹 아이디: YulLin(3위·헷갈리는 글자), YuILin1(40위·한 글자 차이)"
        );
        assert_eq!(
            messenger_dir(Path::new("C:/Nexon/TalesWeaver/ChatLog")),
            PathBuf::from("C:/Nexon/TalesWeaver/MsgerLog")
        );
    }
}
