use gpui::App;
use std::ops::Range;

pub(crate) struct Spelling {
    pub range_utf16: Range<usize>,
    pub guesses: Vec<String>,
}

pub(crate) fn misspelling(text: &str, offset_utf16: usize) -> Option<Spelling> {
    #[cfg(target_os = "macos")]
    return native::misspelling(text, offset_utf16);
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (text, offset_utf16);
        None
    }
}

#[cfg(test)]
thread_local! {
    static LEARNED_WORD: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
pub(crate) fn take_learned_word() -> Option<String> {
    LEARNED_WORD.with(|word| word.borrow_mut().take())
}

pub(crate) fn learn(word: &str) {
    #[cfg(test)]
    LEARNED_WORD.with(|learned| *learned.borrow_mut() = Some(word.to_string()));
    #[cfg(all(not(test), target_os = "macos"))]
    native::learn(word);
    #[cfg(all(not(test), not(target_os = "macos")))]
    let _ = word;
}

/// Reports whether this app's native speech session is active.
pub fn is_speaking(cx: &App) -> bool {
    #[cfg(target_os = "macos")]
    return native::is_speaking(cx);
    #[cfg(not(target_os = "macos"))]
    {
        let _ = cx;
        false
    }
}

pub(crate) fn speak(text: &str, cx: &mut App) -> anyhow::Result<()> {
    #[cfg(target_os = "macos")]
    return native::speak(text, cx);
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (text, cx);
        anyhow::bail!("Speech requires macOS")
    }
}

/// Stops speech started from a composer or transcript selection.
pub fn stop_speaking(cx: &mut App) {
    #[cfg(target_os = "macos")]
    native::stop_speaking(cx);
    #[cfg(not(target_os = "macos"))]
    let _ = cx;
}

#[cfg(target_os = "macos")]
#[allow(deprecated)]
mod native {
    use super::*;
    use objc2::AnyThread as _;
    use objc2::rc::Retained;
    use objc2_app_kit::{NSSpeechSynthesizer, NSSpellChecker};
    use objc2_foundation::{NSInteger, NSString};

    #[derive(Default)]
    struct Speech {
        synthesizer: Option<Retained<NSSpeechSynthesizer>>,
        monitor: Option<gpui::Task<()>>,
    }
    impl gpui::Global for Speech {}

    pub(super) fn is_speaking(cx: &App) -> bool {
        cx.try_global::<Speech>()
            .and_then(|state| state.synthesizer.as_ref())
            .is_some_and(|synthesizer| synthesizer.isSpeaking())
    }

    fn synthesizer() -> anyhow::Result<Retained<NSSpeechSynthesizer>> {
        use anyhow::Context as _;
        NSSpeechSynthesizer::initWithVoice(NSSpeechSynthesizer::alloc(), None)
            .context("The native speech synthesizer is unavailable")
    }

    pub(super) fn speak(text: &str, cx: &mut App) -> anyhow::Result<()> {
        if text.is_empty() {
            return Ok(());
        }
        let state = cx.default_global::<Speech>();
        state.monitor = None;
        if state.synthesizer.is_none() {
            state.synthesizer = Some(synthesizer()?);
        }
        let synthesizer = state.synthesizer.as_ref().expect("speech synthesizer");
        synthesizer.stopSpeaking();
        let started = synthesizer.startSpeakingString(&NSString::from_str(text));
        anyhow::ensure!(started, "The native speech synthesizer could not start");
        cx.refresh_windows();
        let monitor = cx.spawn(async |cx| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(100))
                    .await;
                if !cx.update(|cx| is_speaking(cx)) {
                    cx.update(|cx| cx.refresh_windows());
                    break;
                }
            }
        });
        cx.global_mut::<Speech>().monitor = Some(monitor);
        Ok(())
    }

    pub(super) fn stop_speaking(cx: &mut App) {
        if cx.has_global::<Speech>() {
            let state = cx.global_mut::<Speech>();
            state.monitor = None;
            if let Some(synthesizer) = &state.synthesizer {
                synthesizer.stopSpeaking();
            }
            cx.refresh_windows();
        }
    }

    pub(super) fn misspelling(text: &str, offset: usize) -> Option<Spelling> {
        let checker = NSSpellChecker::sharedSpellChecker();
        let text = NSString::from_str(text);
        let length = text.length();
        if offset > length {
            return None;
        }
        let mut start = 0usize;
        while start < length {
            let range = unsafe {
                checker
                    .checkSpellingOfString_startingAt_language_wrap_inSpellDocumentWithTag_wordCount(
                        &text,
                        start as NSInteger,
                        None,
                        false,
                        0,
                        std::ptr::null_mut(),
                    )
            };
            let end = range.location.checked_add(range.length)?;
            if range.length == 0 || end > length || end <= start || offset < range.location {
                return None;
            }
            if offset <= end {
                let guesses = checker.guessesForWordRange_inString_language_inSpellDocumentWithTag(
                    range, &text, None, 0,
                );
                let mut values = Vec::new();
                if let Some(guesses) = guesses {
                    let count = guesses.count();
                    values.reserve(count);
                    for index in 0..count {
                        let guess = guesses.objectAtIndex(index);
                        values.push(guess.to_string());
                    }
                }
                return Some(Spelling {
                    range_utf16: range.location..end,
                    guesses: values,
                });
            }
            start = end;
        }
        None
    }

    #[cfg(not(test))]
    pub(super) fn learn(word: &str) {
        if word.is_empty() {
            return;
        }
        let checker = NSSpellChecker::sharedSpellChecker();
        checker.learnWord(&NSString::from_str(word));
    }

    #[cfg(test)]
    #[test]
    fn speech_stops_without_audible_output() {
        std::panic::set_hook(Box::new(|info| {
            eprintln!("{info}");
            std::process::exit(101);
        }));
        let cx = gpui::TestAppContext::single();
        cx.update(|cx| {
            let synthesizer = synthesizer().expect("native speech service");
            synthesizer.setVolume(0.0);
            cx.set_global(Speech {
                synthesizer: Some(synthesizer),
                monitor: None,
            });
            speak("This is a silent native speech test.", cx).expect("start native speech");
            assert!(is_speaking(cx));
            stop_speaking(cx);
            assert!(!is_speaking(cx));
        });
    }
}
