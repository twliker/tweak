//! 설치 프로그램 시험용 대역 (`tools/installer/test_close_app.py`): 꺼 달라는 신호가 오면 끝난다.
//! `--deaf`를 주면 신호를 받지 않고(옛 버전·멈춘 앱), 어느 쪽이든 60초 뒤에는 스스로 끝난다.

use std::time::Duration;

fn main() {
    let exe = std::env::current_exe().unwrap();
    let deaf = std::env::args().any(|a| a == "--deaf");
    let signal = tw_win32::QuitSignal::listen(&exe).unwrap();
    for _ in 0..600 {
        if signal.take() && !deaf {
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    std::process::exit(3);
}
