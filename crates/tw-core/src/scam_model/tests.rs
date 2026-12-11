use std::path::Path;

use serde_json::json;

use super::{
    Asset, Catalog, InstalledFile, Journal, SseParser, chat_body, check_download_url,
    detect_variant, is_safe_binary_name, manifest_value, parse_manifest, progress,
    resolve_location, server_args, stamp_matches, stamp_value, status_text, variant_for_choice,
};

const H: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

fn file(name: &str) -> InstalledFile {
    InstalledFile {
        name: name.into(),
        size: 3,
        sha256: H.into(),
    }
}

#[test]
fn catalog_and_gpu_choice() {
    let c = Catalog::official();
    assert_eq!(c.model.size, 3_106_738_272);
    assert_eq!(c.assets("cuda-12.4").unwrap().len(), 2);
    assert_eq!(
        c.assets("vulkan").unwrap()[0].url,
        "https://github.com/ggml-org/llama.cpp/releases/download/b8969/llama-b8969-bin-win-vulkan-x64.zip"
    );
    assert!(c.assets("zz").is_none());
    for (_, assets) in &c.variants {
        assert!(
            assets
                .iter()
                .all(|a| check_download_url(&a.url).is_ok() && a.sha256.len() == 64)
        );
    }
    assert!(check_download_url(&c.model.url).is_ok());
    let names = |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert_eq!(
        detect_variant(&names(&[
            "Name",
            "Intel(R) UHD 770",
            "NVIDIA GeForce RTX 4070"
        ]))
        .variant,
        "cuda-12.4"
    );
    let amd = detect_variant(&names(&["AMD Radeon RX 7800"]));
    assert_eq!(
        (amd.name.as_str(), amd.variant),
        ("AMD Radeon RX 7800", "vulkan")
    );
    assert_eq!(detect_variant(&names(&["Intel Arc"])).variant, "vulkan");
    assert_eq!(
        detect_variant(&names(&["Microsoft Basic Display"])).variant,
        "cpu"
    );
    assert_eq!(detect_variant(&[]).name, "GPU 없음");
    assert_eq!(variant_for_choice("nvidia"), Some("cuda-12.4"));
    assert_eq!(variant_for_choice("none"), Some("cpu"));
    assert_eq!(variant_for_choice("x"), None);
}

#[test]
fn download_hosts_and_redirects() {
    assert!(check_download_url("https://cas-bridge.xethub.hf.co/x?y=1").is_ok());
    assert!(check_download_url("https://GitHub.com:443/a").is_ok());
    assert!(check_download_url("http://github.com/a").is_err());
    assert!(check_download_url("https://evil.com/github.com").is_err());
    assert!(check_download_url("https://github.com@evil.com/").is_err());
    assert!(check_download_url("https://github.com.evil.com/").is_err());
    assert_eq!(
        resolve_location(
            "https://github.com/a/b",
            "https://objects.githubusercontent.com/x"
        ),
        "https://objects.githubusercontent.com/x"
    );
    assert_eq!(
        resolve_location("https://huggingface.co/a/b?c", "/d/e"),
        "https://huggingface.co/d/e"
    );
    assert_eq!(
        resolve_location("https://huggingface.co/a/b", "//cdn-lfs.huggingface.co/z"),
        "https://cdn-lfs.huggingface.co/z"
    );
    assert_eq!(
        resolve_location("https://huggingface.co/a/b", "c"),
        "https://huggingface.co/a/c"
    );
    assert_eq!(progress(0, 0), 0);
    assert_eq!(progress(1, 3), 33);
    assert_eq!(progress(5, 3), 100);
}

