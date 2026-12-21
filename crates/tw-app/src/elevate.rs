//! 항상 관리자 권한으로 실행하기 (기존 앱의 `requestedExecutionLevel=requireAdministrator`).
//!
//! 기능 계약
//! - 테일즈위버는 관리자 권한으로 실행된다. 일반 권한 프로그램은 관리자 권한 창 바로 뒤에 자기 창을 넣을 수 없어
//!   (`SetWindowPos` 액세스 거부) 관리자 프로그램이나 두 번째 게임 창을 앞에 두면 `게임 < TWeak < 외부 창` 순서가 깨진다.
//!   그래서 일반 권한으로 켜지면 창·데이터를 열기 전에 Windows에 권한을 요청해 자신을 다시 켜고 끝낸다.
//! - 실행 파일의 manifest는 GPUI가 넣어 바꿀 수 없으므로 켜진 뒤에 올린다. 덕분에 Windows 자동 실행(Run)과
//!   설치 파일의 "설치 뒤 켜기"처럼 일반 권한으로 바로 실행하는 곳도 그대로 동작한다.
//! - 사용자가 거절하면 켜지 않는다(기존과 같다). 권한 요청 자체가 실패하면 일반 권한으로라도 켠다.
//! - 권한을 올린 프로세스는 환경 변수를 물려받지 않는다. `TWEAK_`로 시작하는 값은 `--env 이름=값`으로 넘긴다.
//!   특히 `TWEAK_DATA_DIR`이 빠지면 시험 실행이 실제 데이터를 열게 된다.
//! - 다시 켠 프로세스는 `--elevated`를 받으므로 되풀이하지 않는다.
//! - 개발 빌드, Store 패키지(패키지 선언이 정한다), `TWEAK_NO_ELEVATE=1`(화면 없는 자동 시험)은 건너뛴다.

const ELEVATED: &str = "--elevated";
const ENV: &str = "--env";
const PREFIX: &str = "TWEAK_";

/// 넘겨받은 `--env` 값을 되살린다. 다른 스레드를 만들기 전에 `main` 맨 앞에서 부른다.
pub fn adopt_env() {
    for (key, value) in passed_env(std::env::args().skip(1)) {
        // SAFETY: 아직 스레드가 하나뿐이라 환경 변수를 동시에 읽는 곳이 없다.
        unsafe { std::env::set_var(key, value) };
    }
}

/// 관리자 권한으로 다시 켰거나 사용자가 거절해서 이 프로세스를 끝내야 하면 `true`.
#[cfg(windows)]
pub fn relaunch() -> bool {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let skip = cfg!(debug_assertions)
        || std::env::var("TWEAK_NO_ELEVATE").as_deref() == Ok("1")
        || tw_win32::is_packaged();
    if skip || !needed(tw_win32::is_elevated(), &args) {
        return false;
    }
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let env = std::env::vars_os()
        .filter_map(|(k, v)| Some((k.into_string().ok()?, v.into_string().ok()?)));
    match tw_win32::start_elevated(&exe, &command_line(&args, env)) {
        Ok(_) => true,
        Err(e) => {
            eprintln!("[권한] 관리자 권한으로 켜지 못했습니다: {e}");
            false
        }
    }
}
#[cfg(not(windows))]
pub fn relaunch() -> bool {
    false
}

fn needed(elevated: bool, args: &[String]) -> bool {
    !elevated && !args.iter().any(|a| a == ELEVATED)
}

/// 받은 인자에 `--elevated`와 `TWEAK_` 환경 변수를 더한 명령줄
fn command_line(args: &[String], env: impl Iterator<Item = (String, String)>) -> String {
    let mut out: Vec<String> = args.iter().map(|a| quote(a)).collect();
    out.push(ELEVATED.into());
    let mut env: Vec<_> = env.filter(|(k, _)| k.starts_with(PREFIX)).collect();
    env.sort();
    for (key, value) in env {
        out.push(ENV.into());
        out.push(quote(&format!("{key}={value}")));
    }
    out.join(" ")
}

fn passed_env(mut args: impl Iterator<Item = String>) -> Vec<(String, String)> {
    let mut out = Vec::new();
    while let Some(arg) = args.next() {
        if arg == ENV
            && let Some(pair) = args.next()
            && let Some((key, value)) = pair.split_once('=')
            && key.starts_with(PREFIX)
            && !value.contains('\0')
        {
            out.push((key.to_string(), value.to_string()));
        }
    }
    out
}

/// Windows 명령줄 규칙(`CommandLineToArgvW`)대로 한 인자를 감싼다.
fn quote(arg: &str) -> String {
    if !arg.is_empty() && !arg.contains([' ', '\t', '\n', '"']) {
        return arg.into();
    }
    let mut out = String::from("\"");
    let mut slashes = 0;
    for c in arg.chars() {
        match c {
            '\\' => slashes += 1,
            '"' => {
                // 따옴표 앞의 역슬래시는 두 배로, 따옴표에는 하나를 더 붙인다.
                out.extend(std::iter::repeat_n('\\', slashes + 1));
                slashes = 0;
            }
            _ => slashes = 0,
        }
        out.push(c);
    }
    out.extend(std::iter::repeat_n('\\', slashes));
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn asks_once_only_without_admin() {
        assert!(needed(false, &[]));
        assert!(needed(false, &strings(&["--wait-pid", "12"])));
        assert!(!needed(true, &[]));
        assert!(!needed(false, &strings(&["--elevated"])));
    }

    #[test]
    fn quotes_like_windows() {
        assert_eq!(quote("--wait-pid"), "--wait-pid");
        assert_eq!(quote(r"C:\a\"), r"C:\a\");
        assert_eq!(quote(r"C:\내 폴더\"), r#""C:\내 폴더\\""#);
        assert_eq!(quote(r#"a\"b"#), r#""a\\\"b""#);
        assert_eq!(quote(""), "\"\"");
    }

    /// 실제 Windows 해석기로 풀어도 인자와 시험용 폴더가 그대로다.
    #[cfg(windows)]
    #[test]
    fn data_dir_survives_the_round_trip() {
        let args = strings(&["--wait-pid", "12"]);
        let dir = r#"C:\Users\홍 길동\TWeak test\"#;
        let env = [
            ("TWEAK_DATA_DIR", dir),
            ("TWEAK_OPEN", "diary,hud"),
            ("PATH", "C:\\secret"),
        ]
        .map(|(k, v)| (k.to_string(), v.to_string()));
        let line = command_line(&args, env.into_iter());
        assert!(!line.contains("secret"));
        let parsed = tw_win32::split_args(&format!("TWeak.exe {line}"));
        assert_eq!(parsed[1..4], ["--wait-pid", "12", "--elevated"]);
        assert_eq!(
            passed_env(parsed.into_iter().skip(1)),
            [
                ("TWEAK_DATA_DIR".to_string(), dir.to_string()),
                ("TWEAK_OPEN".to_string(), "diary,hud".to_string()),
            ]
        );
    }

    #[test]
    fn other_variables_are_not_accepted() {
        let args = strings(&["--env", "PATH=C:\\x", "--env", "TWEAK_A=1=2", "--env"]);
        assert_eq!(
            passed_env(args.into_iter()),
            [("TWEAK_A".to_string(), "1=2".to_string())]
        );
    }
}
