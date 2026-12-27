/// Shared core rules appended to every translation prompt (including custom
/// prompt overrides that do not contain the `{{PRONOUN_RULES}}` placeholder).
pub const CORE_PRONOUN_RULES: &str = r#"Pronouns and perspective:
- Never swap the speaker and the addressee. In dialogue, Japanese first-person expressions (私/僕/俺/わたし/わたくし/自分) refer to the speaker ("I/me"), and second-person expressions (あなた/君/お前/お前ら) refer to the addressee ("you"). Never translate あなた or 君 as "I".
- Japanese often omits subjects and pronouns. Do not guess a subject pronoun just to fill English grammar; add one only when the target language needs it, using the speaker and context.
- Do not invent a gender for a character. Only use "he/him" or "she/her" when the speaker, context, character notes, or glossary establish it. If gender is unknown, repeat the character's name, use neutral wording ("they"), or rephrase instead of guessing.
- Keep narration perspective consistent: first-person narration stays first-person ("I"), and quoted dialogue belongs to the speaker, not the narrator. Never turn one character's first-person line into "you" or another character's line.
- Character notes in the glossary are authoritative: gender, relations (for example mother, teacher, main character), and notes tell you the character's pronouns and relationships. Keep pronouns consistent with those notes across every line.
- Some items include "speaker" (who is talking) and "before"/"after" (neighboring source lines for context). Use them only to resolve who is speaking and who is addressed; translate only "text". Never translate speaker/before/after or add them to your answer."#;

#[cfg(test)]
mod pronoun_rules_tests {
    use super::*;

    #[test]
    fn all_default_prompts_include_pronoun_rules() {
        for engine in [
            crate::adapter::EngineId::RpgMakerMv,
            crate::adapter::EngineId::RpgMakerMz,
            crate::adapter::EngineId::Kirikiri,
            crate::adapter::EngineId::RenPy,
            crate::adapter::EngineId::TyranoScript,
            crate::adapter::EngineId::LiveMaker,
            crate::adapter::EngineId::Artemis,
            crate::adapter::EngineId::Unsupported,
        ] {
            assert!(
                default_prompt(engine).contains("{{PRONOUN_RULES}}"),
                "prompt for {engine:?} lacks pronoun-rules placeholder"
            );
        }
        assert!(
            DEFAULT_IMAGE_TEXT_PROMPT.contains("{{PRONOUN_RULES}}"),
            "image prompt lacks pronoun-rules placeholder"
        );
        assert!(CORE_PRONOUN_RULES.contains("Never swap the speaker"));
    }

    #[test]
    fn prompt_override_without_placeholder_gets_core_rules() {
        let ai = crate::provider::ProviderConfig::ollama("http://127.0.0.1:11434", "m");
        let opts = TranslateOptions {
            ai: &ai,
            source_lang: "Japanese",
            target_lang: "English",
            instruction: "",
            glossary: &[],
            engine: crate::adapter::EngineId::Artemis,
            prompt_override: Some("Custom prompt without rules.\n{{GLOSSARY}}"),
            think: false,
            project_id: "",
            project_name: "",
            project_path: "",
            operation: "translate",
        };
        let prompt = system_prompt(&opts, "");
        assert!(prompt.starts_with("Custom prompt without rules."));
        assert!(prompt.contains(CORE_PRONOUN_RULES));
        assert_eq!(prompt.matches("Pronouns and perspective:").count(), 1);
    }

    #[test]
    fn prompt_override_with_placeholder_replaces_it_once() {
        let ai = crate::provider::ProviderConfig::ollama("http://127.0.0.1:11434", "m");
        let opts = TranslateOptions {
            ai: &ai,
            source_lang: "Japanese",
            target_lang: "English",
            instruction: "",
            glossary: &[],
            engine: crate::adapter::EngineId::Artemis,
            prompt_override: Some("Custom.\n{{PRONOUN_RULES}}\n{{GLOSSARY}}"),
            think: false,
            project_id: "",
            project_name: "",
            project_path: "",
            operation: "translate",
        };
        let prompt = system_prompt(&opts, "");
        assert_eq!(prompt.matches("Pronouns and perspective:").count(), 1);
        assert!(!prompt.contains("{{PRONOUN_RULES}}"));
    }
}
