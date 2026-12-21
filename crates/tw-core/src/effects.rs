//! 게임 화면 전체 효과 (기존 `game-overlay.html`의 `triggerFirework`·`triggerJellyppyRain`).
//!
//! 기능 계약
//! - 폭죽: 채팅 창에서 정해 둔 닉네임([`FIREWORK_NICKNAME_HASHES`])을 눌러 복사하면 터진다. 20발을 150~300ms 간격으로
//!   한 번에 1발(65%)·2발(25%)·3발(10%)씩 쏜다. 로켓은 화면 아래에서 0.62초 동안 솟아(가로 8~92%, 높이 35~90%) 터지고,
//!   한 발에 35개 불꽃(65% 큰 불꽃 1.6초, 35% 떨어지는 반짝이 2.2초, 0~0.18초 늦게)이 퍼진다.
//!   가운데에 감사 그림이 5.2초 동안 나타났다 사라지고, 화면은 5초 동안 어둡다(검정 55%).
//! - 젤리삐 비: 설정 창 로고를 3초 안에 이어서 7번 누르면 내린다. 젤리삐 80개(20~48px, 가로 0~100%)가
//!   0~3초 늦게 2~5초 동안 떨어지며 한 바퀴 돈다. 화면은 6.2초 동안 어둡다.
//! - 모양은 같은 씨앗이면 늘 같다(테스트). 시각은 효과를 시작한 때부터의 ms다.

/// 폭죽을 터뜨리는 닉네임의 SHA-256 (기존 `FIREWORK_NICKNAMES_SET`)
///
/// 소스가 공개되므로 실제 유저의 닉네임은 적지 않는다. 주석·시험·커밋 글에도 적지 않는다.
///
/// 닉네임을 추가하는 방법
/// 1. PowerShell 7에서 `닉네임` 자리에 이름을 넣고 실행한다.
///    띄어쓰기·대소문자·특수문자까지 게임에 보이는 것과 같아야 한다.
///    ```powershell
///    [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData([Text.Encoding]::UTF8.GetBytes('닉네임'))).ToLower()
///    ```
/// 2. 나온 64글자를 아래 목록 끝에 한 줄로 넣는다.
///
/// 첫 줄은 시험용 `폭죽 시험`이다. 게임 닉네임에는 띄어쓰기를 쓸 수 없어 실제로는 터지지 않는다.
const FIREWORK_NICKNAME_HASHES: &[&str] = &[
    "87ec644f65f58a7a63bba60c0dadef4907aba55654058615834e13e59a613cd5",
    "1f0c9543924f502fab972657731177c717c6d1b5c8283ae61de854ac9811a5e6",
    "8579b850ac42f8a41a720e0b852b9fac0efc2ecd92bf9981ed9898d95828eb7b",
    "13b4748c11699a9db7aa71414a395d7da5d2cb0d40ad6c894df7c338cae40598",
    "164c6c84668cc2867d7198ecf4138db4e93b66db68df7a6119acb0808fe17905",
    "7f4eb9ce2e0e81714510179c3c35d766e96ec57774be59e0d9ac8de61043fec7",
    "32caa508807cb16c7be975ead87e618d8ecbe76e6dac76c9641ebb672ba68d51",
    "a26c09f75d90b41626258062643886837d49797e3e649e8615d908fd03ce4ca2",
    "ffeb5a2fbf491984a0a6c9b2f3251f4e5bac45c3c03118acb61a8ab9e81df4ea",
    "14453f28ec7e23f0a154dedbee744792c884c01a548fa99e54ed8b4aec76eb7a",
    "7c86c3ed573035faf3af8cf7a0f084ebd96d98fdbf22222a3695271f67e5a886",
    "8a95530dd6ef0fa1e47562c9c1febf83b20c84d661d0aaaa5fb7de52e3dc1fcd",
    "1d95c630064dbfbfb0a36e9f3fd983b1c4ff4f5d67652d5cb8218a856903b011",
    "9e597163cde474b091cacd644d3693f1fc90cae2f74316db0c3540f720ba1f0f",
    "4d569f23109c4376af8762bfeb73e8f0da2155520cc4ade9c4f5ff99437290ee",
    "59d1adb39a91613a20fecb4c88f6ae00df33547880ff53e15335479764ec89f9",
    "30cf324f3474bedbac0b9af9aabe8d03555e59b756aebaf8d76f87cdc9385caf",
    "d14100c516676a2cb3ad0606e530f157586f8e8769dd13a0db19044900eb3d56",
    "f7d45218969ef91d0ca71e6d3a32cfb8421157a00b1353a68694cb7eb9e50245",
    "d483184484e16820892e8fadeae8b8147e3970f336e3dbd76e2ac95b7ef31033",
    "fe7b16cee929cae5c8725666d19ccea254b3599d3c7989ac1917cdef6da880b4",
    "159639002badcd7e185ad7d3b615dc11335f6ab34750f656b8f1fa78b554f4c1",
    "d86a28576caaaa9f9c39a4e1dc6e41485d05460652c378fdbf4aa6c315e50a28",
    "7bfbf10698d6ca43ec25f0d30cf979c754fdb90b275838241c84efd168989d0b",
    "123280b9e37c30f17e8fac6aa8d04044a2395c41fabab98fd60dffe81400cfeb",
    "d4592cedf039a454795e0b7be5bc19043503f9a7ef580400c4d4a1ab1eabc043",
];

