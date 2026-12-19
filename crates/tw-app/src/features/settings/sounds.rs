//! 환경 설정 › 런처·소리 › 커스텀 알림음 관리 (기존 `select-custom-sound`·`delete-custom-sound`, `renderCustomSounds`).
//!
//! - "추가"로 소리 파일을 고르면 데이터 폴더 `custom_sounds/`에 새 이름으로 복사하고 이 PC 설정 `customSounds`에 더한다.
//!   다른 알림의 알림음 목록(지정 단어·필드보스·사기꾼 탐지 등)에 바로 나온다.
//! - 줄마다 미리듣기(음량 50), 이름 바꾸기(Enter·저장), 삭제(한 번 더 눌러 확인, 파일도 지운다).
//!   삭제한 소리를 쓰던 알림은 기본 알림음으로 울린다(기존 안내와 같다).

use crate::widgets::KeyClick as _;
use crate::widgets::NoMenu as _;
use std::path::{Path, PathBuf};

use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::sound_settings::{
    self, CUSTOM_EXTENSIONS, CUSTOM_SOUNDS_KEY, CustomSound, custom_sounds, custom_sounds_value,
};

use super::SettingsView;
use crate::alert_sound::AlertSound;
use crate::device_settings::DeviceSettings;
use crate::theme::{alpha, tw};
use crate::widgets::{TipExt as _, card, icon, note};

type Cx<'a> = Context<'a, SettingsView>;

fn custom_dir(cx: &App) -> Option<PathBuf> {
    cx.try_global::<AlertSound>()
        .map(|s| s.custom_dir().to_path_buf())
}

impl SettingsView {
    fn save_sounds(&mut self, list: &[CustomSound], cx: &mut Cx) -> bool {
        match DeviceSettings::set(cx, CUSTOM_SOUNDS_KEY, Some(custom_sounds_value(list))) {
            Ok(()) => true,
            Err(e) => {
                self.sound_message = Some((e.into(), true));
                false
            }
        }
    }

