//! 사기꾼 탐지 GPUI 테스트 (임시 메신저 로그 폴더·기기 설정, 가짜 소리·AI·에타 랭킹. 실제 게임 로그·소리·네트워크를 쓰지 않는다).

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use gpui_kit::test::TestWindowExt;
use gpui_kit::{
    AnyWindowHandle, AppContext as _, BorrowAppContext as _, ElementId, Entity, TestAppContext,
};
use serde_json::json;
use tw_core::launcher::MenuAction;
use tw_core::scam::{
    DEBOUNCE_MS, ENABLED_KEY, LLM_DISABLED_KEY, MSGER_PATH_KEY, SCAM_LABEL, SUSPICIOUS_LABEL,
    Verdict,
};
use tw_core::tools::eta_ranking::{Record, Snapshot};

use super::{ID, ScamDetectorView};
use crate::alert_sound::{AlertSound, SoundOutput};
use crate::alert_toast::ToastBoard;
use crate::device_settings::DeviceSettings;
use crate::feature::FeatureRegistry;
use crate::features;
use crate::features::eta_ranking::{EtaData, EtaDataHandle};
use crate::launcher_board::{LauncherBoard, Target, menu_target};
use crate::recording;
use crate::scam_board::{self, ScamAnalyzer, ScamAnalyzerHandle, ScamBoard};
use crate::window_registry::WindowRegistry;

static NEXT: AtomicUsize = AtomicUsize::new(0);

struct Dir(PathBuf);
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[derive(Clone, Default)]
struct Sounds(Rc<RefCell<Vec<PathBuf>>>);
impl SoundOutput for Sounds {
    fn play(&self, path: &Path, _: u8) -> Result<(), String> {
        self.0.borrow_mut().push(path.to_path_buf());
        Ok(())
    }
    fn playing(&self) -> bool {
        false
    }
    fn play_effect(&self, path: &Path, volume: u8) -> Result<(), String> {
        self.play(path, volume)
    }
}

struct Eta;
impl EtaData for Eta {
    fn today(&self) -> String {
        "2026-12-10".into()
    }
    fn cached(&self) -> Option<Snapshot> {
        Some(Snapshot {
            collect_date: Some("2026-12-10".into()),
            records: vec![Record {
                server: 7,
                character_code: None,
                nickname: "룰러".into(),
                level: 312.0,
                essence: 0.0,
            }],
        })
    }
    fn download(&self) -> Result<String, String> {
        Err("쓰지 않음".into())
    }
    fn save(&self, _: &str) -> Result<(), String> {
        Ok(())
    }
}

/// 정해 둔 답을 돌려주는 AI
struct Ai {
    reply: Mutex<Result<String, String>>,
    asked: Mutex<Vec<String>>,
}
impl ScamAnalyzer for Ai {
    fn ready(&self) -> bool {
        true
    }
    fn analyze(
        &self,
        system: &str,
        user: &str,
        on_token: &mut dyn FnMut(&str),
    ) -> Result<String, String> {
        assert!(system.starts_with("[Role & Objective]"));
        self.asked.lock().unwrap().push(user.into());
        let reply = self.reply.lock().unwrap().clone();
        if let Ok(text) = &reply {
            // 받는 대로 흘려 보낸다 (조각 셋).
            let chars: Vec<char> = text.chars().collect();
            for part in chars.chunks(chars.len().div_ceil(3).max(1)) {
                on_token(&part.iter().collect::<String>());
            }
        }
        reply
    }
}

struct Setup {
    msger: PathBuf,
    sounds: Sounds,
    _dir: Dir,
}

