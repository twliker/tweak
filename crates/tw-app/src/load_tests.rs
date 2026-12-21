//! 부하 테스트 (기존 `npm run test:stress`의 세 검사를 옮김).
//!
//! 실제 기록 엔진·SQLite·채팅 로그 파일을 임시 폴더에 만들고, 게임이 쓰듯 로그 파일 끝에 줄을 붙인 뒤 앱의 1초 처리
//! (`recording::tick`·`chat_tick`)를 돌린다. 처리 한 번에 걸린 시간이 그동안 화면이 멈춘 시간이다.
//!
//! - 몰아치기: 사냥·채팅 폭주·레이드 보상 각 100줄, 섞어서 500줄. 경험치 합계와 처치 수가 정확해야 한다.
//! - 지속 유입: 10초 동안 1초에 120줄. 합계가 정확하고 채팅 이력이 탭마다 150줄을 넘지 않아야 한다.
//! - 프로필 수: 프로필 1·5·20·50개에서 SEED 120건이 모두 지금 프로필에 한 번씩 남고 대기열이 비어야 한다.
//!
//! 처리 시간은 화면에 찍어 두고, 한 번에 1초를 넘기면(멈춘 것으로 보이면) 실패로 본다. 디버그 빌드로 돌기 때문에
//! 실제 앱(릴리스)보다 훨씬 느리다. 실제 사용 중 수치는 `docs/performance-compare.md`에 있다.
//! 메모리가 오래 켜 둘 때 늘지 않는지는 테스트가 여럿 함께 도는 한 프로세스에서 잴 수 없어 따로 쟀다(같은 문서).

use std::path::PathBuf;
use std::time::{Duration, Instant};

use gpui_kit::TestAppContext;
use serde_json::json;
use tw_core::local_time::to_local;
use tw_core::{GameWindow, GameWindowId, Rect};

use crate::app_settings::AppSettings;
use crate::app_settings::memory::MemorySettings;
use crate::chat_board::{ChatBoard, ChatWindow};
use crate::device_settings::DeviceSettings;
use crate::game_model::GameModel;
use crate::recording::{self, RecordingModel, XpCommand};

/// 처리 한 번이 이보다 오래 걸리면 앱이 멈춘 것으로 본다.
const STALL: Duration = Duration::from_secs(1);

struct Temp(PathBuf);

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct Bench {
    _dir: Temp,
    log: PathBuf,
    profile: String,
    /// 처리 한 번에 걸린 시간들
    ticks: Vec<Duration>,
}

fn temp(name: &str) -> Temp {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("tw-load-{name}-{}-{nanos}", std::process::id()));
    std::fs::create_dir_all(dir.join("chat")).unwrap();
    Temp(dir)
}

/// 지금 시각의 로그 시각 글자 (`13시 5분 9초`)
fn clock() -> String {
    let t = to_local(recording::local(), recording::now_ms());
    format!("{}시 {}분 {}초", t.hour, t.minute, t.second)
}

fn line(color: &str, message: &str) -> String {
    format!(
        "<font size=\"2\" color=\"white\"> [ {}] </font> <font size=\"2\" color=\"{color}\">{message}</font></br>\r\n",
        clock()
    )
}