    pub fn pick_custom_sound(&mut self, window: &mut Window, cx: &mut Cx) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("알림 사운드 파일 추가".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(p) = paths.first().cloned()
            {
                let _ = this.update(cx, |this, cx| this.add_custom_sound(&p, cx));
            }
        })
        .detach();
    }

    /// 고른 파일을 복사해 목록에 더한다.
    pub fn add_custom_sound(&mut self, source: &Path, cx: &mut Cx) {
        // 기존 `'알림음을 추가하지 못했습니다.'`: 파일 오류는 운영체제 영어 문구 대신 이 글로 알린다.
        fn add_failed(e: std::io::Error) -> String {
            eprintln!("[설정] 커스텀 알림음 등록 실패: {e}");
            "알림음을 추가하지 못했습니다.".to_string()
        }
        let result = (|| {
            let ext = source
                .extension()
                .map(|e| e.to_string_lossy().into_owned())
                .unwrap_or_default();
            let size = std::fs::metadata(source)
                .ok()
                .filter(|m| m.is_file())
                .map_or(0, |m| m.len());
            sound_settings::accept_custom_sound(&ext, size)?;
            let dir = custom_dir(cx).ok_or("알림음 폴더를 찾지 못했습니다.")?;
            let stem = source
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            let id = format!("{:x}", crate::recording::now_ms());
            let sound = sound_settings::new_custom_sound(&stem, &ext, &id);
            std::fs::create_dir_all(&dir).map_err(add_failed)?;
            let dest = dir.join(&sound.file);
            if dest.exists() {
                return Err(
                    "같은 이름의 알림음이 있습니다. 잠시 뒤 다시 추가해 주세요.".to_string()
                );
            }
            std::fs::copy(source, &dest).map_err(add_failed)?;
            Ok((sound, dest))
        })();
        match result {
            Ok((sound, dest)) => {
                let mut list = custom_sounds(&DeviceSettings::values(cx));
                list.push(sound.clone());
                if self.save_sounds(&list, cx) {
                    self.sound_message = Some((
                        format!("‘{}’ 알림음을 추가했습니다.", sound.name).into(),
                        false,
                    ));
                } else {
                    let _ = std::fs::remove_file(dest);
                }
            }
            Err(e) => self.sound_message = Some((e.into(), true)),
        }
        cx.notify();
    }

    pub fn preview_custom_sound(&mut self, file: &str, cx: &mut Cx) {
        crate::alert_toast::preview(file, 50, "커스텀 알림음 미리보기", cx);
    }

    pub fn start_rename(&mut self, file: String, window: &mut Window, cx: &mut Cx) {
        let name = custom_sounds(&DeviceSettings::values(cx))
            .into_iter()
            .find(|s| s.file == file)
            .map(|s| s.name)
            .unwrap_or_default();
        let input = cx.new(|cx| {
            let mut s = InputState::new(window, cx).placeholder("알림음 이름 입력");
            s.set_value(name, window, cx);
            s
        });
        // 기존 이름 칸의 `change`: Enter나 칸을 벗어날 때 저장한다.
        cx.subscribe(&input, |this, _, e: &InputEvent, cx| {
            if matches!(e, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                this.finish_rename(cx);
            }
        })
        .detach();
        input.update(cx, |s, cx| s.focus(window, cx));
        self.sound_rename = Some((file, input));
        cx.notify();
    }

    pub fn finish_rename(&mut self, cx: &mut Cx) {
        let Some((file, input)) = self.sound_rename.take() else {
            return;
        };
        let name = input.read(cx).value().to_string();
        let mut list = custom_sounds(&DeviceSettings::values(cx));
        if sound_settings::rename(&mut list, &file, &name) {
            self.save_sounds(&list, cx);
        }
        cx.notify();
    }

    /// 첫 번째는 확인을 묻고, 두 번째에 지운다.
    pub fn delete_custom_sound(&mut self, file: String, cx: &mut Cx) {
        if self.sound_delete.as_deref() != Some(file.as_str()) {
            self.sound_delete = Some(file);
            // 기존 `confirm(...)` 문구를 보이고 한 번 더 누르면 지운다.
            self.sound_message = Some((
                "이 커스텀 알림음을 삭제하시겠습니까? 이 소리를 사용 중인 알람 설정은 기본 알림음으로 변경되거나 작동하지 않을 수 있습니다. (한 번 더 누르면 삭제)"
                    .into(),
                true,
            ));
            cx.notify();
            return;
        }
        self.sound_delete = None;
        let mut list = custom_sounds(&DeviceSettings::values(cx));
        list.retain(|s| s.file != file);
        if self.save_sounds(&list, cx) {
            if sound_settings::is_custom_file(&file)
                && let Some(dir) = custom_dir(cx)
            {
                let _ = std::fs::remove_file(dir.join(&file));
            }
            self.sound_message = Some(("알림음을 삭제했습니다.".into(), false));
        }
        cx.notify();
    }
}

