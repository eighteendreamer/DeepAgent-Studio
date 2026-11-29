use gpui_kit::{App, ClipboardItem, SharedString, Window};

gpui_kit::actions!(navigation, [ReturnFromRemote, ComposeAutomation]);

const PROJECT_URL: &str = "https://github.com/eighteendreamer/DeepAgent-Studio";

/// A finite set of host actions. Runtime operations must reuse the existing
/// permission/AppCore boundary, rather than adding arbitrary execution.
pub enum HostAction {
    CopyText {
        value: SharedString,
        confirmation: SharedString,
    },
    OpenRepository(Repository),
}

#[derive(Clone, Copy)]
pub enum Repository {
    Project,
    Eighteen,
    Designer,
}

impl Repository {
    pub fn url(self) -> &'static str {
        match self {
            Self::Project => PROJECT_URL,
            Self::Eighteen => "https://github.com/eighteendreamer",
            Self::Designer => "https://github.com/leishifu666",
        }
    }
}

pub fn dispatch(action: HostAction, window: &mut Window, cx: &mut App) {
    match action {
        HostAction::CopyText {
            value,
            confirmation,
        } => {
            copy_text(value, confirmation, window, cx);
        }
        HostAction::OpenRepository(repository) => cx.open_url(repository.url()),
    }
}

/// GPUI's write API returns no error. Read back the exact value before claiming
/// success; never log clipboard contents or a contact value on failure.
pub fn copy_text(
    value: SharedString,
    confirmation: SharedString,
    window: &mut Window,
    cx: &mut App,
) -> bool {
    cx.write_to_clipboard(ClipboardItem::new_string(value.to_string()));
    if cx
        .read_from_clipboard()
        .and_then(|item| item.text())
        .as_deref()
        == Some(value.as_ref())
    {
        crate::feedback::success(confirmation, window, cx);
        true
    } else {
        crate::feedback::error("Clipboard copy failed. Please retry.", window, cx);
        false
    }
}
