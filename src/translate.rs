use crate::transcribe::Cue;
use fxtranslate::cache::Cache;
use fxtranslate::fetch::NetworkFetch;
use fxtranslate::loader::load_translation;
use serde::Serialize;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

pub struct TranslateLang {
    pub code: &'static str,
    pub label_en: &'static str,
    pub label_ar: &'static str,
}

pub const TRANSLATE_LANGS: &[TranslateLang] = &[
    TranslateLang { code: "ar", label_en: "Arabic (AR)", label_ar: "العربية (AR)" },
    TranslateLang { code: "en", label_en: "English (EN)", label_ar: "الإنجليزية (EN)" },
    TranslateLang { code: "tr", label_en: "Turkish (TR)", label_ar: "التركية (TR)" },
    TranslateLang { code: "fr", label_en: "French (FR)", label_ar: "الفرنسية (FR)" },
    TranslateLang { code: "de", label_en: "German (DE)", label_ar: "الألمانية (DE)" },
    TranslateLang { code: "es", label_en: "Spanish (ES)", label_ar: "الإسبانية (ES)" },
    TranslateLang { code: "it", label_en: "Italian (IT)", label_ar: "الإيطالية (IT)" },
    TranslateLang { code: "pt", label_en: "Portuguese (PT)", label_ar: "البرتغالية (PT)" },
    TranslateLang { code: "ru", label_en: "Russian (RU)", label_ar: "الروسية (RU)" },
    TranslateLang { code: "uk", label_en: "Ukrainian (UK)", label_ar: "الأوكرانية (UK)" },
    TranslateLang { code: "fa", label_en: "Persian (FA)", label_ar: "الفارسية (FA)" },
    TranslateLang { code: "id", label_en: "Indonesian (ID)", label_ar: "الإندونيسية (ID)" },
    TranslateLang { code: "pl", label_en: "Polish (PL)", label_ar: "البولندية (PL)" },
    TranslateLang { code: "nl", label_en: "Dutch (NL)", label_ar: "الهولندية (NL)" },
    TranslateLang { code: "cs", label_en: "Czech (CS)", label_ar: "التشيكية (CS)" },
    TranslateLang { code: "sv", label_en: "Swedish (SV)", label_ar: "السويدية (SV)" },
    TranslateLang { code: "da", label_en: "Danish (DA)", label_ar: "الدنماركية (DA)" },
    TranslateLang { code: "nb", label_en: "Norwegian (NB)", label_ar: "النرويجية (NB)" },
    TranslateLang { code: "fi", label_en: "Finnish (FI)", label_ar: "الفنلندية (FI)" },
    TranslateLang { code: "hu", label_en: "Hungarian (HU)", label_ar: "المجرية (HU)" },
    TranslateLang { code: "el", label_en: "Greek (EL)", label_ar: "اليونانية (EL)" },
    TranslateLang { code: "he", label_en: "Hebrew (HE)", label_ar: "العبرية (HE)" },
    TranslateLang { code: "vi", label_en: "Vietnamese (VI)", label_ar: "الفيتنامية (VI)" },
    TranslateLang { code: "zh", label_en: "Chinese (ZH)", label_ar: "الصينية (ZH)" },
    TranslateLang { code: "ja", label_en: "Japanese (JA)", label_ar: "اليابانية (JA)" },
    TranslateLang { code: "ko", label_en: "Korean (KO)", label_ar: "الكورية (KO)" },
    TranslateLang { code: "bg", label_en: "Bulgarian (BG)", label_ar: "البلغارية (BG)" },
    TranslateLang { code: "hr", label_en: "Croatian (HR)", label_ar: "الكرواتية (HR)" },
    TranslateLang { code: "ro", label_en: "Romanian (RO)", label_ar: "الرومانية (RO)" },
    TranslateLang { code: "sk", label_en: "Slovak (SK)", label_ar: "السلوفاكية (SK)" },
    TranslateLang { code: "sl", label_en: "Slovenian (SL)", label_ar: "السلوفينية (SL)" },
    TranslateLang { code: "sr", label_en: "Serbian (SR)", label_ar: "الصربية (SR)" },
    TranslateLang { code: "et", label_en: "Estonian (ET)", label_ar: "الإستونية (ET)" },
    TranslateLang { code: "lt", label_en: "Lithuanian (LT)", label_ar: "الليتوانية (LT)" },
    TranslateLang { code: "lv", label_en: "Latvian (LV)", label_ar: "اللاتفية (LV)" },
    TranslateLang { code: "ca", label_en: "Catalan (CA)", label_ar: "القطلونية (CA)" },
];

#[derive(Clone, Debug, Serialize)]
pub struct TranslateLangItem {
    pub code: String,
    pub label_en: String,
    pub label_ar: String,
}

pub fn translate_catalog() -> Vec<TranslateLangItem> {
    TRANSLATE_LANGS
        .iter()
        .map(|l| TranslateLangItem {
            code: l.code.to_string(),
            label_en: l.label_en.to_string(),
            label_ar: l.label_ar.to_string(),
        })
        .collect()
}

pub fn normalize_fx_code(code: &str) -> String {
    let lower = code.trim().to_ascii_lowercase().replace('_', "-");
    let base = lower.split('-').next().unwrap_or(&lower);
    match base {
        "no" => "nb".to_string(),
        "yue" => "zh".to_string(),
        other => other.to_string(),
    }
}

pub fn translate_cues(
    cues: &[Cue],
    src_lang: &str,
    trg_lang: &str,
    cache_dir: &Path,
    cancel: &AtomicBool,
    on_progress: impl Fn(f32, &str, Vec<(usize, String)>),
) -> Result<(Vec<String>, Option<String>), String> {
    let src = normalize_fx_code(src_lang);
    let trg = normalize_fx_code(trg_lang);
    if src == trg {
        return Err(format!(
            "Source and target languages are identical ({src})."
        ));
    }
    if cues.is_empty() {
        return Ok((Vec::new(), None));
    }

    on_progress(
        5.0,
        &format!("Loading offline translation model ({src} → {trg})..."),
        Vec::new(),
    );

    let cache = Cache::with_root(cache_dir.to_path_buf());
    let fetch = NetworkFetch::new();
    let engine = load_translation(&fetch, &cache, &src, &trg)
        .map_err(|e| format!("Failed to load fxtranslate model ({src} → {trg}): {e}"))?;

    let pivot = engine.pivot().map(|s| s.to_string());
    let route_desc = match &pivot {
        Some(p) => format!("{src} → {p} → {trg}"),
        None => format!("{src} → {trg}"),
    };

    on_progress(
        15.0,
        &format!("Translating offline ({route_desc})..."),
        Vec::new(),
    );

    let total = cues.len();
    let mut results: Vec<String> = Vec::with_capacity(total);
    let batch_size = 8;

    for (bi, chunk) in cues.chunks(batch_size).enumerate() {
        if cancel.load(Ordering::Relaxed) {
            return Err("Translation cancelled.".to_string());
        }
        let mut updates = Vec::with_capacity(chunk.len());
        for cue in chunk {
            let trimmed = cue.text.trim();
            let translated = if trimmed.is_empty() {
                String::new()
            } else {
                engine.translate_long(trimmed)
            };
            updates.push((cue.id, translated.clone()));
            results.push(translated);
        }
        let done = ((bi + 1) * batch_size).min(total);
        let pct = 15.0 + (done as f32 / total as f32) * 85.0;
        on_progress(
            pct,
            &format!("Translating ({route_desc}): {done} / {total}"),
            updates,
        );
    }

    Ok((results, pivot))
}
