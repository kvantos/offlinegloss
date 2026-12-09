//! Chat template rendering (research R7): the model's own Jinja template from the GGUF
//! (`tokenizer.chat_template`), rendered with minijinja + Python-compatible methods.
//! llama.cpp's built-in matcher does not know newer formats such as Gemma 4's.

use minijinja::{Environment, Error, ErrorKind, context};
use offlinegloss_core::llm::ChatMessage;

const NAME: &str = "chat";

/// A compiled chat template.
pub struct ChatTemplate {
    env: Environment<'static>,
    bos: String,
    eos: String,
}

impl ChatTemplate {
    /// Compiles `source`; `bos`/`eos` are the model's special token texts.
    pub fn new(source: &str, bos: &str, eos: &str) -> Result<Self, Error> {
        let mut env = Environment::new();
        minijinja_contrib::add_to_environment(&mut env);
        env.set_unknown_method_callback(minijinja_contrib::pycompat::unknown_method_callback);
        env.add_function("raise_exception", |msg: String| -> Result<String, Error> {
            Err(Error::new(ErrorKind::InvalidOperation, msg))
        });
        env.add_template_owned(NAME, source.to_owned())?;
        Ok(Self {
            env,
            bos: bos.to_owned(),
            eos: eos.to_owned(),
        })
    }

    /// Renders `messages` with `add_generation_prompt = true` and thinking disabled.
    pub fn render(&self, messages: &[ChatMessage]) -> Result<String, Error> {
        let msgs: Vec<_> = messages
            .iter()
            .map(|m| context! { role => m.role.as_str(), content => &m.content })
            .collect();
        let template = self.env.get_template(NAME)?;
        let mut out = template.render(context! {
            messages => msgs,
            add_generation_prompt => true,
            enable_thinking => false,
            bos_token => &self.bos,
            eos_token => &self.eos,
        })?;
        // Templates with a thinking block but without the empty-block switch: disable it.
        if template.source().contains("<think>") && !out.trim_end().ends_with("</think>") {
            out.push_str("<think>\n\n</think>\n\n");
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn conversation() -> Vec<ChatMessage> {
        vec![
            ChatMessage::system("SYS"),
            ChatMessage::user("EXAMPLE"),
            ChatMessage::assistant("ANSWER"),
            ChatMessage::user("QUESTION"),
        ]
    }

    #[test]
    fn gemma4_template() {
        let t = ChatTemplate::new(
            include_str!("../tests/fixtures/gemma4.jinja"),
            "<bos>",
            "<eos>",
        )
        .unwrap();
        let p = t.render(&conversation()).unwrap();
        assert!(p.starts_with("<bos><|turn>system\nSYS"), "{p}");
        assert!(p.contains("EXAMPLE") && p.contains("ANSWER") && p.contains("QUESTION"));
        assert!(p.ends_with("<|turn>model\n"), "{p}");
        assert!(!p.contains("<|channel>thought"), "thinking is off");
    }

    #[test]
    fn qwen35_template() {
        let t = ChatTemplate::new(include_str!("../tests/fixtures/qwen35.jinja"), "", "").unwrap();
        let p = t.render(&conversation()).unwrap();
        assert!(p.starts_with("<|im_start|>system\nSYS<|im_end|>"), "{p}");
        assert!(p.contains("<|im_start|>assistant\nANSWER"));
        assert!(
            p.ends_with("<|im_start|>assistant\n<think>\n\n</think>\n\n"),
            "{p}"
        );
    }

    #[test]
    fn broken_templates_are_errors() {
        assert!(ChatTemplate::new("{% for %}", "", "").is_err());
        let t = ChatTemplate::new("{{ raise_exception('no system role') }}", "", "").unwrap();
        assert!(t.render(&conversation()).is_err());
    }
}
