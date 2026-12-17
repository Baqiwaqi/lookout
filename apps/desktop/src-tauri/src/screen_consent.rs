use gtk::{ButtonsType, DialogFlags, MessageDialog, MessageType, ResponseType, prelude::*};

pub(crate) fn confirm(parent: &gtk::ApplicationWindow, server: &str) -> bool {
    let dialog = MessageDialog::new(
        Some(parent),
        DialogFlags::MODAL | DialogFlags::DESTROY_WITH_PARENT,
        MessageType::Question,
        ButtonsType::None,
        "Share your entire desktop for this question?",
    );
    dialog.format_secondary_text(Some(&format!(
        "If the model requests it, Lookout will send one screenshot to {server}. It may include other windows and notifications."
    )));
    dialog.add_buttons(&[
        ("Cancel", ResponseType::Cancel),
        ("Share once", ResponseType::Accept),
    ]);
    dialog.set_default_response(ResponseType::Cancel);
    let response = dialog.run();
    dialog.close();
    response == ResponseType::Accept
}