#[test]
fn manifest_rules() {
    assert!(is_safe_binary_name("ggml-cuda.DLL"));
    for bad in [
        "",
        "a.txt",
        "../x.exe",
        r"a\b.exe",
        "c:x.dll",
        "llama-server",
    ] {
        assert!(!is_safe_binary_name(bad), "{bad}");
    }
    let c = Catalog::official();
    let assets = c.assets("vulkan").unwrap();
    assert!(manifest_value("vulkan", "t", assets, &[file("ggml.dll")]).is_err());
    let v = manifest_value(
        "vulkan",
        "t",
        assets,
        &[file("llama-server.exe"), file("ggml.dll")],
    )
    .unwrap();
    assert_eq!(v["files"][0]["name"], "ggml.dll");
    assert_eq!(parse_manifest(&v, "vulkan", &c).unwrap().len(), 2);
    assert!(parse_manifest(&v, "cpu", &c).is_err(), "다른 종류");
    let mut other = v.clone();
    other["assets"][0]["sha256"] = json!(H);
    assert!(
        parse_manifest(&other, "vulkan", &c).is_err(),
        "공식 자산과 다름"
    );
    let mut dup = v.clone();
    dup["files"][1]["name"] = json!("GGML.dll");
    assert!(parse_manifest(&dup, "vulkan", &c).is_err(), "겹친 이름");
    let mut unsafe_name = v.clone();
    unsafe_name["files"][0]["name"] = json!("..\\x.dll");
    assert!(parse_manifest(&unsafe_name, "vulkan", &c).is_err());
    let mut short = v;
    short["files"][0]["sha256"] = json!("abc");
    assert!(parse_manifest(&short, "vulkan", &c).is_err());
}

#[test]
fn journal_paths() {
    let c = Catalog::official();
    let data = Path::new("C:/d");
    let j = Journal {
        variant: "cpu".into(),
        had_previous: true,
        previous_variant: Some("vulkan".into()),
        staging_dir: "C:/d/bin-install-1-2".into(),
        previous_dir: "C:/d/bin-previous-1-2".into(),
        target_dir: Path::new("C:/d").join("bin").to_string_lossy().into_owned(),
    };
    assert_eq!(Journal::parse(&j.to_value(), data, &c), Ok(j.clone()));
    let mut outside = j.to_value();
    outside["stagingDir"] = json!("C:/other/bin-install-1");
    assert!(Journal::parse(&outside, data, &c).is_err());
    let mut wrong_prefix = j.to_value();
    wrong_prefix["previousDir"] = json!("C:/d/models");
    assert!(Journal::parse(&wrong_prefix, data, &c).is_err());
    let mut target = j.to_value();
    target["targetDir"] = json!("C:/d/models");
    assert!(Journal::parse(&target, data, &c).is_err());
    let mut variant = j.to_value();
    variant["variant"] = json!("zz");
    assert!(Journal::parse(&variant, data, &c).is_err());
}

#[test]
fn stamp_args_and_sse() {
    let model = Asset {
        url: String::new(),
        file_name: "m.gguf".into(),
        sha256: H.into(),
        size: 9,
    };
    let s = stamp_value(&model, 1234);
    assert!(stamp_matches(&s, &model, 1234));
    assert!(!stamp_matches(&s, &model, 1235));
    let args = server_args("C:/m.gguf", 99);
    assert_eq!(args[..2], ["--model".to_string(), "C:/m.gguf".to_string()]);
    assert!(args.windows(2).any(|w| w == ["--n-gpu-layers", "99"]));
    assert!(args.windows(2).any(|w| w == ["--host", "127.0.0.1"]));
    let body: serde_json::Value = serde_json::from_str(&chat_body("S", "U")).unwrap();
    assert_eq!(
        (
            body["stream"].as_bool(),
            body["messages"][1]["content"].as_str()
        ),
        (Some(true), Some("U"))
    );

    let mut p = SseParser::default();
    let all = "data: {\"choices\":[{\"delta\":{\"content\":\"1. 판\"}}]}\n\ndata: {\"choices\":[{\"delta\":{\"content\":\"정\"}}]}\n: ping\ndata: {\"choices\":[{\"delta\":{}}]}\ndata: [DONE]\n";
    let bytes = all.as_bytes();
    let mut out = Vec::new();
    for chunk in bytes.chunks(5) {
        out.extend(p.push(chunk));
    }
    assert_eq!(out.concat(), "1. 판정");
}

#[test]
fn model_status_text() {
    assert_eq!(
        status_text(Some(42), false, false, false),
        "다운로드 중... 42%"
    );
    assert_eq!(
        status_text(None, true, true, true),
        "✅ 모델 및 llama-server 준비 완료"
    );
    assert_eq!(
        status_text(None, true, false, true),
        "⬇️ llama-server 안전 재설치 필요"
    );
    assert_eq!(
        status_text(None, false, false, false),
        "⬇️ 모델 및 llama-server 다운로드 필요"
    );
    assert_eq!(
        status_text(None, false, true, true),
        "⬇️ AI 모델 다운로드 필요"
    );
}