fn comma(n: i64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

const SYSTEM: &str = "#ff64ff";
const CLUB: &str = "#94ddfa";
const TEAM: &str = "#f7b73c";
const WHISPER: &str = "#64ff64";
const GENERAL: &str = "#ffffff";
const SHOUT: &str = "#c896c8";

fn bench(cx: &mut TestAppContext, name: &str) -> Bench {
    let dir = temp(name);
    let data = dir.0.clone();
    let chat_dir = data.join("chat");
    let profile = cx.update(|cx| {
        gpui_kit::init(cx);
        AppSettings::init(Box::new(MemorySettings::default()), cx);
        DeviceSettings::init(&data, cx);
        DeviceSettings::set(cx, "chatLogPath", Some(json!(chat_dir.to_string_lossy()))).unwrap();
        DeviceSettings::set(cx, "analyticsEnabled", Some(json!(false))).unwrap();
        GameModel::init(cx);
        GameModel::global(cx).update(cx, |m, _| {
            m.game = Some(GameWindow {
                id: GameWindowId(1),
                pid: 4242,
                bounds: Rect::new(0, 0, 1280, 960),
                minimized: false,
            })
        });
        recording::init(&data, cx);
        let id = RecordingModel::global(cx).read(cx).profiles[0].id.clone();
        let done = recording::with_engine(cx, |e| {
            e.rec
                .service
                .update(&id, Some("부하 검사용"), Some(7))
                .unwrap();
            e.rec.select(&id)
        })
        .expect("기록 엔진")
        .unwrap();
        assert!(done.success, "{:?}", done.error);
        id
    });
    let today = to_local(recording::local(), recording::now_ms());
    let log = chat_dir.join(format!(
        "TWChatLog_{}.html",
        today.date_key().replace('-', "_")
    ));
    std::fs::write(&log, "\u{feff}").unwrap();
    let mut b = Bench {
        _dir: dir,
        log,
        profile,
        ticks: Vec::new(),
    };
    // 로그 파일을 붙잡게 한 번 돌린다.
    b.tick(cx);
    b.ticks.clear();
    b
}

impl Bench {
    /// 앱의 1초 처리 한 번 (게임 상태·로그 확인·기록 → 채팅 창·HUD 반영)
    fn tick(&mut self, cx: &mut TestAppContext) {
        let start = Instant::now();
        cx.update(|cx| {
            recording::tick(true, cx);
            recording::chat_tick(cx);
        });
        let took = start.elapsed();
        cx.run_until_parked();
        self.ticks.push(took);
    }

    fn append(&self, lines: &[String]) {
        use std::io::Write as _;
        let mut f = std::fs::OpenOptions::new()
            .append(true)
            .open(&self.log)
            .unwrap();
        f.write_all(lines.concat().as_bytes()).unwrap();
    }

    /// 줄을 붙이고 다 읽을 때까지 처리한다 (로그 읽기는 처리 한 번에 다 끝나지 않을 수 있다).
    fn feed(
        &mut self,
        cx: &mut TestAppContext,
        lines: &[String],
        done: impl Fn(&mut TestAppContext) -> bool,
    ) {
        self.append(lines);
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            self.tick(cx);
            if done(cx) {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "20초 안에 로그를 다 처리하지 못했습니다"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn worst(&self) -> Duration {
        self.ticks.iter().copied().max().unwrap_or_default()
    }

    fn report(&mut self, name: &str, lines: usize, started: Instant) {
        let total = started.elapsed();
        let worst = self.worst();
        eprintln!(
            "[부하] {name}: {lines}줄 {:.0}ms, 처리 {}번, 가장 긴 처리 {:.1}ms, 초당 {:.0}줄",
            total.as_secs_f64() * 1000.,
            self.ticks.len(),
            worst.as_secs_f64() * 1000.,
            lines as f64 / total.as_secs_f64().max(0.001),
        );
        assert!(
            worst < STALL,
            "{name}: 처리 한 번에 {worst:?} 걸렸습니다 (멈춘 것으로 보임)"
        );
        self.ticks.clear();
    }
}

fn xp(cx: &mut TestAppContext) -> (i64, i64) {
    cx.update(|cx| {
        recording::with_engine(cx, |e| {
            let s = e.hud.update(|t, env| (t.xp_stats(env), Vec::new()));
            (s.total, s.kills)
        })
        .unwrap()
    })
}

fn start_xp(cx: &mut TestAppContext) {
    cx.update(|cx| {
        recording::xp_command(XpCommand::Reset, cx).unwrap();
        if !recording::xp_command(XpCommand::Toggle, cx).unwrap() {
            recording::xp_command(XpCommand::Toggle, cx).unwrap();
        }
    });
}

/// 기본 탭에 보이는 채팅 줄 수와 그중 `needle`이 든 줄 수
fn chat_rows(cx: &mut TestAppContext, needle: &str) -> (usize, usize) {
    cx.update(|cx| {
        let rows = ChatBoard::global(cx).read(cx).rows(ChatWindow::Main);
        let hits = rows
            .iter()
            .filter(|(r, _)| r.message.contains(needle))
            .count();
        (rows.len(), hits)
    })
}

fn tab_limit() -> usize {
    tw_core::chat_feed::HISTORY_LIMIT
}

/// 몰아치기 (기존 `stress-test-high-throughput`의 시나리오 1~4)
#[gpui_kit::test]
fn bursts_are_counted_exactly_without_stalling(cx: &mut TestAppContext) {
    let mut b = bench(cx, "burst");
    start_xp(cx);

    // 1. 사냥터 몰이: 경험치·마정석·SEED·ELSO·회복 100줄
    let mut lines = Vec::new();
    let (mut want_xp, mut want_kills) = (0i64, 0i64);
    for i in 0..100i64 {
        lines.push(match i % 10 {
            0..=3 => {
                let gain = 1_500_000 + i * 10_000;
                want_xp += gain;
                want_kills += 1;
                line(SYSTEM, &format!("경험치가 {} 올랐습니다.", comma(gain)))
            }
            4 | 5 => line(SYSTEM, "펫이 [하급 마정석]을(를) 주웠습니다."),
            6 | 7 => line(
                SYSTEM,
                &format!("펫이 [{}] SEED를 주웠습니다.", comma(12_500 + i * 100)),
            ),
            8 => line(SYSTEM, "[150] ELSO를 습득했습니다."),
            _ => line(SYSTEM, "체력이 [159994] 회복되었습니다."),
        });
    }
    let started = Instant::now();
    b.feed(cx, &lines, |cx| xp(cx).1 >= want_kills);
    b.report("사냥터 몰이", lines.len(), started);
    assert_eq!(xp(cx), (want_xp, want_kills), "경험치 합계·처치 수");

    // 2. 클럽·팀·귓속말·일반·외치기 폭주 100줄
    let mut lines = Vec::new();
    for i in 0..100 {
        lines.push(match i % 5 {
            0 => line(
                CLUB,
                &format!("클럽원_{i} : 클럽 던전 파티 모집합니다! [폭주{i}]"),
            ),
            1 => line(TEAM, &format!("팀원_{i} : 버프 걸어주세요~ [폭주{i}]")),
            2 => line(
                WHISPER,
                &format!("귓속말친구_{i} : 거래 가능한가요? [폭주{i}]"),
            ),
            3 => line(
                GENERAL,
                &format!("지나가는유저_{i} : 안녕하세요~ [폭주{i}]"),
            ),
            _ => line(
                SHOUT,
                &format!("외치기 : [12강 무기 팝니다 선제시] [판매자_{i}]"),
            ),
        });
    }
    let started = Instant::now();
    b.feed(cx, &lines, |cx| {
        chat_rows(cx, "[폭주99]").1 > 0 || chat_rows(cx, "판매자_99").1 > 0
    });
    b.report("채팅 폭주", lines.len(), started);
    let (rows, hits) = chat_rows(cx, "폭주");
    assert!(hits > 0, "채팅 창에 줄이 보이지 않습니다");
    assert!(
        rows <= tab_limit(),
        "채팅 이력이 {rows}줄 (한도 {})",
        tab_limit()
    );

    // 3. 레이드 클리어·세트 효과·버프·보상 상자·과제 100줄
    let mut lines = Vec::new();
    for i in 0..100 {
        lines.push(line(
            SYSTEM,
            match i % 5 {
                0 => "이클립스 보스전(에토스) 클리어 횟수: [1회/7회]",
                1 => "[머큐리얼 케이브 코어] 진화 4단계-6세트 효과가 발동되었습니다.",
                2 => "[ⓟ신속의 미학]: 모든 스킬의 중딜레이가 45% 감소합니다.",
                3 => "[이터널 플로어 보상 상자] 아이템을 획득하였습니다.",
                _ => "테일즈 패스 미션을 완료하였습니다 : 일일과제 1개 클리어",
            },
        ));
    }
    lines.push(line(SYSTEM, "경험치가 1 올랐습니다."));
    let before = xp(cx);
    let started = Instant::now();
    b.feed(cx, &lines, |cx| xp(cx).1 > before.1);
    b.report("레이드 보상", lines.len(), started);

    // 4. 모두 섞은 500줄
    let mut lines = Vec::new();
    let before = xp(cx);
    let (mut want_xp, mut want_kills) = (1i64 + before.0, before.1 + 1);
    for i in 0..500 {
        lines.push(match i % 6 {
            0 => {
                want_xp += 2_000_000;
                want_kills += 1;
                line(SYSTEM, "경험치가 2,000,000 올랐습니다.")
            }
            1 => line(CLUB, &format!("클럽원_{i} : 연속 메시지 테스트입니다 {i}")),
            2 => line(SHOUT, &format!("외치기 : [아이템 급처] [외치기유저_{i}]")),
            3 => line(SYSTEM, "펫이 [50,000] SEED를 주웠습니다."),
            4 => line(SYSTEM, "[경험의 정수] 아이템을 1개 획득하였습니다."),
            _ => line(SYSTEM, "체력이 [159994] 회복되었습니다."),
        });
    }
    lines.push(line(SYSTEM, "경험치가 1 올랐습니다."));
    let started = Instant::now();
    b.feed(cx, &lines, |cx| xp(cx).1 >= want_kills);
    b.report("섞은 500줄", lines.len(), started);
    assert_eq!(
        xp(cx),
        (want_xp, want_kills),
        "섞은 500줄의 경험치 합계·처치 수"
    );
    let (rows, _) = chat_rows(cx, "");
    assert!(
        rows <= tab_limit(),
        "채팅 이력이 {rows}줄 (한도 {})",
        tab_limit()
    );
    let _ = &b.profile;
}

/// 지속 유입: 10초 동안 1초에 120줄 (기존 `stress-test-sustained`)
#[gpui_kit::test]
fn sustained_flow_stays_exact_and_bounded(cx: &mut TestAppContext) {
    let mut b = bench(cx, "sustained");
    start_xp(cx);
    let (mut want_xp, mut want_kills, mut sent) = (0i64, 0i64, 0usize);
    let started = Instant::now();
    for sec in 1..=10 {
        let second = Instant::now();
        let mut lines = Vec::new();
        for i in 0..120i64 {
            sent += 1;
            lines.push(match i % 10 {
                0..=3 => {
                    let gain = 1_250_000 + i * 5_000;
                    want_xp += gain;
                    want_kills += 1;
                    line(SYSTEM, &format!("경험치가 {} 올랐습니다.", comma(gain)))
                }
                4 => line(
                    SYSTEM,
                    &format!("펫이 [{}] SEED를 주웠습니다.", comma(15_000 + i * 200)),
                ),
                5 => line(
                    CLUB,
                    &format!("열혈사냥꾼 : 몬스터 리젠 빠르네요! [{sent}]"),
                ),
                6 => line(TEAM, &format!("파티원_1 : 중앙으로 몰아주세요 [{sent}]")),
                7 => line(
                    SHOUT,
                    &format!("외치기 : [사냥 파티 구합니다] [유저_{}]", i % 10),
                ),
                8 => line(
                    SYSTEM,
                    "[머큐리얼 케이브 코어] 진화 4단계-6세트 효과가 발동되었습니다.",
                ),
                _ => line(SYSTEM, "체력이 [159994] 회복되었습니다."),
            });
        }
        let kills = want_kills;
        b.feed(cx, &lines, |cx| xp(cx).1 >= kills);
        let worst = b.worst();
        eprintln!(
            "[부하] 지속 {sec:>2}초: 120줄 {:.0}ms, 지금까지 가장 긴 처리 {:.1}ms",
            second.elapsed().as_secs_f64() * 1000.,
            worst.as_secs_f64() * 1000.
        );
        if let Some(rest) = Duration::from_secs(1).checked_sub(second.elapsed()) {
            std::thread::sleep(rest);
        }
    }
    b.report("지속 유입 10초", sent, started);
    assert_eq!(
        xp(cx),
        (want_xp, want_kills),
        "지속 유입 중 경험치 합계·처치 수"
    );
    let (rows, hits) = chat_rows(cx, "중앙으로 몰아주세요");
    assert!(hits > 0, "채팅 창에 줄이 보이지 않습니다");
    assert!(
        rows <= tab_limit(),
        "채팅 이력이 {rows}줄 (한도 {})",
        tab_limit()
    );
    // 처리한 이벤트가 엔진에 쌓여 있지 않다.
    assert_eq!(pending(cx), 0, "기록 대기열이 남았습니다");
}

/// 프로필을 정하지 못해 미뤄 둔 기록 수
fn pending(cx: &mut TestAppContext) -> usize {
    cx.update(|cx| recording::read_engine(cx, |e| e.store.pending(None).unwrap().len()).unwrap())
}

fn seed_rows(cx: &mut TestAppContext, profile: &str, from: i64, to: i64) -> i64 {
    cx.update(|cx| {
        recording::read_engine(cx, |e| {
            e.db.connection()
                .query_row(
                    "SELECT COUNT(*) FROM activity_logs WHERE type='calc' AND profile_id=? AND amount BETWEEN ? AND ?",
                    (profile, from, to),
                    |r| r.get::<_, i64>(0),
                )
                .unwrap()
        })
        .unwrap()
    })
}

/// 프로필이 많아도 기록이 지금 프로필에 한 번씩만 남고 느려지지 않는다 (기존 `stress-test-profile-recording`)
#[gpui_kit::test]
fn many_profiles_record_once_without_slowing(cx: &mut TestAppContext) {
    let mut b = bench(cx, "profiles");
    let id = b.profile.clone();
    for count in [1usize, 5, 20, 50] {
        cx.update(|cx| {
            recording::with_engine(cx, |e| {
                let mut n = e.store.list(false).unwrap().len();
                while n < count {
                    e.store
                        .create(&format!("부하 검사용 {n}"), 7, Some(&id))
                        .unwrap();
                    n += 1;
                }
            })
            .unwrap()
        });
        let first = count as i64 * 10_000;
        let rows = 120i64;
        let started = Instant::now();
        for offset in (0..rows).step_by(12) {
            let batch: Vec<String> = (0..12)
                .flat_map(|i| {
                    [
                        line(
                            SYSTEM,
                            &format!(
                                "콘텐츠 클리어 보상으로 {} SEED를 획득했습니다.",
                                first + offset + i
                            ),
                        ),
                        line(SYSTEM, "체력이 [159994] 회복되었습니다."),
                    ]
                })
                .collect();
            b.append(&batch);
            b.tick(cx);
            std::thread::sleep(Duration::from_millis(25));
        }
        let deadline = Instant::now() + Duration::from_secs(20);
        while seed_rows(cx, &id, first, first + rows - 1) < rows && Instant::now() < deadline {
            b.tick(cx);
            std::thread::sleep(Duration::from_millis(25));
        }
        b.report(&format!("프로필 {count}개"), rows as usize * 2, started);
        assert_eq!(
            seed_rows(cx, &id, first, first + rows - 1),
            rows,
            "프로필 {count}개: SEED 기록이 한 번씩 남지 않았습니다"
        );
        let elsewhere = cx.update(|cx| {
            recording::read_engine(cx, |e| {
                e.db.connection()
                    .query_row(
                        "SELECT COUNT(*) FROM activity_logs WHERE type='calc' AND profile_id IS NOT ? AND amount BETWEEN ? AND ?",
                        (&id, first, first + rows - 1),
                        |r| r.get::<_, i64>(0),
                    )
                    .unwrap()
            })
            .unwrap()
        });
        assert_eq!(elsewhere, 0, "프로필 {count}개: 다른 프로필에 기록됨");
        assert_eq!(pending(cx), 0, "프로필 {count}개: 기록 대기열이 남았습니다");
    }
}
