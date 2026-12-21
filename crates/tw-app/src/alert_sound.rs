//! 알림 소리 (기존 `index.html`의 `onPlaySound`와 `audio-playback.ts`).
//!
//! 기능 계약
//! - 기본 소리는 앱의 `assets/sound/`, `custom_`로 시작하는 사용자 소리는 데이터 폴더의 `custom_sounds/`에서 찾는다.
//!   파일이 없으면 기본 알림음(`orb.mp3`)을 울린다.
//! - 전체 음소거면 울리지 않고, 게임이 꺼져 있으면 "게임 종료 시에도 알림"이 켜져 있을 때만 울린다.
//! - 같은 소리는 0.8초 안에 다시 울리지 않고, 서로 다른 소리는 하나가 끝난 뒤 0.5초 쉬고 차례로 울린다.
//! - 전체 음소거(`masterMute`)·게임이 꺼져도 알림 받기(`notifyWhenGameClosed`)는 이 PC 설정을 따른다([`crate::launcher_board`]가 반영).
//! - 미리 듣기는 게임 상태·전체 음소거와 관계없이 울리고, 울리던 소리와 기다리던 소리를 버린다 (기존 `interruptAndPlay`).
//! - 효과음(숙제 체크·일지 기록 등)은 알림 소리와 따로 울려 서로 끊지 않는다. 전체 음소거면 울리지 않는다.
//! - 숙제·계산기 효과음 크기는 [`feedback_volume`]으로 이 PC 설정에서 읽는다.

use std::path::{Path, PathBuf};

use gpui_kit::{App, BorrowAppContext as _, Global};
use tw_core::sound_queue::{SoundQueue, SoundRequest, SoundThrottle, alert_sound_allowed};

use crate::assets::assets_dir;
use crate::game_model::GameModel;

/// 기본 알림음 (기존 `buffTimerSound` 기본값, 파일이 없을 때 대신 울린다)
pub const DEFAULT_SOUND: &str = "orb.mp3";

/// 실제로 소리를 내는 쪽. 테스트에서는 가짜로 바꾼다.
pub trait SoundOutput {
    fn play(&self, path: &Path, volume: u8) -> Result<(), String>;
    /// 알림 소리가 울리는 중인지 (효과음은 세지 않는다)
    fn playing(&self) -> bool;
    /// 알림 소리를 끊지 않고 겹쳐 울린다.
    fn play_effect(&self, path: &Path, volume: u8) -> Result<(), String>;
}

