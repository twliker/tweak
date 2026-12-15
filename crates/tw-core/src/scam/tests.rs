use std::path::Path;

use super::{
    ANALYSIS_INTERVAL_MS, Analysis, DEBOUNCE_MS, INACTIVITY_TIMEOUT_MS, MAX_SESSIONS, Message,
    Opened, Pushed, Session, Sessions, Verdict, conversation_text, file_name, mock_analysis,
    msger_log_dir, parse_line, parse_response, suspicious_sender, test_file_name, test_lines,
};

fn msg(sender: &str, content: &str) -> Message {
    Message {
        timestamp: "01:02:03".into(),
        sender: sender.into(),
        content: content.into(),
        is_system: false,
        is_self: false,
        eta_level: None,
    }
}

fn system(content: &str) -> Message {
    Message {
        sender: "SYSTEM".into(),
        is_system: true,
        ..msg("", content)
    }
}

#[test]
fn reads_log_lines() {
    let other = parse_line(r##"<font color="white">[9시 5분 7초]</font><font color="#ffffff">룰러: 코드: 입력</font><br>"##).unwrap();
    assert_eq!(
        (
            other.timestamp.as_str(),
            other.sender.as_str(),
            other.content.as_str(),
            other.is_self,
            other.is_system
        ),
        ("09:05:07", "룰러", "코드: 입력", false, false)
    );
    let me = parse_line(r##"<font color="#c8ffc8">나: 네</font>"##).unwrap();
    assert!(me.is_self && me.timestamp.is_empty());
    let sys = parse_line(r##"<font color="white">[13시 0분 0초]</font><font color="#c8c8ff"> 거래가 성사되었습니다. </font>"##).unwrap();
    assert_eq!(
        (sys.sender.as_str(), sys.content.as_str(), sys.is_system),
        ("SYSTEM", "거래가 성사되었습니다.", true)
    );
    // 콜론 없음·빈 말·다른 색·빈 시스템 문구는 버린다
    for line in [
        r##"<font color="#ffffff">말만</font>"##,
        r##"<font color="#ffffff">이름: </font>"##,
        r##"<font color="#ff0000">이름: 말</font>"##,
        r##"<font color="#c8c8ff">  </font>"##,
        "",
    ] {
        assert_eq!(parse_line(line), None, "{line}");
    }
    assert!(suspicious_sender("대표："));
    assert!(!suspicious_sender("대표:"));
    // 테스트 대화는 모두 읽힌다
    for (id, _, _) in super::TEST_CASES {
        let lines = test_lines(id, 23, 58);
        assert!(lines.iter().all(|l| parse_line(l).is_some()), "{id}");
    }
    assert_eq!(
        parse_line(&test_lines("suspicious", 23, 58)[4])
            .unwrap()
            .timestamp,
        "23:03:20"
    );
    assert_eq!(
        test_file_name(2026, 12, 3, 4, 5, 6, 7),
        "2026-12-03-04-05-06-007.html"
    );
}

#[test]
fn folder_and_conversation_text() {
    assert_eq!(
        msger_log_dir(Some(" D:/m "), Some(Path::new("C:/TW/ChatLog"))),
        Some("D:/m".into())
    );
    assert_eq!(
        msger_log_dir(Some(""), Some(Path::new("C:/TW/ChatLog"))),
        Some(Path::new("C:/TW").join("MsgerLog"))
    );
    assert_eq!(msger_log_dir(None, None), None);
    let mut list: Vec<Message> = (0..85).map(|i| msg("a", &i.to_string())).collect();
    list.push(system("대화를 마쳤습니다"));
    let text = conversation_text(&list);
    assert_eq!(text.lines().count(), 80);
    assert!(text.starts_with("[01:02:03] a: 6\n"));
    assert!(text.ends_with("\n[시스템] 대화를 마쳤습니다"));
    assert_eq!(file_name(r"C:\m\a.html"), "a.html");
}

#[test]
fn parses_model_answers() {
    let raw = "1. 판정: 🚨위험(사기 1000%)\n\n2. 감지된 사기 유형:\n시스템 단어 조작\n\n3. 분석 이유:\n'가중치' 언급\n둘째 줄\n4. 행동 지침:\n차단하세요\n5. ⚠️ 필수 안내: 참고용";
    let a = parse_response(raw);
    assert_eq!(a.verdict, Verdict::Scam);
    assert_eq!(a.detected_types, "시스템 단어 조작");
    assert_eq!(a.reason, "'가중치' 언급\n둘째 줄");
    assert_eq!(a.guidance, "차단하세요");
    // 판정 줄이 먼저다 (안내의 '안전'·'위험' 단어에 끌리지 않는다)
    assert_eq!(
        parse_response("1. 판정: 🟢안전\n2. x\n없음\n5. 안내: 위험할 수 있음").verdict,
        Verdict::Safe
    );
    assert_eq!(
        parse_response("1) 판정 - 🟡주의").verdict,
        Verdict::Suspicious
    );
    // 판정 줄이 없으면 전체에서
    assert_eq!(
        parse_response("결론은 주의가 필요").verdict,
        Verdict::Suspicious
    );
    assert_eq!(parse_response("모르겠음").verdict, Verdict::Unknown);
    assert_eq!(parse_response("").detected_types, "");
}

#[test]
fn mock_analysis_matches_scenarios() {
    let verdict = |id: &str| {
        let messages: Vec<Message> = test_lines(id, 1, 0)
            .iter()
            .filter_map(|l| parse_line(l))
            .collect();
        mock_analysis(&messages).verdict
    };
    assert_eq!(verdict("scam_keyword"), Verdict::Scam);
    assert_eq!(verdict("scam_duo"), Verdict::Scam);
    assert_eq!(verdict("scam_seed"), Verdict::Scam);
    assert_eq!(verdict("scam_impersonation"), Verdict::Scam);
    assert_eq!(verdict("suspicious"), Verdict::Suspicious);
    assert_eq!(verdict("safe"), Verdict::Safe);
    let unknown: Analysis = mock_analysis(&[msg("누구", "안녕")]);
    assert_eq!(unknown.verdict, Verdict::Unknown);
    assert!(
        unknown
            .raw
            .starts_with("[MOCK ANALYSIS RESPONSE]\nVerdict: UNKNOWN")
    );
}

#[test]
fn session_timing() {
    let mut s = Session::new("C:/m/a.html", false, 0);
    assert!(!s.due(1_000), "말이 없으면 분석하지 않는다");
    assert_eq!(s.push(msg("a", "안녕"), 1_000), Pushed::Message);
    assert!(s.debounce_active(2_000));
    assert!(!s.due(2_000), "3초 멈추기 전");
    assert!(s.due(1_000 + DEBOUNCE_MS), "처음은 멈추면 바로");
    let saved = s.begin_analysis(4_000);
    assert_eq!((saved, s.new_since, s.analyzing), (1, 0, true));
    s.push(msg("a", "더"), 5_000);
    assert!(!s.due(9_000), "분석 중");
    assert!(s.finish(Verdict::Suspicious), "주의로 바뀌면 알린다");
    assert!(!s.due(9_000), "지난 분석에서 60초 전");
    assert_eq!(s.seconds_until_analysis(9_000), Some(55));
    assert!(s.due(ANALYSIS_INTERVAL_MS), "60초 주기");
    s.begin_analysis(ANALYSIS_INTERVAL_MS);
    assert!(
        !s.finish(Verdict::Suspicious),
        "같은 판정은 다시 알리지 않는다"
    );
    s.push(msg("a", "x"), 61_000);
    let saved = s.begin_analysis(70_000);
    s.analysis_failed(saved);
    assert_eq!((s.new_since, s.analyzing), (1, false));
    assert!(!s.finish(Verdict::Safe));
    assert!(s.finish(Verdict::Scam));
    // 끝 문구와 무활동
    assert_eq!(
        s.push(system("상대방이 나가셨습니다."), 80_000),
        Pushed::Ended
    );
    assert_eq!(
        s.push(msg("a", "대화 종료"), 80_000),
        Pushed::Message,
        "사람 말의 종료 단어는 아니다"
    );
    assert!(!s.inactive(80_000 + INACTIVITY_TIMEOUT_MS - 1));
    assert!(s.inactive(80_000 + INACTIVITY_TIMEOUT_MS));
    assert!(
        !Session::new("t", true, 0).inactive(INACTIVITY_TIMEOUT_MS * 2),
        "테스트는 닫히지 않는다"
    );
    // 건너뛰면 다음 주기까지 묻지 않는다
    let mut q = Session::new("q", false, 0);
    q.push(msg("a", "b"), 0);
    assert!(q.due(DEBOUNCE_MS));
    q.skip_analysis(DEBOUNCE_MS);
    assert!(!q.due(DEBOUNCE_MS + 1_000));
}

#[test]
fn sessions_queue() {
    let mut all = Sessions::default();
    for i in 0..MAX_SESSIONS {
        assert_eq!(all.open(&format!("f{i}"), false, 0), Opened::Started);
    }
    assert_eq!(all.open("f0", false, 0), Opened::Already);
    assert_eq!(all.open("gone", false, 0), Opened::Queued);
    assert_eq!(all.open("next", true, 0), Opened::Queued);
    assert_eq!(all.open("next", true, 0), Opened::Already);
    // 닫으면 파일이 남은 대기 세션 하나를 연다
    assert_eq!(all.close("f1", |p| p != "gone", 5), Some("next".into()));
    assert!(all.queue.is_empty());
    assert!(all.get_mut("next").unwrap().is_test);
    assert_eq!(all.active.len(), MAX_SESSIONS);
    // 대기열의 것을 닫으면 빼기만
    all.open("later", false, 0);
    assert_eq!(all.close("later", |_| true, 0), None);
    assert!(all.queue.is_empty());
    assert_eq!(all.close("없음", |_| true, 0), None);
}

#[test]
fn test_sessions_time_out_after_their_last_message() {
    let mut s = Session::new("t.html", true, 0);
    // 말이 오기 전에는 원본처럼 시간을 재지 않는다.
    assert!(!s.inactive(INACTIVITY_TIMEOUT_MS * 2));
    let msg = super::parse_line(
        r##"<font color="white">[1시 2분 3초]</font><font color="#ffffff">상대: 안녕</font>"##,
    )
    .unwrap();
    s.push(msg, 1_000);
    assert!(!s.inactive(1_000 + INACTIVITY_TIMEOUT_MS - 1));
    assert!(s.inactive(1_000 + INACTIVITY_TIMEOUT_MS));
}
