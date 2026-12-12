//! 로그 파일을 다시 만드는 시험 도구.

use std::path::Path;

use tw_core::files::FileIdentity;

/// 파일을 지우고 다시 만든다. Windows는 같은 이름으로 곧바로 만든 파일에 생성 시각을 물려주고, 정체의 파일 번호는
/// 기존 앱과 같이 JS 실수라 끝자리가 잘린다. 그래서 드물게(약 0.1%) 새 파일의 정체가 앞 파일과 같아지므로 달라질 때까지 만든다.
pub fn recreate(path: &Path, bytes: &[u8], ids: &dyn FileIdentity) {
    let identity = || ids.identity(&std::fs::File::open(path).unwrap()).unwrap();
    let before = identity();
    for _ in 0..100 {
        std::fs::remove_file(path).unwrap();
        std::fs::write(path, bytes).unwrap();
        if identity() != before {
            return;
        }
    }
    panic!("다시 만든 파일의 정체가 바뀌지 않는다");
}
