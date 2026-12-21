//! 알림 소리 재생 (WinRT `MediaPlayer`, Media Foundation). 기다리지 않고 재생하고, 끝났는지 물어볼 수 있다.
//! 알림 소리를 차례로 울리는 규칙은 `tw_core::sound_queue`가 맡으므로 한 번에 하나만 울린다.
//! 효과음은 따로 둔 재생기 몇 개를 돌려 써서 알림 소리나 앞 효과음을 끊지 않는다.
//!
//! MCI(`mciSendString`)는 일부 mp3(기존 앱의 기믹 알림음 4개)를 열지 못해서 쓰지 않는다.
//! 재생기는 COM이 준비된 UI 스레드에서만 쓴다.

use std::cell::RefCell;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use windows::Foundation::{TypedEventHandler, Uri};
use windows::Media::Core::MediaSource;
use windows::Media::Playback::{MediaPlaybackState, MediaPlayer};
use windows::Win32::Media::MediaFoundation::{
    MF_SOURCE_READER_FIRST_AUDIO_STREAM, MF_VERSION, MFCreateSourceReaderFromURL, MFSTARTUP_LITE,
    MFShutdown, MFStartup,
};
use windows::core::HSTRING;

struct Player {
    player: MediaPlayer,
    failed: Arc<AtomicBool>,
}

thread_local! {
    static PLAYER: RefCell<Option<Player>> = const { RefCell::new(None) };
    /// 효과음 재생기와 다음에 쓸 차례
    static EFFECTS: RefCell<(Vec<Player>, usize)> = const { RefCell::new((Vec::new(), 0)) };
}

/// 겹쳐 울리는 효과음 수
const EFFECT_PLAYERS: usize = 4;

fn err(e: windows::core::Error) -> String {
    e.message().to_string()
}

fn new_player() -> windows::core::Result<Player> {
    let player = MediaPlayer::new()?;
    // 시스템 미디어 컨트롤(볼륨 창의 "재생 중")에 나타나지 않게 한다.
    player.CommandManager()?.SetIsEnabled(false)?;
    let failed = Arc::new(AtomicBool::new(false));
    let flag = failed.clone();
    player.MediaFailed(&TypedEventHandler::new(move |_, _| {
        flag.store(true, Ordering::SeqCst);
        Ok(())
    }))?;
    Ok(Player { player, failed })
}

