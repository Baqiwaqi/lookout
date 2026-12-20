use crate::live_screen::Delivery;
use gtk::{ButtonsType, DialogFlags, MessageDialog, MessageType, ResponseType, prelude::*};

pub(crate) fn local(parent: &gtk::ApplicationWindow, live: bool) -> bool {
    let (title, action) = if live {
        ("Use Live screen locally for 10 minutes?", "Start locally")
    } else {
        ("Find this target on your desktop?", "Find locally")
    };
    let scope = if live {
        "Lookout captures your entire desktop about once a second. Enter searches the latest image and, for a command with several steps, a new image before each further step."
    } else {
        "Lookout captures your entire desktop once, including other windows and notifications."
    };
    let dialog = prompt(
        parent,
        title,
        &format!("{scope} Your question and screenshot stay on this PC."),
    );
    dialog.add_button(action, ResponseType::Accept);
    response(dialog) == ResponseType::Accept
}

pub(crate) fn confirm(parent: &gtk::ApplicationWindow, server: &str) -> bool {
    let dialog = prompt(
        parent,
        "Share your entire desktop for this question?",
        &format!(
            "If the model requests it, Lookout will send one screenshot to {server}. It may include other windows and notifications."
        ),
    );
    dialog.add_button("Share once", ResponseType::Accept);
    response(dialog) == ResponseType::Accept
}

pub(crate) fn confirm_live(
    parent: &gtk::ApplicationWindow,
    server: &str,
    codex: bool,
) -> Option<Delivery> {
    let options = if codex {
        "On request sends an image only if Codex asks. For a faster reply, Send with Enter attaches one image to every question you send with Enter or the arrow."
    } else {
        "Enter lets the model request the latest image."
    };
    let dialog = prompt(
        parent,
        "Start Live screen for 10 minutes?",
        &format!(
            "Lookout captures your entire desktop about once a second, including other windows and notifications. Only the latest image is available to {server}. During a task, Lookout also sends a new image before each further step.\n\n{options}\n\nCtrl+Enter sends text only. You can stop sharing at any time."
        ),
    );
    dialog.add_button(
        if codex { "On request" } else { "Start sharing" },
        ResponseType::Accept,
    );
    if codex {
        dialog.add_button("Send with Enter", ResponseType::Yes);
    }
    match response(dialog) {
        ResponseType::Yes if codex => Some(Delivery::WithQuestion),
        ResponseType::Accept => Some(Delivery::OnRequest),
        _ => None,
    }
}

fn prompt(parent: &gtk::ApplicationWindow, title: &str, description: &str) -> MessageDialog {
    let dialog = MessageDialog::new(
        Some(parent),
        DialogFlags::MODAL | DialogFlags::DESTROY_WITH_PARENT,
        MessageType::Question,
        ButtonsType::None,
        title,
    );
    dialog.format_secondary_text(Some(description));
    dialog.add_button("Cancel", ResponseType::Cancel);
    dialog
}

fn response(dialog: MessageDialog) -> ResponseType {
    dialog.set_default_response(ResponseType::Cancel);
    let response = dialog.run();
    dialog.close();
    response
}
