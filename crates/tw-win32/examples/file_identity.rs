//! 파일 정체 확인용: `cargo run -p tw-win32 --example file_identity -- <파일>`. Node `fs.statSync`와 비교한다.
fn main() {
    #[cfg(windows)]
    {
        use tw_core::files::FileIdentity;
        for path in std::env::args().skip(1) {
            let file = std::fs::File::open(&path).expect("파일");
            println!(
                "{}",
                tw_win32::Win32FileIdentity.identity(&file).expect("정체")
            );
        }
    }
}