/// 절대 경로 (canonicalize가 붙이는 `\\?\`는 Media Foundation과 URI가 받지 못해서 뗀다).
fn absolute(path: &Path) -> Result<String, String> {
    if !path.is_file() {
        return Err(format!("소리 파일이 없습니다: {}", path.display()));
    }
    let full = std::fs::canonicalize(path).map_err(|e| e.to_string())?;
    let text = full.to_string_lossy();
    Ok(text.strip_prefix(r"\\?\").unwrap_or(&text).to_string())
}

fn media_uri(path: &Path) -> Result<Uri, String> {
    let full = absolute(path)?;
    Uri::CreateUri(&HSTRING::from(format!(
        "file:///{}",
        full.replace('\\', "/")
    )))
    .map_err(err)
}

impl Player {
    fn start(&self, uri: &Uri, volume: u8) -> Result<(), String> {
        self.failed.store(false, Ordering::SeqCst);
        self.player
            .SetSource(&MediaSource::CreateFromUri(uri).map_err(err)?)
            .map_err(err)?;
        self.player
            .SetVolume(f64::from(volume.min(100)) / 100.)
            .map_err(err)?;
        self.player.Play().map_err(err)
    }
}

/// 알림 소리와 겹쳐 효과음을 울린다. 겹친 효과음이 많으면 가장 오래된 것을 멈춘다.
pub fn play_effect_sound(path: &Path, volume: u8) -> Result<(), String> {
    let uri = media_uri(path)?;
    EFFECTS.with(|cell| {
        let (players, next) = &mut *cell.borrow_mut();
        if players.len() < EFFECT_PLAYERS {
            players.push(new_player().map_err(err)?);
            *next = players.len() - 1;
        }
        let player = &players[*next];
        *next = (*next + 1) % EFFECT_PLAYERS;
        player.start(&uri, volume)
    })
}

/// 앞 알림 소리를 멈추고 울린다. `volume`은 0~100(기존 설정 값).
pub fn play_sound(path: &Path, volume: u8) -> Result<(), String> {
    let uri = media_uri(path)?;
    PLAYER.with(|cell| {
        let mut slot = cell.borrow_mut();
        if slot.is_none() {
            *slot = Some(new_player().map_err(err)?);
        }
        slot.as_ref().expect("방금 만들었다").start(&uri, volume)
    })
}

/// 아직 울리는 중인지 (여는 중·버퍼링 포함, 열지 못했으면 false).
pub fn sound_playing() -> bool {
    PLAYER.with(|cell| {
        let slot = cell.borrow();
        let Some(p) = slot.as_ref() else {
            return false;
        };
        if p.failed.load(Ordering::SeqCst) {
            return false;
        }
        let state = p
            .player
            .PlaybackSession()
            .and_then(|s| s.PlaybackState())
            .unwrap_or(MediaPlaybackState::None);
        matches!(
            state,
            MediaPlaybackState::Opening
                | MediaPlaybackState::Buffering
                | MediaPlaybackState::Playing
        )
    })
}

/// 울리지 않고 첫 소리 조각까지 풀어 본다 (파일 형식 확인용). COM이 준비된 스레드에서 부른다.
pub fn probe_sound(path: &Path) -> Result<(), String> {
    let full = absolute(path)?;
    // SAFETY: Media Foundation 시작·종료를 짝지어 부르고, 읽기 객체는 그 사이에서만 쓴다.
    unsafe {
        MFStartup(MF_VERSION, MFSTARTUP_LITE).map_err(err)?;
        let result = (|| {
            let reader = MFCreateSourceReaderFromURL(&HSTRING::from(full), None).map_err(err)?;
            let (mut index, mut flags, mut time) = (0u32, 0u32, 0i64);
            let mut sample = None;
            reader
                .ReadSample(
                    MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32,
                    0,
                    Some(&mut index),
                    Some(&mut flags),
                    Some(&mut time),
                    Some(&mut sample),
                )
                .map_err(err)?;
            sample
                .map(|_| ())
                .ok_or_else(|| "소리 조각이 없습니다".to_string())
        })();
        let _ = MFShutdown();
        result
    }
}

/// 테스트·확인 도구용: 이 스레드에 COM을 준비한다.
pub fn init_com_for_tools() {
    use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
    // SAFETY: 같은 스레드에서 여러 번 불러도 된다(이미 준비됐으면 S_FALSE).
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_file() {
        init_com_for_tools();
        assert!(play_sound(Path::new("없는파일.mp3"), 70).is_err());
        assert!(play_effect_sound(Path::new("없는파일.mp3"), 70).is_err());
        assert!(probe_sound(Path::new("없는파일.mp3")).is_err());
        assert!(!sound_playing());
    }

    #[test]
    fn bundled_alert_sound_decodes() {
        init_com_for_tools();
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/sound");
        assert_eq!(probe_sound(&dir.join("orb.mp3")), Ok(()));
        assert_eq!(probe_sound(&dir.join("에코스_기믹_알림.mp3")), Ok(()));
        // 보스 패턴 음성 (`tw_core::mechanic_alert`의 파일 이름)
        for voice in [
            "설계자_레이저_패턴.mp3",
            "설계자_자리이동_패턴.mp3",
            "고이티아_패턴.mp3",
        ] {
            assert_eq!(probe_sound(&dir.join(voice)), Ok(()), "{voice}");
        }
    }
}