pub fn custom_sounds_card(view: &SettingsView, cx: &mut Cx) -> Div {
    let list = custom_sounds(&DeviceSettings::values(cx));
    let rows = list.iter().enumerate().map(|(i, s)| {
        let file = s.file.clone();
        let renaming = view
            .sound_rename
            .as_ref()
            .filter(|(f, _)| *f == s.file)
            .map(|(_, input)| input.clone());
        let confirming = view.sound_delete.as_deref() == Some(s.file.as_str());
        let (f1, f2, f3) = (file.clone(), file.clone(), file.clone());
        // 기존 `createCustomSoundRow`: [미리듣기] [이름 칸] [삭제]
        let square = |id: (&'static str, usize), name: &'static str, color: u32, solid: bool| {
            let group = SharedString::from(format!("{}-{}", id.0, id.1));
            div()
                .id(id)
                .group(group.clone())
                .size(px(32.))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .rounded(px(8.))
                .border_1()
                .border_color(alpha(color, 0.3))
                .bg(if solid { rgb(color) } else { alpha(color, 0.1) })
                .cursor_pointer()
                .hover(move |s| s.bg(rgb(color)))
                .child(
                    icon(name, 16., if solid { tw::WHITE } else { color })
                        .group_hover(group, |s| s.text_color(rgb(tw::WHITE))),
                )
        };
        let name_box = |d: Div| {
            d.flex_1()
                .min_w_0()
                .rounded(px(12.))
                .bg(alpha(tw::BLACK, 0.4))
                .border_1()
                .text_size(px(14.))
                .text_color(rgb(tw::WHITE))
        };
        div()
            .id(("custom-sound", i))
            .flex()
            .items_center()
            .gap(px(12.))
            .p(px(12.))
            .rounded(px(12.))
            .bg(alpha(tw::WHITE, 0.05))
            .border_1()
            .border_color(alpha(tw::WHITE, 0.05))
            .hover(|s| s.bg(alpha(tw::WHITE, 0.08)))
            .child(
                square(("custom-sound-play", i), "play", tw::PURPLE_500, false)
                    .tip("미리듣기")
                    .key_click()
                    .on_click(cx.listener(move |this, _, _, cx| this.preview_custom_sound(&f1, cx)))
                    .test_support(),
            )
            .child(match renaming {
                Some(input) => name_box(div())
                    .border_color(rgb(tw::PURPLE_500))
                    .child(Input::new(&input).no_menu().appearance(false))
                    .into_any_element(),
                None => name_box(div())
                    .border_color(alpha(tw::WHITE, 0.1))
                    .id(("custom-sound-name", i))
                    .px(px(12.))
                    .py(px(6.))
                    .truncate()
                    .cursor_text()
                    .child(s.name.clone())
                    .key_click()
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.start_rename(f2.clone(), window, cx)
                    }))
                    .test_support()
                    .into_any_element(),
            })
            .child(
                square(
                    ("custom-sound-delete", i),
                    "trash-2",
                    tw::RED_500,
                    confirming,
                )
                .tip(if confirming {
                    "한 번 더 누르면 삭제합니다"
                } else {
                    "삭제"
                })
                .key_click()
                .on_click(
                    cx.listener(move |this, _, _, cx| this.delete_custom_sound(f3.clone(), cx)),
                )
                .test_support(),
            )
    });
    // 기존 머리: 제목·설명 왼쪽, "파일 선택 및 추가" 오른쪽, 아래 테두리
    card()
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.))
                .pb(px(16.))
                .border_b_1()
                .border_color(alpha(tw::WHITE, 0.05))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .min_w_0()
                        .child(super::section_label(
                            "music",
                            tw::PURPLE_400,
                            "커스텀 알림음 관리",
                        ))
                        .child(note(format!(
                            "원하는 오디오 파일(.mp3, .wav 등)을 추가하여 다른 알림음에 연동할 수 있습니다. 삭제한 소리를 쓰던 알림은 기본 알림음으로 울립니다. ({})",
                            CUSTOM_EXTENSIONS.join(", ")
                        ))),
                )
                .child(
                    div()
                        .id("custom-sound-add")
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(px(6.))
                        .px(px(12.))
                        .py(px(6.))
                        .rounded(px(12.))
                        .bg(rgb(tw::PURPLE_600))
                        .shadow(crate::theme::tinted_shadow(
                            crate::theme::Shadow::Lg,
                            tw::PURPLE_900,
                            0.2,
                        ))
                        .hover(|s| s.bg(rgb(tw::PURPLE_500)))
                        .cursor_pointer()
                        .text_size(px(12.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(tw::WHITE))
                        .child(icon("plus", 14., tw::WHITE))
                        .child("파일 선택 및 추가")
                        .key_click().on_click(cx.listener(|this, _, window, cx| this.pick_custom_sound(window, cx)))
                        .test_support(),
                ),
        )
        .when(list.is_empty(), |d| d.child(note("추가된 커스텀 알림음이 없습니다.")))
        .child(div().flex().flex_col().gap(px(12.)).children(rows))
        .when_some(view.sound_message.clone(), |d, (text, error)| {
            d.child(
                div()
                    .id("custom-sound-message")
                    .text_size(px(12.))
                    .text_color(rgb(if error { tw::RED_400 } else { tw::EMERALD_400 }))
                    .child(text)
                    .test_support(),
            )
        })
}