fn setup(cx: &mut TestAppContext) -> Setup {
    let dir = std::env::temp_dir().join(format!(
        "tweak-scam-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let msger = dir.join("MsgerLog");
    std::fs::create_dir_all(&msger).unwrap();
    let sounds = Sounds::default();
    let (data, s, m) = (dir.clone(), sounds.clone(), msger.clone());
    cx.update(|cx| {
        gpui_kit::init(cx);
        recording::init_without_engine(cx);
        crate::game_model::GameModel::init(cx);
        WindowRegistry::init(cx);
        DeviceSettings::init(&data, cx);
        LauncherBoard::init(cx);
        let mut registry = FeatureRegistry::default();
        features::register_all(&mut registry);
        cx.set_global(registry);
        cx.set_global(EtaDataHandle(Arc::new(Eta)));
        let sound = AlertSound::new(
            Box::new(s),
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets"),
            &data,
        );
        cx.set_global(sound);
        ToastBoard::init(cx);
        DeviceSettings::set(cx, MSGER_PATH_KEY, Some(json!(m.to_string_lossy()))).unwrap();
        // 게임 없이도 알림음을 울린다 (이 PC 설정이 알림 소리에 반영된다).
        DeviceSettings::set(cx, "notifyWhenGameClosed", Some(json!(true))).unwrap();
        scam_board::init(false, cx);
    });
    Setup {
        msger,
        sounds,
        _dir: Dir(dir),
    }
}

fn line(color: &str, text: &str) -> String {
    format!(r#"<font color="white">[10시 1분 2초]</font><font color="{color}">{text}</font><br>"#)
}

fn write(path: &Path, lines: &[String]) {
    let text = lines.join("\n") + "\n";
    let (bytes, _, _) = encoding_rs::EUC_KR.encode(&text);
    std::fs::write(path, &bytes).unwrap();
}

fn append(path: &Path, lines: &[String]) {
    let mut bytes = std::fs::read(path).unwrap();
    let text = lines.join("\n") + "\n";
    let (more, _, _) = encoding_rs::EUC_KR.encode(&text);
    bytes.extend_from_slice(&more);
    std::fs::write(path, bytes).unwrap();
}

fn tick(cx: &mut TestAppContext, now: i64) {
    cx.update(|cx| scam_board::tick_at(now, cx));
    cx.run_until_parked();
}

fn board<T>(cx: &mut TestAppContext, f: impl Fn(&ScamBoard) -> T) -> T {
    cx.update(|cx| f(ScamBoard::try_global(cx).unwrap().read(cx)))
}

fn window(cx: &mut TestAppContext) -> Option<(AnyWindowHandle, Entity<ScamDetectorView>)> {
    let windows = cx.update(|cx| cx.windows());
    windows.into_iter().find_map(|h| {
        let root = h.downcast::<gpui_kit::base::Root>()?;
        root.update(cx, |root, _, _| {
            root.view().clone().downcast::<ScamDetectorView>().ok()
        })
        .ok()
        .flatten()
        .map(|v| (h, v))
    })
}

fn open(cx: &mut TestAppContext) -> AnyWindowHandle {
    cx.update(|cx| WindowRegistry::open(ID, cx)).unwrap();
    cx.run_until_parked();
    window(cx).expect("사기꾼 탐지 창").0
}

fn has(cx: &mut TestAppContext, h: AnyWindowHandle, id: impl Into<ElementId>) -> bool {
    let id = id.into();
    cx.update_window(h, |_, window, cx| {
        window.render_frame(cx);
        window.try_find(id).is_some()
    })
    .unwrap()
}

fn click(cx: &mut TestAppContext, h: AnyWindowHandle, id: impl Into<ElementId>) {
    let id = id.into();
    cx.update_window(h, |_, window, cx| {
        window.render_frame(cx);
        window.scroll(
            "main-scroll",
            gpui_kit::ScrollDelta::Pixels(gpui_kit::point(gpui_kit::px(0.), gpui_kit::px(5000.))),
            cx,
        );
        window.render_frame(cx);
        crate::widgets::testing::click(window, id, cx);
    })
    .unwrap();
    cx.run_until_parked();
}

/// 본문 가운데쯤(AI 모델 칸 아래)으로 내린 뒤 누른다
fn click_mid(cx: &mut TestAppContext, h: AnyWindowHandle, id: impl Into<ElementId>) {
    let id = id.into();
    cx.update_window(h, |_, window, cx| {
        window.render_frame(cx);
        window.scroll(
            "main-scroll",
            gpui_kit::ScrollDelta::Pixels(gpui_kit::point(gpui_kit::px(0.), gpui_kit::px(5000.))),
            cx,
        );
        window.scroll(
            "main-scroll",
            gpui_kit::ScrollDelta::Pixels(gpui_kit::point(gpui_kit::px(0.), gpui_kit::px(-400.))),
            cx,
        );
        window.render_frame(cx);
        crate::widgets::testing::click(window, id, cx);
    })
    .unwrap();
    cx.run_until_parked();
}

/// 본문을 아래로 내린 뒤 누른다 (설정·테스트 칸)
fn click_low(cx: &mut TestAppContext, h: AnyWindowHandle, id: impl Into<ElementId>) {
    let id = id.into();
    cx.update_window(h, |_, window, cx| {
        window.render_frame(cx);
        window.scroll(
            "main-scroll",
            gpui_kit::ScrollDelta::Pixels(gpui_kit::point(gpui_kit::px(0.), gpui_kit::px(-5000.))),
            cx,
        );
        window.render_frame(cx);
        window.click(id, cx);
    })
    .unwrap();
    cx.run_until_parked();
}

fn device(cx: &mut TestAppContext, key: &str) -> Option<serde_json::Value> {
    cx.update(|cx| DeviceSettings::get(cx, key))
}

fn toasts(cx: &mut TestAppContext) -> Vec<String> {
    cx.update(|cx| {
        ToastBoard::global(cx)
            .read(cx)
            .toasts
            .items
            .iter()
            .map(|t| t.request.label.clone())
            .collect()
    })
}

#[gpui_kit::test]
fn watches_new_conversations_without_ai(cx: &mut TestAppContext) {
    assert_eq!(
        menu_target(MenuAction::ToggleScamDetector),
        Target::Feature(ID)
    );
    let s = setup(cx);
    let old = s.msger.join("2026-12-01-old.html");
    write(&old, &[line("#ffffff", "옛사람: 예전 대화")]);
    let h = open(cx);
    assert!(has(cx, h, "ai-banner"), "AI 미설치 안내");
    // 꺼져 있으면 감시하지 않는다
    tick(cx, 1_000);
    assert!(board(cx, |b| b.watching.is_none()));

    click(cx, h, "scam-enabled");
    assert_eq!(device(cx, ENABLED_KEY), Some(json!(true)));
    assert_eq!(board(cx, |b| b.watching.clone()), Some(s.msger.clone()));
    tick(cx, 2_000);
    assert!(
        board(cx, |b| b.sessions.active.is_empty()),
        "있던 파일은 열지 않는다"
    );

    // 새 대화: 상대의 에타 레벨을 붙인다
    let chat = s.msger.join("2026-12-10-10-01-02-003.html");
    write(
        &chat,
        &[
            line("#ffffff", "룰러: 가중치 코드 확인해야 해요"),
            line("#c8ffc8", "나: 네?"),
        ],
    );
    tick(cx, 3_000);
    let messages = board(cx, |b| b.sessions.active[0].messages.clone());
    assert_eq!(messages.len(), 2);
    assert_eq!(messages[0].eta_level, Some(312.0));
    assert_eq!((messages[1].is_self, messages[1].eta_level), (true, None));
    assert!(has(cx, h, ("session", 0usize)));
    // 대화 로그는 기본으로 펼쳐 둔다 (기존 `<details open>`). 누르면 접힌다.
    assert!(has(cx, h, ("session-log", 0usize)));
    click(cx, h, ("toggle-log", 0usize));
    assert!(!has(cx, h, ("session-log", 0usize)));
    click(cx, h, ("toggle-log", 0usize));
    assert!(has(cx, h, ("session-log", 0usize)));

    // 조각난 줄은 끝날 때까지 기다린다
    let mut bytes = std::fs::read(&chat).unwrap();
    let (part, _, _) = encoding_rs::EUC_KR.encode(r##"<font color="#ffffff">룰러: 쪽지로"##);
    bytes.extend_from_slice(&part);
    std::fs::write(&chat, &bytes).unwrap();
    tick(cx, 4_000);
    assert_eq!(board(cx, |b| b.sessions.active[0].messages.len()), 2);
    append(&chat, &[" 보낼게요</font>".to_string()]);
    tick(cx, 5_000);
    assert_eq!(
        board(cx, |b| b.sessions.active[0].messages[2].content.clone()),
        "쪽지로 보낼게요"
    );

    // AI가 없으면 분석하지 않고, 종료 문구에 닫는다
    tick(cx, 5_000 + DEBOUNCE_MS);
    assert!(board(cx, |b| b.results.is_empty()));
    append(&chat, &[line("#c8c8ff", "상대방이 대화를 종료했습니다.")]);
    tick(cx, 9_000);
    assert!(board(cx, |b| b.sessions.active.is_empty()));
    assert!(s.sounds.0.borrow().is_empty());

    // 끄면 감시를 멈춘다
    click(cx, h, "scam-enabled");
    assert!(board(cx, |b| b.watching.is_none()));
}

#[gpui_kit::test]
fn test_cases_use_mock_verdicts_and_alert_once(cx: &mut TestAppContext) {
    let s = setup(cx);
    let h = open(cx);
    click(cx, h, "scam-enabled");
    click_low(cx, h, "test-scam_keyword");
    let path = board(cx, |b| b.sessions.active[0].path.clone());
    assert!(path.ends_with(".html") && Path::new(&path).starts_with(&s.msger));
    assert!(board(cx, |b| b.sessions.active[0].is_test));
    let now = recording::now_ms();
    tick(cx, now + 1_000);
    assert_eq!(board(cx, |b| b.sessions.active[0].messages.len()), 11);
    tick(cx, now + 1_000 + DEBOUNCE_MS);
    assert_eq!(board(cx, |b| b.results[0].analysis.verdict), Verdict::Scam);
    assert_eq!(
        board(cx, |b| b.sessions.active[0].last_verdict),
        Verdict::Scam
    );
    // 이름표 카드와 판정 카드 (기존 `sendAlert` + `scam-alert`)
    assert_eq!(toasts(cx), [SCAM_LABEL, tw_core::alert_toast::SCAM_TITLE]);
    assert_eq!(s.sounds.0.borrow().len(), 1);
    assert!(s.sounds.0.borrow()[0].ends_with("orb.mp3"));
    assert!(has(cx, h, ("result", 0usize)));

    // 즉시 분석: 같은 판정은 다시 알리지 않는다 (새 말이 없어도 분석한다)
    click(cx, h, ("analyze", 0usize));
    assert_eq!(board(cx, |b| b.results.len()), 2);
    assert_eq!(s.sounds.0.borrow().len(), 1);

    // 펼친 대화 로그를 접어 결과 칸이 보이게 한다.
    click(cx, h, ("toggle-log", 0usize));
    click(cx, h, "clear-results");
    assert!(board(cx, |b| b.results.is_empty()));
    click(cx, h, ("close-session", 0usize));
    assert!(board(cx, |b| b.sessions.active.is_empty()));
    assert!(Path::new(&path).is_file(), "대화 파일은 지우지 않는다");

    // 주의 판정과 소리 고르기
    click_low(cx, h, "sound-select");
    assert!(has(cx, h, "sound-select-popup"));
    click(cx, h, "sound-select-1");
    assert!(!has(cx, h, "sound-select-popup"));
    let chosen = device(cx, tw_core::scam::SOUND_KEY).unwrap();
    assert_ne!(chosen, json!("orb.mp3"));
    click_low(cx, h, "test-suspicious");
    let now = recording::now_ms();
    tick(cx, now + 1_000);
    tick(cx, now + 1_000 + DEBOUNCE_MS);
    let shown = toasts(cx);
    assert_eq!(
        &shown[shown.len() - 2..],
        [SUSPICIOUS_LABEL, tw_core::alert_toast::SUSPICIOUS_TITLE]
    );
    // 앞 소리가 끝난 뒤 차례로 울린다
    cx.update(|cx| {
        let t = recording::now_ms();
        for later in [t + 1_000, t + 5_000, t + 10_000] {
            cx.update_global::<AlertSound, _>(|a, _| a.pump(later));
        }
    });
    assert!(
        s.sounds.0.borrow()[1].ends_with(chosen.as_str().unwrap()),
        "{:?} {chosen}",
        s.sounds.0.borrow()
    );
}

#[gpui_kit::test]
fn ai_answers_are_parsed_and_failures_retry(cx: &mut TestAppContext) {
    let s = setup(cx);
    let ai = Arc::new(Ai {
        reply: Mutex::new(Err(String::new())),
        asked: Mutex::new(Vec::new()),
    });
    *ai.reply.lock().unwrap() = Err("서버 꺼짐".into());
    let a = ai.clone();
    cx.update(|cx| {
        cx.set_global(ScamAnalyzerHandle(a));
        DeviceSettings::set(cx, ENABLED_KEY, Some(json!(true))).unwrap();
    });
    tick(cx, 1_000);
    let chat = s.msger.join("2026-12-10-chat.html");
    write(&chat, &[line("#ffffff", "췌릴: 185레벨이에요")]);
    tick(cx, 2_000);
    assert!(window(cx).is_some(), "새 대화가 오면 창을 연다");
    let h = window(cx).unwrap().0;
    assert!(!has(cx, h, "ai-banner"));

    // 실패하면 새 말 수를 되돌린다
    tick(cx, 2_000 + DEBOUNCE_MS);
    assert_eq!(ai.asked.lock().unwrap().len(), 1);
    assert!(
        ai.asked.lock().unwrap()[0]
            .starts_with("[분석할 대화 내용]\n[10:01:02] 췌릴: 185레벨이에요")
    );
    assert_eq!(
        board(cx, |b| (
            b.sessions.active[0].new_since,
            b.sessions.active[0].analyzing
        )),
        (1, false)
    );
    assert!(board(cx, |b| b.results.is_empty()));
    // 받은 글이 없으면 판정 글 상자도 없다.
    assert!(!has(cx, h, ("scam-stream", 0usize)));

    *ai.reply.lock().unwrap() = Ok("1. 판정: 🟡주의\n2. 감지된 사기 유형:\n저레벨\n3. 분석 이유:\n에타 없음\n4. 행동 지침:\n레벨 확인\n5. 안내".into());
    tick(cx, 2_000 + tw_core::scam::ANALYSIS_INTERVAL_MS);
    let a = board(cx, |b| b.results[0].analysis.clone());
    assert_eq!(
        (a.verdict, a.detected_types.as_str(), a.guidance.as_str()),
        (Verdict::Suspicious, "저레벨", "레벨 확인")
    );
    assert_eq!(
        toasts(cx),
        [SUSPICIOUS_LABEL, tw_core::alert_toast::SUSPICIOUS_TITLE]
    );
    // 받은 판정 글을 그대로 흘려 보였고, 끝나면 커서 없이 남는다.
    let path = chat.to_string_lossy().to_string();
    assert_eq!(
        board(cx, |b| b.streams.get(&path).cloned()),
        Some(ai.reply.lock().unwrap().clone().unwrap())
    );
    assert!(has(cx, h, ("scam-stream", 0usize)));
    assert!(!has(cx, h, ("scam-cursor", 0usize)));
    // 받는 중에는 받은 만큼과 깜빡이는 커서
    let set = |cx: &mut TestAppContext, analyzing: bool, text: &str| {
        let (path, text) = (path.clone(), text.to_string());
        cx.update(|cx| {
            ScamBoard::try_global(cx).unwrap().update(cx, |b, _| {
                b.sessions.active[0].analyzing = analyzing;
                b.streams.insert(path, text);
            })
        });
    };
    set(cx, true, "1. 판정");
    assert!(has(cx, h, ("scam-stream", 0usize)));
    assert!(has(cx, h, ("scam-cursor", 0usize)));
    set(cx, false, "");
    assert!(!has(cx, h, ("scam-stream", 0usize)));

    // AI를 끄면 안내 띠, 분석하지 않는다
    click(cx, h, "scam-llm");
    assert_eq!(device(cx, LLM_DISABLED_KEY), Some(json!(true)));
    assert!(has(cx, h, "ai-banner"));
    append(&chat, &[line("#ffffff", "췌릴: 잠깐만요")]);
    tick(cx, 200_000);
    tick(cx, 200_000 + DEBOUNCE_MS);
    assert_eq!(ai.asked.lock().unwrap().len(), 2);
    // 10분 말이 없으면 닫는다
    tick(cx, 200_000 + tw_core::scam::INACTIVITY_TIMEOUT_MS);
    assert!(board(cx, |b| b.sessions.active.is_empty()));
}

#[gpui_kit::test]
fn model_download_replace_and_server_controls(cx: &mut TestAppContext) {
    use crate::scam_ai::tests::{FakeHost, finish_jobs, setup_gpui};
    use crate::scam_ai::{Job, ScamAi};

    let s = setup(cx);
    let data = s.msger.parent().unwrap().to_path_buf();
    let host = Arc::new(FakeHost {
        gpus: vec!["NVIDIA GeForce RTX 4070".into()],
        ..Default::default()
    });
    let web = setup_gpui(cx, &data, host.clone());
    let h = open(cx);
    assert!(has(cx, h, "ai-banner"));
    assert!(has(cx, h, "download-model"));
    assert!(!has(cx, h, "replace-binary"), "설치 전에는 교체가 없다");
    assert!(has(cx, h, "server-status") && !has(cx, h, "server-stop"));

    click(cx, h, "download-model");
    let job = cx.update(|cx| ScamAi::try_global(cx).unwrap().read(cx).job.clone());
    assert!(matches!(job, Some(Job::Downloading { .. })), "{job:?}");
    assert!(has(cx, h, "progress-pct") && !has(cx, h, "download-model"));
    finish_jobs(cx);
    assert_eq!(
        cx.update(|cx| scam_board::ai_state(cx)),
        scam_board::AiState::Ready
    );
    assert!(!has(cx, h, "ai-banner") && !has(cx, h, "download-model"));
    assert!(has(cx, h, "model-path") && has(cx, h, "gpu-info"));
    assert_eq!(
        device(cx, tw_core::scam_model::GPU_VARIANT_KEY),
        Some(json!("cuda-12.4"))
    );
    assert!(web.sent().iter().any(|r| r.url.ends_with("cudart.zip")));

    // 교체: Intel 고르기 → Vulkan
    assert!(has(cx, h, "gpu-badge"));
    click_mid(cx, h, "gpu-choice-intel");
    click_mid(cx, h, "replace-binary");
    finish_jobs(cx);
    assert!(has(cx, h, "binary-notice"));
    assert_eq!(
        device(cx, tw_core::scam_model::GPU_VARIANT_KEY),
        Some(json!("vulkan"))
    );

    // 판정하면 서버가 뜨고, 서버 종료로 끈다.
    web.reply(
        "/v1/chat/completions",
        200,
        "data: {\"choices\":[{\"delta\":{\"content\":\"1. 판정: 정상\"}}]}\n",
    );
    let server = cx.update(|cx| ScamAi::try_global(cx).unwrap().read(cx).server.clone());
    server.analyze("S", "U", &mut |_| {}).unwrap();
    assert!(has(cx, h, "server-pid") && has(cx, h, "server-stop"));
    click(cx, h, "server-stop");
    assert!(!server.status().running);
    assert!(!has(cx, h, "server-stop"));
}
