//! 게임 네트워크 최적화 Fast Ping 규칙 (기존 `optimizer.ts`).
//!
//! - 지금 연결된 네트워크 어댑터의 TCP 설정에서 `TcpAckFrequency`와 `TCPNoDelay`를 함께 1로 두거나, 해제하면 두 값을 지워
//!   Windows 기본 동작으로 돌린다. 다른 값과 연결되지 않은 어댑터는 건드리지 않는다.
//! - 연결된 어댑터 하나라도 두 값이 모두 1이면 적용 중으로 본다.
//! - 바꾸는 것은 사용자가 단추를 눌렀을 때뿐이고 관리자 권한이 필요하다.

/// 어댑터마다 쓰는 값 이름 (기존 앱과 같다)
pub const VALUES: [&str; 2] = ["TcpAckFrequency", "TCPNoDelay"];
pub const SOURCE_URL: &str = "https://paduck.co.kr/blog/2023/08/30/%EB%84%A4%EC%9D%B4%EA%B8%80-%EC%95%8C%EA%B3%A0%EB%A6%AC%EC%A6%98nagles-algorithm-%ED%8C%A8%ED%95%91-%ED%8C%A8%EC%8A%A4%ED%8A%B8-%ED%95%91-%ED%95%91%EC%97%85-%EC%9D%B4%EB%9F%B0%EA%B2%8C-%EB%8F%84/";

pub const NEED_ADMIN: &str =
    "관리자 권한이 필요합니다. 관리자 권한 요청을 허용한 뒤 다시 시도해 주세요.";
pub const FAILED: &str = "설정 적용 중 오류가 발생했습니다.\n관리자 권한 여부를 다시 확인해주세요.";

/// 어댑터별 TCP 설정 (Windows 레지스트리)
pub trait TcpSettings {
    /// 지금 연결된 어댑터의 ID. TCP 설정 자리가 있는 것만.
    fn active(&self) -> Result<Vec<String>, String>;
    fn read(&self, adapter: &str, name: &str) -> Option<u32>;
    fn write(&self, adapter: &str, name: &str, value: u32) -> Result<(), String>;
    /// 없는 값을 지우는 것은 성공이다.
    fn delete(&self, adapter: &str, name: &str) -> Result<(), String>;
}

pub fn enabled(tcp: &dyn TcpSettings) -> Result<bool, String> {
    Ok(tcp
        .active()?
        .iter()
        .any(|a| VALUES.iter().all(|v| tcp.read(a, v) == Some(1))))
}

/// 연결된 모든 어댑터에 적용하거나 해제한다.
pub fn apply(tcp: &dyn TcpSettings, enable: bool) -> Result<(), String> {
    let adapters = tcp.active()?;
    if adapters.is_empty() {
        return Err("연결된 네트워크 어댑터를 찾지 못했습니다.".into());
    }
    for a in &adapters {
        for v in VALUES {
            if enable {
                tcp.write(a, v, 1)?;
            } else {
                tcp.delete(a, v)?;
            }
        }
    }
    Ok(())
}

pub fn done_message(enable: bool) -> &'static str {
    if enable {
        "네트워크 최적화가 적용되었습니다.\n효과를 위해 재부팅을 권장합니다."
    } else {
        "최적화가 해제되었습니다."
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::BTreeMap;

    use super::*;

    #[derive(Default)]
    struct Fake {
        active: Vec<&'static str>,
        values: RefCell<BTreeMap<(String, String), u32>>,
    }
    impl TcpSettings for Fake {
        fn active(&self) -> Result<Vec<String>, String> {
            Ok(self.active.iter().map(|s| s.to_string()).collect())
        }
        fn read(&self, a: &str, n: &str) -> Option<u32> {
            self.values.borrow().get(&(a.into(), n.into())).copied()
        }
        fn write(&self, a: &str, n: &str, v: u32) -> Result<(), String> {
            self.values.borrow_mut().insert((a.into(), n.into()), v);
            Ok(())
        }
        fn delete(&self, a: &str, n: &str) -> Result<(), String> {
            self.values.borrow_mut().remove(&(a.into(), n.into()));
            Ok(())
        }
    }

    #[test]
    fn changes_only_the_two_values_of_active_adapters() {
        let tcp = Fake {
            active: vec!["{A}", "{B}"],
            ..Default::default()
        };
        tcp.write("{A}", "MTU", 1500).unwrap();
        tcp.write("{OFF}", VALUES[0], 1).unwrap();
        tcp.write("{OFF}", VALUES[1], 1).unwrap();
        // 연결되지 않은 어댑터는 세지 않는다
        assert!(!enabled(&tcp).unwrap());
        // 둘 중 하나만 1이면 적용한 것이 아니다
        tcp.write("{A}", VALUES[0], 1).unwrap();
        assert!(!enabled(&tcp).unwrap());
        apply(&tcp, true).unwrap();
        assert!(enabled(&tcp).unwrap());
        assert_eq!(tcp.read("{B}", VALUES[1]), Some(1));
        apply(&tcp, false).unwrap();
        assert!(!enabled(&tcp).unwrap());
        assert_eq!(tcp.read("{A}", VALUES[0]), None);
        assert_eq!(tcp.read("{A}", "MTU"), Some(1500));
        assert_eq!(tcp.read("{OFF}", VALUES[0]), Some(1));
        assert!(apply(&Fake::default(), true).is_err());
    }
}