pub struct SystemSound;
impl SoundOutput for SystemSound {
    fn play(&self, path: &Path, volume: u8) -> Result<(), String> {
        tw_win32::play_sound(path, volume)
    }
    fn playing(&self) -> bool {
        tw_win32::sound_playing()
    }
    fn play_effect(&self, path: &Path, volume: u8) -> Result<(), String> {
        tw_win32::play_effect_sound(path, volume)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SoundSettings {
    pub master_mute: bool,
    pub notify_when_game_closed: bool,
}

pub struct AlertSound {
    output: Box<dyn SoundOutput>,
    assets: PathBuf,
    custom: PathBuf,
    queue: SoundQueue,
    throttle: SoundThrottle,
    pub settings: SoundSettings,
}
impl Global for AlertSound {}

impl AlertSound {
    pub fn new(output: Box<dyn SoundOutput>, assets: PathBuf, data_dir: &Path) -> Self {
        Self {
            output,
            assets,
            custom: data_dir.join("custom_sounds"),
            queue: SoundQueue::default(),
            throttle: SoundThrottle::default(),
            settings: SoundSettings::default(),
        }
    }

    pub fn init(data_dir: &Path, cx: &mut App) {
        cx.set_global(Self::new(Box::new(SystemSound), assets_dir(), data_dir));
    }

    /// 사용자 소리 폴더 (`custom_sounds/`)
    pub fn custom_dir(&self) -> &Path {
        &self.custom
    }

    /// 울릴 파일 경로 (기존 `tw-sound` 프로토콜). 이름에 폴더가 섞여 있어도 파일 이름만 쓴다.
    pub fn resolve(&self, file: &str) -> PathBuf {
        let name = Path::new(file)
            .file_name()
            .map(|n| n.to_owned())
            .unwrap_or_default();
        let dir = if file.starts_with("custom_") {
            self.custom.clone()
        } else {
            self.assets.join("sound")
        };
        let path = dir.join(name);
        if path.is_file() {
            path
        } else {
            self.assets.join("sound").join(DEFAULT_SOUND)
        }
    }

    /// 실제 알림 소리를 차례에 넣는다. 울리지 않기로 했으면 false.
    pub fn request(&mut self, sound: SoundRequest, game_on: bool, now: i64) -> bool {
        if sound.file.is_empty()
            || !alert_sound_allowed(
                self.settings.master_mute,
                game_on,
                self.settings.notify_when_game_closed,
            )
            || !self.throttle.should_play(&sound.file, now)
        {
            return false;
        }
        if let Some(next) = self.queue.enqueue(sound) {
            self.start(next);
        }
        true
    }

    /// 미리 듣기: 기다리던 알림 소리를 버리고 바로 울린다.
    pub fn preview(&mut self, sound: SoundRequest) {
        let sound = self.queue.interrupt(sound);
        self.start(sound);
    }

    /// 매 프레임: 앞 소리가 끝났으면 쉬었다가 다음을 울린다.
    pub fn pump(&mut self, now: i64) {
        let playing = self.output.playing();
        if let Some(next) = self.queue.poll(now, playing) {
            self.start(next);
        }
    }

    fn start(&self, sound: SoundRequest) {
        // 열지 못한 소리는 바로 끝난 것으로 보고 다음 프레임에 다음 소리로 넘어간다.
        if let Err(e) = self.output.play(&self.resolve(&sound.file), sound.volume) {
            eprintln!("[소리] {e}");
        }
    }
}

/// 실제 알림 소리 하나를 울린다 (게임 상태는 지금 게임 창으로 판단한다).
pub fn play(file: &str, volume: u8, cx: &mut App) -> bool {
    if !cx.has_global::<AlertSound>() {
        return false;
    }
    let game_on = GameModel::global(cx).read(cx).game.is_some();
    let now = crate::recording::now_ms();
    cx.update_global::<AlertSound, _>(|s, _| {
        s.request(
            SoundRequest {
                file: file.to_string(),
                volume,
            },
            game_on,
            now,
        )
    })
}

/// 소리 미리 듣기 (기존 `isPreview`). 게임 상태·전체 음소거와 관계없이 바로 울린다.
pub fn play_preview(file: &str, volume: u8, cx: &mut App) {
    if file.is_empty() || !cx.has_global::<AlertSound>() {
        return;
    }
    let sound = SoundRequest {
        file: file.to_string(),
        volume,
    };
    cx.update_global::<AlertSound, _>(|s, _| s.preview(sound));
}

/// 화면 조작 효과음 (숙제 체크 등). 게임 상태·차례와 관계없이 바로 울린다. 전체 음소거면 울리지 않는다.
pub fn play_feedback(file: &str, volume: u8, cx: &mut App) -> bool {
    if volume == 0 || !cx.has_global::<AlertSound>() {
        return false;
    }
    let s = cx.global::<AlertSound>();
    if s.settings.master_mute {
        return false;
    }
    if let Err(e) = s.output.play_effect(&s.resolve(file), volume) {
        eprintln!("[소리] {e}");
        return false;
    }
    true
}

/// 효과음 크기 (이 PC 설정 `volumeContentsChecker`·`volumeCalculators`, 기본 30)
pub fn feedback_volume(key: &str, cx: &App) -> u8 {
    tw_core::sound_settings::volume(&crate::device_settings::DeviceSettings::values(cx), key)
}

/// 울리는 중이거나 다음 소리를 기다리는지.
pub fn busy(cx: &App) -> bool {
    cx.try_global::<AlertSound>()
        .is_some_and(|s| s.queue.is_busy() || s.queue.pending() > 0)
}

pub fn pump(cx: &mut App) {
    if cx.has_global::<AlertSound>() {
        let now = crate::recording::now_ms();
        cx.update_global::<AlertSound, _>(|s, _| s.pump(now));
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use super::*;

    #[derive(Clone, Default)]
    struct Fake {
        played: Rc<RefCell<Vec<(PathBuf, u8)>>>,
        playing: Rc<RefCell<bool>>,
        effects: Rc<RefCell<Vec<PathBuf>>>,
    }
    impl SoundOutput for Fake {
        fn play(&self, path: &Path, volume: u8) -> Result<(), String> {
            self.played.borrow_mut().push((path.to_path_buf(), volume));
            *self.playing.borrow_mut() = true;
            Ok(())
        }
        fn playing(&self) -> bool {
            *self.playing.borrow()
        }
        fn play_effect(&self, path: &Path, _: u8) -> Result<(), String> {
            self.effects.borrow_mut().push(path.to_path_buf());
            Ok(())
        }
    }

    fn with_fake(fake: &Fake) -> AlertSound {
        let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets");
        AlertSound::new(Box::new(fake.clone()), assets, Path::new("없는 폴더"))
    }

    #[test]
    fn preview_ignores_mute_and_drops_waiting() {
        let fake = Fake::default();
        let mut s = with_fake(&fake);
        assert!(s.request(req("orb.mp3"), true, 0));
        assert!(s.request(req("m3.mp3"), true, 0));
        s.settings.master_mute = true;
        s.preview(req("voice_wow.wav"));
        assert_eq!(fake.played.borrow().len(), 2);
        assert_eq!(s.queue.pending(), 0);
        // 미리 듣기가 끝나도 기다리던 소리는 울리지 않는다
        *fake.playing.borrow_mut() = false;
        s.pump(1_000);
        s.pump(1_500);
        assert_eq!(fake.played.borrow().len(), 2);
    }

    #[gpui_kit::test]
    fn effects_play_beside_alerts(cx: &mut gpui_kit::TestAppContext) {
        let fake = Fake::default();
        let s = with_fake(&fake);
        cx.update(|cx| {
            cx.set_global(s);
            assert!(play_feedback("orb.mp3", 30, cx));
            assert!(fake.played.borrow().is_empty());
            assert_eq!(fake.effects.borrow().len(), 1);
            cx.global_mut::<AlertSound>().settings.master_mute = true;
            assert!(!play_feedback("orb.mp3", 30, cx));
            play_preview("orb.mp3", 30, cx);
            assert_eq!(fake.played.borrow().len(), 1);
        });
    }

    fn req(file: &str) -> SoundRequest {
        SoundRequest {
            file: file.into(),
            volume: 70,
        }
    }

    #[test]
    fn resolves_and_queues() {
        let data = std::env::temp_dir().join("tweak-alert-sound-test");
        let _ = std::fs::create_dir_all(data.join("custom_sounds"));
        std::fs::write(data.join("custom_sounds/custom_a.mp3"), b"x").unwrap();
        let fake = Fake::default();
        let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets");
        let mut s = AlertSound::new(Box::new(fake.clone()), assets.clone(), &data);
        let orb = assets.join("sound").join(DEFAULT_SOUND);
        assert_eq!(s.resolve("orb.mp3"), orb);
        assert_eq!(s.resolve("없음.mp3"), orb);
        assert_eq!(s.resolve("custom_없음.mp3"), orb);
        assert_eq!(
            s.resolve("custom_a.mp3"),
            data.join("custom_sounds/custom_a.mp3")
        );
        assert_eq!(s.resolve("../custom_a.mp3"), orb);

        // 게임이 꺼져 있으면 울리지 않는다
        assert!(!s.request(req("orb.mp3"), false, 0));
        assert!(s.request(req("orb.mp3"), true, 0));
        // 같은 소리 0.8초 제한
        assert!(!s.request(req("orb.mp3"), true, 500));
        assert!(s.request(req("m3.mp3"), true, 500));
        assert_eq!(fake.played.borrow().len(), 1);
        // 첫 소리가 끝나고 0.5초 뒤 다음 소리
        *fake.playing.borrow_mut() = false;
        s.pump(1_000);
        s.pump(1_400);
        assert_eq!(fake.played.borrow().len(), 1);
        s.pump(1_500);
        assert_eq!(fake.played.borrow()[1].0, assets.join("sound/m3.mp3"));
        s.settings.master_mute = true;
        assert!(!s.request(req("voice_wow.wav"), true, 5_000));
        let _ = std::fs::remove_dir_all(&data);
    }
}
