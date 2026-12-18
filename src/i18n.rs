//! Runtime interface language. English is the default; Chinese is opt-in.

use std::sync::atomic::{AtomicU8, Ordering::Relaxed};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum Lang {
    #[default]
    En = 0,
    Zh = 1,
}

static CURRENT: AtomicU8 = AtomicU8::new(Lang::En as u8);

impl Lang {
    pub fn code(self) -> &'static str {
        match self {
            Lang::En => "en",
            Lang::Zh => "zh",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text.trim().to_ascii_lowercase().as_str() {
            "en" | "en-us" | "en-gb" | "english" => Some(Lang::En),
            "zh" | "zh-cn" | "zh-hans" | "chinese" | "中文" => Some(Lang::Zh),
            _ => None,
        }
    }

    pub fn pick(self, en: &'static str, zh: &'static str) -> &'static str {
        match self {
            Lang::En => en,
            Lang::Zh => zh,
        }
    }
}

pub fn current() -> Lang {
    if CURRENT.load(Relaxed) == Lang::Zh as u8 {
        Lang::Zh
    } else {
        Lang::En
    }
}

pub fn set(lang: Lang) {
    CURRENT.store(lang as u8, Relaxed);
}

pub fn is_zh() -> bool {
    current() == Lang::Zh
}

/// Pick the runtime-language text. English is the default.
pub fn tr(en: &'static str, zh: &'static str) -> &'static str {
    current().pick(en, zh)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn english_is_default_and_aliases_parse() {
        assert_eq!(Lang::default(), Lang::En);
        assert_eq!(Lang::En.code(), "en");
        assert_eq!(Lang::parse("EN"), Some(Lang::En));
        assert_eq!(Lang::parse("en-US"), Some(Lang::En));
        assert_eq!(Lang::parse("ZH-cn"), Some(Lang::Zh));
        assert_eq!(Lang::parse("中文"), Some(Lang::Zh));
        assert_eq!(Lang::parse("fr"), None);
        assert_eq!(Lang::En.pick("Hello", "你好"), "Hello");
        assert_eq!(Lang::Zh.pick("Hello", "你好"), "你好");
    }
}
