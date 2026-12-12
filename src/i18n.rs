use std::sync::atomic::{AtomicU8, Ordering};

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    #[default]
    Auto,
    Ru,
    En,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    Ru,
    En,
}

static CURRENT: AtomicU8 = AtomicU8::new(0);

pub fn resolve(setting: Language) -> Lang {
    match setting {
        Language::Auto => system_lang(),
        Language::Ru => Lang::Ru,
        Language::En => Lang::En,
    }
}

pub fn system_lang() -> Lang {
    let id = unsafe { windows::Win32::Globalization::GetUserDefaultUILanguage() };
    let primary = id & 0x03ff;
    const RUSSIAN_LIKE: [u16; 14] = [
        0x19, // ru
        0x22, // uk
        0x23, // be
        0x02, // bg
        0x1a, // sr
        0x2f, // mk
        0x3f, // kk
        0x40, // ky
        0x28, // tg
        0x44, // tt
        0x6d, // ba
        0x50, // mn
        0x2b, // hy (Russian is widely used)
        0x37, // ka
    ];
    if RUSSIAN_LIKE.contains(&primary) {
        Lang::Ru
    } else {
        Lang::En
    }
}

pub fn set(lang: Lang) {
    CURRENT.store(if lang == Lang::Ru { 1 } else { 0 }, Ordering::Relaxed);
}

pub fn is_ru() -> bool {
    CURRENT.load(Ordering::Relaxed) == 1
}

pub fn t<'a>(en: &'a str, ru: &'a str) -> &'a str {
    if is_ru() { ru } else { en }
}

pub fn choose(en: String, ru: String) -> String {
    if is_ru() { ru } else { en }
}

#[macro_export]
macro_rules! trf {
    ($en:literal, $ru:literal) => {
        if $crate::i18n::is_ru() {
            format!($ru)
        } else {
            format!($en)
        }
    };
    ($en:literal, $ru:literal, $($arg:tt)+) => {
        if $crate::i18n::is_ru() {
            format!($ru, $($arg)+)
        } else {
            format!($en, $($arg)+)
        }
    };
}
