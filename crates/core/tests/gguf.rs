//! 002 T012: GGUF header reader (research R4, R10; data-model.md §2 Models.meta).

use offlinegloss_core::CoreError;
use offlinegloss_core::llm::gguf;
use offlinegloss_core::test_util::llm::{GgufMeta, TestGguf};

fn reason(e: CoreError) -> String {
    match e {
        CoreError::InvalidData { reason, .. } => reason,
        other => panic!("expected InvalidData, got {other:?}"),
    }
}

#[test]
fn reads_qwen35_facts() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("q.gguf");
    let size = TestGguf::qwen35("Test Qwen").write(&path);
    let info = gguf::read(&path).unwrap();
    assert_eq!(info.version, 3);
    assert_eq!(info.name.as_deref(), Some("Test Qwen"));
    assert_eq!(info.file_size, size);
    assert_eq!(
        info.data_end, size,
        "data ends exactly at the end of the file"
    );
    let m = &info.meta;
    assert_eq!(m.arch, "qwen35");
    assert_eq!(
        (m.n_layer, m.n_layer_kv),
        (8, 2),
        "full attention every 4th layer"
    );
    assert_eq!((m.n_head_kv, m.key_length, m.value_length), (2, 64, 64));
    assert_eq!(m.n_ctx_train, 32768);
    assert!(m.has_chat_template);
    assert!(info.chat_template.unwrap().contains("im_start"));
    // 2 layers × 4096 ctx × 2 heads × (64 + 64) × 2 bytes
    assert_eq!(m.kv_bytes(4096), 2 * 4096 * 2 * 128 * 2);
    gguf::read(&path).unwrap().validate(&path).unwrap();
}

#[test]
fn gemma4_counts_only_own_full_attention_layers() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("g.gguf");
    TestGguf::gemma4("Test Gemma").write(&path);
    let m = gguf::read(&path).unwrap().meta;
    // 10 layers, last 4 share KV: own layers 0–5; full attention at 4 → 1 layer.
    assert_eq!(
        (m.arch.as_str(), m.n_layer, m.n_layer_kv),
        ("gemma4", 10, 1)
    );
}

#[test]
fn unknown_layout_counts_all_layers_and_derives_head_size() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("l.gguf");
    let mut g = TestGguf::qwen35("x");
    g.remove("qwen35.full_attention_interval")
        .remove("qwen35.attention.key_length")
        .remove("qwen35.attention.value_length")
        .set(
            "qwen35.attention.head_count_kv",
            GgufMeta::U32Array(vec![1, 4, 2]),
        );
    g.write(&path);
    let m = gguf::read(&path).unwrap().meta;
    assert_eq!(m.n_layer_kv, 8);
    assert_eq!(m.n_head_kv, 4, "per-layer arrays use the largest value");
    assert_eq!(
        (m.key_length, m.value_length),
        (64, 64),
        "embedding 512 / 8 heads"
    );
}

#[test]
fn rejects_bad_magic_and_version() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("bad.gguf");
    std::fs::write(&path, b"PK\x03\x04 this is a zip").unwrap();
    assert!(reason(gguf::read(&path).unwrap_err()).contains("not a GGUF"));

    let mut g = TestGguf::qwen35("x");
    g.version = 9;
    g.write(&path);
    assert!(reason(gguf::read(&path).unwrap_err()).contains("version 9"));
}

#[test]
fn rejects_truncated_header_and_data() {
    let dir = tempfile::tempdir().unwrap();
    let full = dir.path().join("full.gguf");
    let size = TestGguf::qwen35("x").write(&full);
    let bytes = std::fs::read(&full).unwrap();

    let header_cut = dir.path().join("h.gguf");
    std::fs::write(&header_cut, &bytes[..60]).unwrap();
    assert!(reason(gguf::read(&header_cut).unwrap_err()).contains("truncated"));

    let data_cut = dir.path().join("d.gguf");
    std::fs::write(&data_cut, &bytes[..size as usize - 100]).unwrap();
    let info = gguf::read(&data_cut).unwrap();
    assert!(reason(info.validate(&data_cut).unwrap_err()).contains("truncated"));
}

#[test]
fn validation_rules() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("m.gguf");

    let mut g = TestGguf::qwen35("x");
    g.remove("tokenizer.chat_template");
    g.write(&path);
    let info = gguf::read(&path).unwrap();
    assert!(!info.meta.has_chat_template);
    assert!(reason(info.validate(&path).unwrap_err()).contains("chat template"));

    let mut g = TestGguf::qwen35("x");
    g.set("general.architecture", GgufMeta::Str("clip".into()));
    g.write(&path);
    let e = gguf::read(&path).unwrap().validate(&path).unwrap_err();
    assert!(reason(e).contains("unsupported model architecture 'clip'"));
}

// ------------------------------------------------------------------ 007 T028

/// data-model.md §4: an encoder-decoder (`t5`) GGUF with `<2xx>` language tokens is a
/// translation-only model; without them it still needs a chat template.
#[test]
fn t5_with_language_tokens_is_translation_only() {
    use offlinegloss_core::llm::{ModelKind, PromptFormat};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("m.gguf");
    TestGguf::madlad("Test MADLAD").write(&path);
    let info = gguf::read(&path).unwrap();
    assert_eq!(info.meta.arch, "t5");
    assert_eq!(
        (info.meta.kind, info.meta.prompt_format),
        (ModelKind::Translation, PromptFormat::LangTag)
    );
    assert!(!info.meta.has_chat_template);
    info.validate(&path).unwrap();

    // t5 without language tokens and without a chat template: rejected as in 002.
    let mut plain = TestGguf::madlad("Plain T5");
    plain.set(
        "tokenizer.ggml.tokens",
        GgufMeta::StrArray(vec!["<pad>".into(), "a".into(), "<2>".into()]),
    );
    plain.write(&path);
    let info = gguf::read(&path).unwrap();
    assert_eq!(info.meta.kind, ModelKind::General);
    assert!(reason(info.validate(&path).unwrap_err()).contains("chat template"));

    // Chat models are unchanged.
    TestGguf::qwen35("Q").write(&path);
    let info = gguf::read(&path).unwrap();
    assert_eq!(
        (info.meta.kind, info.meta.prompt_format),
        (ModelKind::General, PromptFormat::Chat)
    );
}

/// T038: the import estimate for MADLAD-400 3B covers the spike's measured 3.26 GB peak
/// at the 1024-token context of `lang_tag` models (research R1, R3).
#[test]
fn t5_memory_estimate_covers_the_measured_peak() {
    use offlinegloss_core::llm::memory;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("m.gguf");
    TestGguf::madlad("M").write(&path);
    let mut meta = gguf::read(&path).unwrap().meta;
    // The real file's header (madlad400-3b-mt-q4_k_m.gguf).
    meta.n_layer = 32;
    meta.n_layer_kv = 32;
    meta.n_head_kv = 16;
    meta.key_length = 128;
    meta.value_length = 128;
    let est = memory::estimate_file(1_858_124_864, &meta, 1024);
    assert!(est >= 3_260_000_000, "{est}");
    assert!(est <= 4_000_000_000, "{est}");
}
