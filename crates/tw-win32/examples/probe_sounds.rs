//! 소리 파일을 울리지 않고 MCI로 열 수 있는지 확인한다. 사용법: cargo run --example probe_sounds -- <폴더>
fn main() {
    tw_win32::init_com_for_tools();
    let dir = std::env::args().nth(1).expect("폴더");
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        println!(
            "{} {:?}",
            p.file_name().unwrap().to_string_lossy(),
            tw_win32::probe_sound(&p)
        );
    }
}
