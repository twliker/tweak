//! 기능 계약 — 소리 설정과 자동 실행 (기존 설정 창 "소리"·"앱 동작", `ipcHandlers.ts`의 커스텀 알림음, `autoStart.ts`)
//!
//! - 이 PC 설정이다. 게임이 꺼져도 알림 받기(`notifyWhenGameClosed`, 기본 꺼짐), 숙제 체크리스트 효과음 크기
//!   (`volumeContentsChecker`), 계산기·일지 기록 효과음 크기(`volumeCalculators`). 크기는 0~100, 기본 30(기존 기본 설정값).
//! - 음소거 단추는 크기를 0으로 두고 전 값을 기억한다. 0에서 다시 누르면 전 값(없으면 50)으로 돌린다.
//! - 커스텀 알림음은 `customSounds`의 `{name, file}` 목록이다. 파일은 데이터 폴더 `custom_sounds/`에
//!   `custom_<id>_<정리한 이름><확장자>`로 복사한다. mp3·wav·ogg·webm·m4a, 50MB 이하만 받는다.
//!   이름에는 영문·숫자·한글·`-`·`_`만 남기고 100자로 자른다. 보이는 이름은 원래 파일 이름(200자까지)이다.
//! - Windows 시작 때 실행(`autoLaunch`)은 현재 사용자 Run에 `TWeak` 이름으로 실행 파일 경로를 등록·해제한다.
//!   기존 앱처럼 값이 한 번도 정해지지 않았으면 등록을 건드리지 않는다.

use serde_json::{Map, Value, json};

pub const NOTIFY_WHEN_GAME_CLOSED_KEY: &str = "notifyWhenGameClosed";
pub const VOLUME_CONTENTS_KEY: &str = "volumeContentsChecker";
pub const VOLUME_CALCULATORS_KEY: &str = "volumeCalculators";
pub const CUSTOM_SOUNDS_KEY: &str = "customSounds";
pub const AUTO_LAUNCH_KEY: &str = "autoLaunch";
pub const DEFAULT_FEEDBACK_VOLUME: u8 = 30;
pub const UNMUTE_VOLUME: u8 = 50;
pub const CUSTOM_EXTENSIONS: [&str; 5] = ["mp3", "wav", "ogg", "webm", "m4a"];
pub const MAX_CUSTOM_SOUND_BYTES: u64 = 50 * 1024 * 1024;
pub const RUN_NAME: &str = "TWeak";

/// 효과음 크기 (0~100, 없으면 30)
pub fn volume(values: &Map<String, Value>, key: &str) -> u8 {
    values
        .get(key)
        .and_then(Value::as_f64)
        .map_or(DEFAULT_FEEDBACK_VOLUME, |v| v.clamp(0., 100.).round() as u8)
}

/// 음소거 단추: (새 크기, 기억할 전 크기)
pub fn toggle_mute(current: u8, previous: Option<u8>) -> (u8, Option<u8>) {
    if current > 0 {
        (0, Some(current))
    } else {
        (previous.filter(|p| *p > 0).unwrap_or(UNMUTE_VOLUME), None)
    }
}

pub fn notify_when_game_closed(values: &Map<String, Value>) -> bool {
    values
        .get(NOTIFY_WHEN_GAME_CLOSED_KEY)
        .and_then(Value::as_bool)
        == Some(true)
}

/// 자동 실행 설정 (정해진 적 없으면 `None`)
pub fn auto_launch(values: &Map<String, Value>) -> Option<bool> {
    values.get(AUTO_LAUNCH_KEY).and_then(Value::as_bool)
}

/// Run에 넣을 값
pub fn run_command(exe: &str) -> String {
    format!("\"{exe}\"")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CustomSound {
    pub name: String,
    pub file: String,
}

pub fn custom_sounds(values: &Map<String, Value>) -> Vec<CustomSound> {
    values
        .get(CUSTOM_SOUNDS_KEY)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|v| {
            Some(CustomSound {
                name: v.get("name")?.as_str()?.to_string(),
                file: v.get("file")?.as_str()?.to_string(),
            })
        })
        .collect()
}

pub fn custom_sounds_value(list: &[CustomSound]) -> Value {
    Value::Array(
        list.iter()
            .map(|s| json!({"name": s.name, "file": s.file}))
            .collect(),
    )
}

