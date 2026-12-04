//! 이 PC에서 제거 도우미 계획과 기존 앱 백업 ZIP 읽기를 확인한다. 아무것도 지우거나 실행하지 않는다.
//!
//! 사용법: `cargo run -p tw-import --example inspect_cleanup -- <작업 폴더> [백업 ZIP] [ZIP 안 이름]`
//! 작업 폴더에 가져오기 성공 표시만 있는 가짜 TWeak 폴더를 만들고 끝나면 지운다.

use std::path::PathBuf;

use rusqlite::Connection;
use tw_import::cleanup::{SystemProbe, UninstallInfo, plan_cleanup, split_command};
use tw_import::sources::{SourceRoots, find_sources};
use tw_import::zip_read::read_entry;

struct Win32;
impl SystemProbe for Win32 {
    fn run_entries(&self) -> Vec<(String, String)> {
        tw_win32::run_entries()
    }
    fn uninstall_entries(&self) -> Vec<UninstallInfo> {
        tw_win32::uninstall_keys()
            .into_iter()
            .map(|k| UninstallInfo {
                key: k.key,
                display_name: k.display_name,
                display_version: k.display_version,
                uninstall_string: k.uninstall_string,
            })
            .collect()
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let work = PathBuf::from(args.next().expect("작업 폴더를 넘겨 주세요"));
    println!(
        "Run 등록 {}개, 제거 정보 {}개",
        Win32.run_entries().len(),
        Win32.uninstall_entries().len()
    );
    let target = work.join("TWeak");
    std::fs::create_dir_all(&target).unwrap();
    Connection::open(target.join("app-data.db"))
        .unwrap()
        .execute_batch("CREATE TABLE app_meta(key TEXT PRIMARY KEY, value TEXT); INSERT INTO app_meta VALUES('tweak_import','{}');")
        .unwrap();
    for source in find_sources(&SourceRoots::from_env()) {
        match plan_cleanup(&source, &target, &Win32) {
            Ok(plan) => println!(
                "{:?}: 제거 프로그램 {:?} (명령 나누기 {}), Store 설정 열기 {}, 정리할 Run 값 {}개, 파일 {}개",
                source.kind,
                plan.uninstaller.as_ref().map(|u| &u.display_name),
                plan.uninstaller
                    .as_ref()
                    .and_then(|u| split_command(&u.uninstall_string))
                    .is_some_and(|(exe, _)| exe.is_file()),
                plan.open_store_settings,
                plan.autorun.run_names.len(),
                plan.autorun.files.len()
            ),
            Err(e) => println!("{:?}: {e}", source.kind),
        }
    }
    if let (Some(zip), Some(name)) = (args.next(), args.next()) {
        match read_entry(PathBuf::from(&zip).as_path(), &name) {
            Ok(Some(b)) => println!("ZIP 항목 읽기: {} byte, CRC 일치", b.len()),
            Ok(None) => println!("ZIP 항목 없음"),
            Err(e) => println!("ZIP 읽기 실패: {e}"),
        }
    }
    let _ = std::fs::remove_dir_all(&target);
}