pub fn is_firework_nickname(name: &str) -> bool {
    use sha2::{Digest, Sha256};
    let hash: String = Sha256::digest(name.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    FIREWORK_NICKNAME_HASHES.contains(&hash.as_str())
}

const COLORS: [u32; 16] = [
    0xff0055, 0xff00ff, 0x00ffcc, 0x00ffff, 0xffff00, 0xffaa00, 0xff3300, 0x9d4edd, 0x3a86c8,
    0xf72585, 0x7209b7, 0x4cc9f0, 0xffd700, 0xffffff, 0xa855f7, 0x10b981,
];

pub const FIREWORK_COUNT: usize = 20;
pub const PARTICLES_PER_ROCKET: usize = 35;
pub const JELLY_COUNT: usize = 80;
const ROCKET_MS: f64 = 620.;
const PARTICLE_MS: f64 = 1600.;
const SPARKLE_MS: f64 = 2200.;
const CENTER_MS: f64 = 5200.;
const FIREWORK_DIM_MS: f64 = 5000.;
const JELLY_DIM_MS: f64 = 6200.;
pub const DIM_ALPHA: f32 = 0.55;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EffectKind {
    Firework,
    JellyRain,
    /// 어벤던로드 10회 화면 플래시 (기존 `.abandoned-flash`의 `ar-flash` 0.9초)
    AmberFlash,
}

/// 어벤던로드 10회 플래시 길이 (ms)
pub const FLASH_MS: f64 = 900.;

/// 같은 씨앗이면 같은 수열 (xorshift)
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    /// 0 이상 1 미만
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
    fn range(&mut self, lo: f64, hi: f64) -> f64 {
        lo + self.next() * (hi - lo)
    }
    fn pick<T: Copy>(&mut self, items: &[T]) -> T {
        items[((self.next() * items.len() as f64) as usize).min(items.len() - 1)]
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Particle {
    sparkle: bool,
    color: u32,
    size: f32,
    /// 퍼지는 거리 (px)
    mx: f64,
    my: f64,
    delay: f64,
}

#[derive(Clone, Debug, PartialEq)]
struct Rocket {
    launch: f64,
    /// 화면 비율 (가로 출발점, 가로 이동, 세로 이동(음수 = 위))
    sx: f64,
    tx: f64,
    ty: f64,
    particles: Vec<Particle>,
}

#[derive(Clone, Debug, PartialEq)]
struct Jelly {
    size: f32,
    left: f64,
    duration: f64,
    delay: f64,
}

/// 효과 한 번
#[derive(Clone, Debug, PartialEq)]
pub struct Scene {
    pub kind: EffectKind,
    rockets: Vec<Rocket>,
    jellies: Vec<Jelly>,
}

/// 그릴 것 하나. 좌표는 화면 px (점·그림의 가운데).
#[derive(Clone, Debug, PartialEq)]
pub enum Sprite {
    /// 솟는 로켓 (너비 8, 높이 28에 배율)
    Rocket {
        x: f32,
        y: f32,
        scale: f32,
        opacity: f32,
    },
    /// 불꽃·반짝이
    Spark {
        x: f32,
        y: f32,
        size: f32,
        color: u32,
        opacity: f32,
    },
    /// 가운데 감사 그림 (화면의 절반 안, 배율)
    Thanks { scale: f32, opacity: f32 },
    /// 가운데서 퍼지는 빛 (기존 `radial-gradient(ellipse at center, 색 a 0%, transparent 65%)`)
    Glow {
        color: u32,
        alpha: f32,
        opacity: f32,
    },
    /// 젤리삐 (크기 px, 돈 각도)
    Jelly {
        x: f32,
        y: f32,
        size: f32,
        degrees: f32,
        opacity: f32,
    },
}

/// 한 장면
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Frame {
    /// 화면을 덮는 검정 불투명도
    pub dim: f32,
    pub sprites: Vec<Sprite>,
}

/// 강한 감속 (CSS cubic-bezier 감속 곡선 근사)
fn ease_out(p: f64) -> f64 {
    1. - (1. - p.clamp(0., 1.)).powi(4)
}

/// CSS `ease-out` (cubic-bezier(0, 0, 0.58, 1)) 근사
fn ease_out_css(p: f64) -> f64 {
    let p = p.clamp(0., 1.);
    1. - (1. - p).powf(1.7)
}

fn lerp(a: f64, b: f64, p: f64) -> f64 {
    a + (b - a) * p
}

/// 구간별 값 (키 프레임 `(진행, 값)`)
fn keyframes(p: f64, keys: &[(f64, f64)]) -> f64 {
    let p = p.clamp(0., 1.);
    for w in keys.windows(2) {
        let ((a, va), (b, vb)) = (w[0], w[1]);
        if p <= b {
            return lerp(va, vb, if b > a { (p - a) / (b - a) } else { 1. });
        }
    }
    keys.last().map_or(0., |k| k.1)
}

impl Scene {
    pub fn new(kind: EffectKind, seed: u64) -> Self {
        let mut rng = Rng::new(seed);
        match kind {
            EffectKind::Firework => Self {
                kind,
                rockets: Self::plan_rockets(&mut rng),
                jellies: Vec::new(),
            },
            EffectKind::JellyRain => Self {
                kind,
                rockets: Vec::new(),
                jellies: (0..JELLY_COUNT)
                    .map(|_| Jelly {
                        size: rng.range(20., 48.) as f32,
                        left: rng.next(),
                        duration: rng.range(2000., 5000.),
                        delay: rng.range(0., 3000.),
                    })
                    .collect(),
            },
            EffectKind::AmberFlash => Self {
                kind,
                rockets: Vec::new(),
                jellies: Vec::new(),
            },
        }
    }

    fn plan_rockets(rng: &mut Rng) -> Vec<Rocket> {
        let mut rockets = Vec::new();
        let mut t = 0.;
        while rockets.len() < FIREWORK_COUNT {
            let r = rng.next();
            let batch = if r < 0.10 {
                3
            } else if r < 0.35 {
                2
            } else {
                1
            };
            for _ in 0..batch {
                if rockets.len() >= FIREWORK_COUNT {
                    break;
                }
                let base = rng.pick(&COLORS);
                let particles = (0..PARTICLES_PER_ROCKET)
                    .map(|_| {
                        let sparkle = rng.next() < 0.35;
                        let color = if rng.next() > 0.4 {
                            base
                        } else {
                            rng.pick(&COLORS)
                        };
                        let size = if sparkle {
                            rng.range(2., 5.5)
                        } else {
                            rng.range(3.5, 10.)
                        } as f32;
                        let angle = rng.range(0., std::f64::consts::TAU);
                        let distance = if sparkle {
                            rng.range(40., 240.)
                        } else {
                            rng.range(70., 350.)
                        };
                        let fall = if sparkle {
                            rng.range(100., 280.)
                        } else {
                            rng.range(30., 120.)
                        };
                        Particle {
                            sparkle,
                            color,
                            size,
                            mx: angle.cos() * distance,
                            my: angle.sin() * distance + fall,
                            delay: rng.range(0., 180.),
                        }
                    })
                    .collect();
                rockets.push(Rocket {
                    launch: t,
                    sx: rng.range(0.08, 0.92),
                    tx: rng.range(-0.2, 0.2),
                    ty: -rng.range(0.35, 0.9),
                    particles,
                });
            }
            t += rng.range(150., 300.);
        }
        rockets
    }

    /// 끝나는 시각 (ms)
    pub fn duration(&self) -> f64 {
        match self.kind {
            EffectKind::Firework => {
                let last = self.rockets.iter().map(|r| r.launch).fold(0., f64::max);
                (last + ROCKET_MS + 180. + SPARKLE_MS).max(CENTER_MS)
            }
            EffectKind::JellyRain => self
                .jellies
                .iter()
                .map(|j| j.delay + j.duration)
                .fold(JELLY_DIM_MS, f64::max),
            EffectKind::AmberFlash => FLASH_MS,
        }
    }

    pub fn done(&self, t: f64) -> bool {
        t >= self.duration()
    }

    /// 로켓 수·불꽃 수 (테스트)
    pub fn counts(&self) -> (usize, usize, usize) {
        (
            self.rockets.len(),
            self.rockets.iter().map(|r| r.particles.len()).sum(),
            self.jellies.len(),
        )
    }

    /// `t` ms의 장면 (화면 크기 `w`×`h` px)
    pub fn frame(&self, t: f64, w: f32, h: f32) -> Frame {
        let (w, h) = (w as f64, h as f64);
        let dim_until = match self.kind {
            EffectKind::Firework => FIREWORK_DIM_MS,
            EffectKind::JellyRain => JELLY_DIM_MS,
            EffectKind::AmberFlash => 0.,
        };
        let mut frame = Frame {
            dim: if t < dim_until { DIM_ALPHA } else { 0. },
            sprites: Vec::new(),
        };
        for r in &self.rockets {
            let since = t - r.launch;
            if since < 0. {
                continue;
            }
            // 화면 아래 바깥에서 출발해 (출발점+tx, 아래+ty)에서 터진다.
            let end_x = (r.sx + r.tx) * w;
            let end_y = h + r.ty * h;
            if since < ROCKET_MS {
                let p = since / ROCKET_MS;
                let e = ease_out(p);
                frame.sprites.push(Sprite::Rocket {
                    x: lerp(r.sx * w, end_x, e) as f32,
                    y: lerp(h * 2.05, end_y, e) as f32,
                    scale: lerp(2.2, 0.35, e) as f32,
                    opacity: keyframes(p, &[(0., 1.), (0.85, 1.), (1., 0.)]) as f32,
                });
                continue;
            }
            let burst = since - ROCKET_MS;
            for s in &r.particles {
                let life = if s.sparkle { SPARKLE_MS } else { PARTICLE_MS };
                let local = burst - s.delay;
                if !(0. ..life).contains(&local) {
                    continue;
                }
                let p = local / life;
                let e = ease_out(p);
                let (scale, opacity) = if s.sparkle {
                    (
                        lerp(1.2, 0.05, e),
                        keyframes(p, &[(0., 1.), (0.3, 1.), (0.7, 0.4), (1., 0.)]),
                    )
                } else {
                    (
                        lerp(1.6, 0.1, e),
                        keyframes(p, &[(0., 1.), (0.8, 0.9), (1., 0.)]),
                    )
                };
                frame.sprites.push(Sprite::Spark {
                    x: (end_x + s.mx * e) as f32,
                    y: (end_y + s.my * e) as f32,
                    size: (s.size as f64 * scale) as f32,
                    color: s.color,
                    opacity: opacity as f32,
                });
            }
        }
        if self.kind == EffectKind::Firework && t < CENTER_MS {
            let p = t / CENTER_MS;
            frame.sprites.push(Sprite::Thanks {
                scale: keyframes(p, &[(0., 0.6), (0.15, 1.), (0.8, 1.), (1., 0.85)]) as f32,
                opacity: keyframes(p, &[(0., 0.), (0.15, 1.), (0.8, 1.), (1., 0.)]) as f32,
            });
        }
        if self.kind == EffectKind::AmberFlash && t < FLASH_MS {
            // `ar-flash`: 0% 투명 → 20% 보임 → 100% 투명 (ease-out)
            let p = ease_out_css(t / FLASH_MS);
            frame.sprites.push(Sprite::Glow {
                color: 0xfbbf24,
                alpha: 0.28,
                opacity: keyframes(p, &[(0., 0.), (0.2, 1.), (1., 0.)]) as f32,
            });
        }
        for j in &self.jellies {
            let local = t - j.delay;
            if !(0. ..j.duration).contains(&local) {
                continue;
            }
            let p = local / j.duration;
            frame.sprites.push(Sprite::Jelly {
                x: (j.left * w) as f32,
                y: (-50. + lerp(-50., h * 1.05, p)) as f32,
                size: j.size,
                degrees: (360. * p) as f32,
                opacity: keyframes(p, &[(0., 0.), (0.1, 1.), (0.9, 1.), (1., 0.)]) as f32,
            });
        }
        frame
    }
}

/// 로고 이어 누르기 (기존 설정 창 로고: 3초 안에 7번)
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LogoClicks {
    count: u32,
    last_ms: Option<i64>,
}

pub const LOGO_CLICKS: u32 = 7;
pub const LOGO_RESET_MS: i64 = 3000;

impl LogoClicks {
    /// 한 번 눌렀다. 7번째면 `true`를 돌리고 처음으로 돌아간다.
    /// 마지막으로 누른 뒤 3초가 지나면 처음부터 센다.
    pub fn click(&mut self, now_ms: i64) -> bool {
        if self
            .last_ms
            .is_some_and(|last| now_ms - last >= LOGO_RESET_MS)
        {
            self.count = 0;
        }
        self.last_ms = Some(now_ms);
        self.count += 1;
        if self.count >= LOGO_CLICKS {
            self.count = 0;
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn firework_plan_counts_and_timeline() {
        let s = Scene::new(EffectKind::Firework, 7);
        assert_eq!(s, Scene::new(EffectKind::Firework, 7));
        assert_eq!(s.counts(), (20, 20 * 35, 0));
        // 20발을 1~3발씩 150~300ms 간격: 마지막 발사는 1.0~5.7초 사이
        let last = s.rockets.iter().map(|r| r.launch).fold(0., f64::max);
        assert!((1000. ..=5700.).contains(&last), "{last}");
        assert!(s.duration() >= 5200.);
        assert!(!s.done(5000.));
        assert!(s.done(s.duration()));
        let start = s.frame(0., 1000., 800.);
        assert_eq!(start.dim, DIM_ALPHA);
        assert!(
            start
                .sprites
                .iter()
                .any(|x| matches!(x, Sprite::Rocket { .. }))
        );
        assert!(
            start
                .sprites
                .iter()
                .any(|x| matches!(x, Sprite::Thanks { opacity, .. } if *opacity == 0.))
        );
        // 첫 발이 터진 뒤에는 불꽃이 있다.
        let burst = s.frame(900., 1000., 800.);
        assert!(
            burst
                .sprites
                .iter()
                .any(|x| matches!(x, Sprite::Spark { .. }))
        );
        let mid = s.frame(2600., 1000., 800.);
        assert!(mid.sprites.iter().any(
            |x| matches!(x, Sprite::Thanks { opacity, scale } if *opacity == 1. && *scale == 1.)
        ));
        let late = s.frame(5100., 1000., 800.);
        assert_eq!(late.dim, 0.);
        assert!(s.frame(s.duration(), 1000., 800.).sprites.is_empty());
        for seed in 0..50 {
            for r in &Scene::new(EffectKind::Firework, seed).rockets {
                assert!((0.08..0.92).contains(&r.sx));
                assert!((-0.9..=-0.35).contains(&r.ty));
            }
        }
    }

    #[test]
    fn jelly_rain_counts_and_fall() {
        let s = Scene::new(EffectKind::JellyRain, 3);
        assert_eq!(s.counts(), (0, 0, 80));
        assert!(s.duration() >= 6200. && s.duration() <= 8000.);
        assert_eq!(s.frame(6100., 800., 600.).dim, DIM_ALPHA);
        assert_eq!(s.frame(6300., 800., 600.).dim, 0.);
        let j = &s.jellies[0];
        let f = s.frame(j.delay + j.duration / 2., 800., 600.);
        assert!(f.sprites.iter().any(|x| matches!(x,
            Sprite::Jelly { degrees, opacity, .. } if (*degrees - 180.).abs() < 0.01 && *opacity == 1.)));
        for j in &s.jellies {
            assert!((20. ..48.).contains(&j.size));
            assert!((2000. ..5000.).contains(&j.duration));
            assert!((0. ..3000.).contains(&j.delay));
        }
    }

    #[test]
    fn amber_flash_fades_in_then_out() {
        let s = Scene::new(EffectKind::AmberFlash, 1);
        assert_eq!(s.duration(), FLASH_MS);
        assert!(s.done(FLASH_MS));
        let glow = |t: f64| match s.frame(t, 1000., 600.).sprites.as_slice() {
            [
                Sprite::Glow {
                    color,
                    alpha,
                    opacity,
                },
            ] => {
                assert_eq!((*color, *alpha), (0xfbbf24, 0.28));
                *opacity
            }
            other => panic!("{other:?}"),
        };
        assert!(glow(0.) < 0.01);
        assert!(glow(100.) > 0.9);
        assert!(glow(850.) < 0.1);
        assert_eq!(s.frame(10., 1000., 600.).dim, 0.);
        assert!(s.frame(FLASH_MS, 1000., 600.).sprites.is_empty());
    }

    #[test]
    fn nicknames_and_logo_clicks() {
        assert!(is_firework_nickname("폭죽 시험"));
        assert!(!is_firework_nickname("폭죽 시험 "));
        assert!(!is_firework_nickname(""));
        // 잘못 붙여 넣은 줄 찾기: 소문자 16진수 64글자, 겹치지 않음
        for (i, h) in FIREWORK_NICKNAME_HASHES.iter().enumerate() {
            assert!(
                h.len() == 64 && h.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')),
                "{h}"
            );
            assert!(!FIREWORK_NICKNAME_HASHES[..i].contains(h), "{h}");
        }
        let mut c = LogoClicks::default();
        for i in 0..6 {
            assert!(!c.click(i * 500));
        }
        assert!(c.click(3000));
        // 3초 쉬면 처음부터
        let mut c = LogoClicks::default();
        for i in 0..6 {
            assert!(!c.click(i * 100));
        }
        assert!(!c.click(500 + 3000));
        for i in 0..5 {
            assert!(!c.click(3600 + i * 100));
        }
        assert!(c.click(4200));
    }
}
