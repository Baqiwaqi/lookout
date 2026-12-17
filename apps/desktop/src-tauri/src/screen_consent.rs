use gtk::{ButtonsType, DialogFlags, MessageDialog, MessageType, ResponseType, prelude::*};

pub(crate) fn confirm(parent: &gtk::ApplicationWindow, server: &str) -> bool {
    prompt(
        parent,
        "Share your entire desktop for this question?",
        &format!(
            "If the model requests it, Lookout will send one screenshot to {server}. It may include other windows and notifications."
        ),
        "Share once",
    )
}

pub(crate) fn confirm_live(parent: &gtk::ApplicationWindow, server: &str) -> bool {
    prompt(
        parent,
        "Start Live screen for 10 minutes?",
        &format!(
            "Lookout captures your entire desktop about once a second, including other windows and notifications. It keeps the latest image in memory.\n\nEnter lets {server} request one image per question. Ctrl+Enter sends text only. You can stop sharing at any time."
        ),
        "Start sharing",
    )
}

fn prompt(parent: &gtk::ApplicationWindow, title: &str, description: &str, accept: &str) -> bool {
    let dialog = MessageDialog::new(
        Some(parent),
        DialogFlags::MODAL | DialogFlags::DESTROY_WITH_PARENT,
        MessageType::Question,
        ButtonsType::None,
        title,
    );
    dialog.format_secondary_text(Some(description));
    dialog.add_buttons(&[
        ("Cancel", ResponseType::Cancel),
        (accept, ResponseType::Accept),
    ]);
    dialog.set_default_response(ResponseType::Cancel);
    let response = dialog.run();
    dialog.close();
    response == ResponseType::Accept
}
