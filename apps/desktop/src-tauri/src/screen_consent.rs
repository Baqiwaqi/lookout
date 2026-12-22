use crate::live_screen::StepConsent;
use gtk::{ButtonsType, DialogFlags, MessageDialog, MessageType, ResponseType, prelude::*};

const TITLE: &str = "Start a Lookout session for 30 minutes?";
const CAPTURE: &str = "Lookout captures your entire desktop about once a second, including other windows and notifications.";
const CHOICE: &str = "Choose whether Lookout asks before each click, scroll, typed line, key press and opened application, or carries them out without asking during this session. You can stop a task in the Lookout window and end the session at any time.";

pub(crate) enum Recipient<'a> {
    Codex,
    Chat { server: &'a str },
    Local,
}

pub(crate) fn start_session(
    parent: &gtk::ApplicationWindow,
    recipient: &Recipient,
) -> Option<StepConsent> {
    let dialog = MessageDialog::new(
        Some(parent),
        DialogFlags::MODAL | DialogFlags::DESTROY_WITH_PARENT,
        MessageType::Question,
        ButtonsType::None,
        TITLE,
    );
    dialog.format_secondary_text(Some(&description(recipient)));
    dialog.add_button("Cancel", ResponseType::Cancel);
    dialog.add_button("Ask before each step", ResponseType::Accept);
    dialog.add_button("Allow all steps", ResponseType::Yes);
    dialog.set_default_response(ResponseType::Cancel);
    let response = dialog.run();
    dialog.close();
    choice(response)
}

fn choice(response: ResponseType) -> Option<StepConsent> {
    match response {
        ResponseType::Accept => Some(StepConsent::AskEach),
        ResponseType::Yes => Some(StepConsent::AllowAll),
        _ => None,
    }
}

fn description(recipient: &Recipient) -> String {
    let destination = match recipient {
        Recipient::Codex => "The latest image is sent to OpenAI via Codex with every request, and a new image before each further step of a task.".to_owned(),
        Recipient::Chat { server } => format!(
            "The model at {server} can request the latest image, and a new image is sent before each further step of a task."
        ),
        Recipient::Local => "Your questions and images stay on this PC.".to_owned(),
    };
    format!("{CAPTURE} {destination}\n\n{CHOICE}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_provider_names_where_the_images_go() {
        let codex = description(&Recipient::Codex);
        let chat = description(&Recipient::Chat {
            server: "http://127.0.0.1:11434/v1",
        });
        let local = description(&Recipient::Local);
        assert!(codex.contains("sent to OpenAI via Codex with every request"));
        assert!(chat.contains("The model at http://127.0.0.1:11434/v1 can request"));
        assert!(local.contains("stay on this PC"));
        for text in [codex, chat, local] {
            assert!(text.starts_with(CAPTURE));
            assert!(text.ends_with(CHOICE));
        }
    }

    #[test]
    fn only_the_two_start_buttons_start_a_session() {
        assert_eq!(choice(ResponseType::Accept), Some(StepConsent::AskEach));
        assert_eq!(choice(ResponseType::Yes), Some(StepConsent::AllowAll));
        for response in [
            ResponseType::Cancel,
            ResponseType::DeleteEvent,
            ResponseType::None,
            ResponseType::Reject,
        ] {
            assert_eq!(choice(response), None);
        }
    }
}
