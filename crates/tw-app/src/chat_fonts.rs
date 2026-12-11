//! 채팅 글꼴 (기존 `CHAT_FONTS`·`customChatFonts`): 키 → 화면 글꼴 이름. 사용자 글꼴 파일은 앱 시작 때와
//! 더할 때 글꼴 엔진에 올린다. 파일이 없거나 읽지 못하면 기본 글꼴로 보인다(설정 키는 그대로 둔다).

use std::borrow::Cow;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use gpui_kit::{App, Global, SharedString};
use tw_store::chat_fonts::{self, CustomFont};
use tw_store::chat_look::{CHAT_FONTS, is_custom_font_key};

#[derive(Default)]
pub struct ChatFontBook {
    data_dir: Option<PathBuf>,
    pub fonts: Vec<CustomFont>,
    /// 올린 사용자 글꼴의 글꼴 이름
    families: HashMap<String, SharedString>,
}

impl Global for ChatFontBook {}

impl ChatFontBook {
    pub fn init(data_dir: &Path, cx: &mut App) {
        let mut book = ChatFontBook {
            data_dir: Some(data_dir.to_path_buf()),
            fonts: chat_fonts::list(data_dir),
            ..Default::default()
        };
        for font in book.fonts.clone() {
            book.load(&font.id, cx);
        }
        cx.set_global(book);
    }

    fn load(&mut self, id: &str, cx: &App) -> bool {
        if self.families.contains_key(id) {
            return true;
        }
        let Some(dir) = &self.data_dir else {
            return false;
        };
        let Some(data) = chat_fonts::read(dir, id) else {
            return false;
        };
        let Some(family) = chat_fonts::family_name(&data) else {
            return false;
        };
        if cx.text_system().add_fonts(vec![Cow::Owned(data)]).is_err() {
            return false;
        }
        self.families.insert(id.to_string(), family.into());
        true
    }

    /// 파일을 더해 바로 쓸 수 있게 한다.
    pub fn import(source: &Path, cx: &mut App) -> Result<CustomFont, String> {
        let dir = cx
            .try_global::<Self>()
            .and_then(|b| b.data_dir.clone())
            .ok_or("글꼴 폴더를 찾지 못했습니다.")?;
        let font = chat_fonts::import(&dir, source)?;
        let mut book = cx.remove_global::<Self>();
        let ok = book.load(&font.id, cx);
        if ok && !book.fonts.iter().any(|f| f.id == font.id) {
            book.fonts.push(font.clone());
        }
        cx.set_global(book);
        if ok {
            Ok(font)
        } else {
            Err("이 글꼴을 읽을 수 없습니다. 다른 파일을 선택해 주세요.".into())
        }
    }

    /// 고를 수 있는 사용자 글꼴 (키, 이름).
    pub fn custom(cx: &App) -> Vec<(String, String)> {
        cx.try_global::<Self>()
            .map(|b| {
                b.fonts
                    .iter()
                    .map(|f| (f.id.clone(), f.label.clone()))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// 글꼴 키의 화면 이름. 기본 글꼴·없는 사용자 글꼴은 `None`(앱 기본 글꼴).
    pub fn family(key: &str, cx: &App) -> Option<SharedString> {
        if is_custom_font_key(key) {
            return cx.try_global::<Self>()?.families.get(key).cloned();
        }
        CHAT_FONTS
            .iter()
            .find(|(k, ..)| *k == key)
            .and_then(|(_, _, f)| f.map(SharedString::from))
    }

    /// 글꼴 키의 표시 이름.
    pub fn label(key: &str, cx: &App) -> String {
        if let Some((_, label, _)) = CHAT_FONTS.iter().find(|(k, ..)| *k == key) {
            return label.to_string();
        }
        cx.try_global::<Self>()
            .and_then(|b| {
                b.fonts
                    .iter()
                    .find(|f| f.id == key)
                    .map(|f| f.label.clone())
            })
            .unwrap_or_else(|| "이 PC에 없는 글꼴 (기본 글꼴로 표시)".into())
    }
}