/// 받을 수 있는 파일인가 (확장자, 크기)
pub fn accept_custom_sound(ext: &str, size: u64) -> Result<(), String> {
    if !CUSTOM_EXTENSIONS.contains(&ext.to_lowercase().as_str()) {
        return Err("mp3·wav·ogg·webm·m4a 파일만 추가할 수 있습니다.".into());
    }
    if size == 0 || size > MAX_CUSTOM_SOUND_BYTES {
        return Err("50MB 이하의 소리 파일만 추가할 수 있습니다.".into());
    }
    Ok(())
}

fn keep_char(c: char) -> bool {
    c.is_ascii_alphanumeric()
        || c == '-'
        || c == '_'
        || ('가'..='힣').contains(&c)
        || ('ㄱ'..='ㅎ').contains(&c)
        || ('ㅏ'..='ㅣ').contains(&c)
}

/// 새 커스텀 알림음 (원래 파일 이름 앞부분·확장자, 겹치지 않는 표식)
pub fn new_custom_sound(stem: &str, ext: &str, id: &str) -> CustomSound {
    let clean: String = stem.chars().filter(|c| keep_char(*c)).take(100).collect();
    let clean = if clean.is_empty() {
        "sound".into()
    } else {
        clean
    };
    CustomSound {
        name: stem.chars().take(200).collect(),
        file: format!("custom_{id}_{clean}.{}", ext.to_lowercase()),
    }
}

/// 커스텀 알림음 파일 이름이 안전한가 (지울 때 데이터 폴더 밖으로 나가지 않게)
pub fn is_custom_file(file: &str) -> bool {
    file.starts_with("custom_")
        && !file.contains(['/', '\\', ':'])
        && !file.contains("..")
        && file.len() <= 500
}

/// 이름 바꾸기 (빈 이름은 무시)
pub fn rename(list: &mut [CustomSound], file: &str, name: &str) -> bool {
    let name = name.trim();
    match list.iter_mut().find(|s| s.file == file) {
        Some(s) if !name.is_empty() && s.name != name => {
            s.name = name.chars().take(200).collect();
            true
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn values(v: Value) -> Map<String, Value> {
        v.as_object().unwrap().clone()
    }

    #[test]
    fn volumes_mute_and_flags() {
        let v = values(
            json!({"volumeContentsChecker": 72.4, "volumeCalculators": 400, "notifyWhenGameClosed": true}),
        );
        assert_eq!(volume(&v, VOLUME_CONTENTS_KEY), 72);
        assert_eq!(volume(&v, VOLUME_CALCULATORS_KEY), 100);
        assert_eq!(volume(&Map::new(), VOLUME_CALCULATORS_KEY), 30);
        assert!(notify_when_game_closed(&v) && !notify_when_game_closed(&Map::new()));
        assert_eq!(toggle_mute(40, None), (0, Some(40)));
        assert_eq!(toggle_mute(0, Some(40)), (40, None));
        assert_eq!(toggle_mute(0, None), (50, None));
        assert_eq!(auto_launch(&Map::new()), None);
        assert_eq!(
            auto_launch(&values(json!({"autoLaunch": false}))),
            Some(false)
        );
        assert_eq!(run_command(r"C:\A B\TWeak.exe"), r#""C:\A B\TWeak.exe""#);
    }

    #[test]
    fn custom_sound_names_and_list() {
        let s = new_custom_sound("보스 알림!! (1)", "MP3", "abc");
        assert_eq!(s.file, "custom_abc_보스알림1.mp3");
        assert_eq!(s.name, "보스 알림!! (1)");
        assert_eq!(
            new_custom_sound("@@", "wav", "x").file,
            "custom_x_sound.wav"
        );
        assert!(accept_custom_sound("WAV", 10).is_ok());
        assert!(accept_custom_sound("exe", 10).is_err());
        assert!(accept_custom_sound("mp3", 0).is_err());
        assert!(accept_custom_sound("mp3", MAX_CUSTOM_SOUND_BYTES + 1).is_err());
        assert!(is_custom_file("custom_a_b.mp3"));
        for bad in ["orb.mp3", "custom_../x", r"custom_a\b", "custom_c:x"] {
            assert!(!is_custom_file(bad), "{bad}");
        }
        let v =
            values(json!({"customSounds": [{"name": "가", "file": "custom_1.mp3"}, {"bad": 1}]}));
        let mut list = custom_sounds(&v);
        assert_eq!(list.len(), 1);
        assert!(rename(&mut list, "custom_1.mp3", " 나 "));
        assert!(!rename(&mut list, "custom_1.mp3", "  "));
        assert!(!rename(&mut list, "custom_2.mp3", "다"));
        assert_eq!(
            custom_sounds_value(&list),
            json!([{"name": "나", "file": "custom_1.mp3"}])
        );
    }
}
