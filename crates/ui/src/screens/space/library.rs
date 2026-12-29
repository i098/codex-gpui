//! Space ▸ `Files`: the original's `LibraryPage` (`library-page-*`, which the desktop app
//! shows in Space). Files and folders from `/files/library/nodes` and `POST /files/library`,
//! with search, source and file-type filters, the `Suggested` and `Images` tabs, Favorites,
//! Trash, multi-select, rename, move, new folder, folder and permanent deletion, the file
//! preview pane (`library-file-route-*`), and sharing (`dialog-d457*`, `/library/share/*`).

use super::{SpacePage, button};
use crate::{
    confirmation::{Confirmation, Outcome},
    focus,
    icon::icon,
    motion, text,
};
use gpui::{
    Anchor, Animation, AnimationExt as _, AppContext as _, ClipboardItem, Context, Div,
    Focusable as _, InteractiveElement, IntoElement, KeyDownEvent, MouseButton, ParentElement,
    SharedString, Stateful, StatefulInteractiveElement as _, Styled, Window, anchored, deferred,
    div, prelude::FluentBuilder as _, px, relative,
};
use std::time::Duration;
use theme::ActiveTheme as _;

/// `libraryNext.tabs.*` and `library.tabs.favorites`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    All,
    Suggested,
    Images,
    Folders,
    Favorites,
}

impl Tab {
    pub const ALL: [Tab; 5] = [
        Tab::All,
        Tab::Suggested,
        Tab::Images,
        Tab::Folders,
        Tab::Favorites,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Tab::All => "All",
            Tab::Suggested => "Suggested",
            Tab::Images => "Images",
            Tab::Folders => "Folders",
            Tab::Favorites => "Favorites",
        }
    }
}

/// `libraryNext.filters.*`: the file-type and source filters of `na()` in `library-page-*`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Category {
    Images,
    Documents,
    Spreadsheets,
    Presentations,
    Pdfs,
}

impl Category {
    pub const ALL: [Category; 5] = [
        Category::Images,
        Category::Documents,
        Category::Spreadsheets,
        Category::Presentations,
        Category::Pdfs,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Category::Images => "images",
            Category::Documents => "documents",
            Category::Spreadsheets => "spreadsheets",
            Category::Presentations => "presentations",
            Category::Pdfs => "pdfs",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Category::Images => "Images",
            Category::Documents => "Documents",
            Category::Spreadsheets => "Spreadsheets",
            Category::Presentations => "Presentations",
            Category::Pdfs => "PDFs",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Uploaded,
    Generated,
}

impl Source {
    pub const ALL: [Source; 2] = [Source::Uploaded, Source::Generated];

    pub fn key(self) -> &'static str {
        match self {
            Source::Uploaded => "uploaded",
            Source::Generated => "generated",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Source::Uploaded => "Uploaded",
            Source::Generated => "Generated",
        }
    }
}

/// One Library file or folder, as the original's `Kyr` and `/files/library/nodes` map it.
#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    pub id: String,
    pub name: String,
    pub folder: bool,
    pub parent: Option<String>,
    pub file_id: Option<String>,
    /// `favorite_id` of the item's Favorite; `Some` when it is in Favorites.
    pub favorite_id: Option<String>,
    pub size: Option<u64>,
    pub mime_type: Option<String>,
    pub extension: Option<String>,
    pub category: Option<String>,
    pub source: Option<String>,
    pub download_url: Option<String>,
    pub thumbnail_url: Option<String>,
    pub updated_at: Option<String>,
}

impl Node {
    /// The row's second line: `Folder` or `File · 248 KB`.
    pub fn subtitle(&self) -> String {
        if self.folder {
            "Folder".into()
        } else if let Some(size) = self.size {
            format!("File · {}", format_size(size))
        } else {
            "File".into()
        }
    }

    pub fn is_image(&self) -> bool {
        self.category.as_deref() == Some("image")
            || self
                .mime_type
                .as_deref()
                .is_some_and(|m| m.starts_with("image/"))
            || self.extension.as_deref().is_some_and(|ext| {
                matches!(
                    ext.to_ascii_lowercase().as_str(),
                    "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "bmp" | "ico" | "avif"
                )
            })
    }

    /// The extension shown on the preview's file card (`PDF`, `XLSX`, `TXT`).
    pub fn type_label(&self) -> String {
        if let Some(ext) = &self.extension
            && !ext.is_empty()
        {
            return ext.to_ascii_uppercase();
        }
        if let Some(name) = self.name.rsplit_once('.').map(|(_, ext)| ext)
            && !name.is_empty()
            && name.len() <= 5
        {
            return name.to_ascii_uppercase();
        }
        "FILE".into()
    }
}

pub fn format_size(bytes: u64) -> String {
    const KB: f64 = 1024.;
    const MB: f64 = KB * 1024.;
    const GB: f64 = MB * 1024.;
    let value = bytes as f64;
    if value >= GB {
        format!("{:.1} GB", value / GB)
    } else if value >= MB {
        format!("{:.1} MB", value / MB)
    } else if value >= KB {
        format!("{:.0} KB", value / KB)
    } else {
        format!("{bytes} B")
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Items {
    #[default]
    Loading,
    Ready(Vec<Node>),
    Failed,
}

/// A file read for the preview pane (`/files/library/files/{id}`).
#[derive(Clone, Debug, PartialEq)]
pub struct PreviewFile {
    pub id: String,
    pub name: String,
    pub size: Option<u64>,
    pub mime_type: Option<String>,
    pub extension: Option<String>,
    pub category: Option<String>,
    pub source: Option<String>,
    pub download_url: Option<String>,
    pub thumbnail_url: Option<String>,
    pub updated_at: Option<String>,
}

impl PreviewFile {
    pub fn is_image(&self) -> bool {
        self.category.as_deref() == Some("image")
            || self
                .mime_type
                .as_deref()
                .is_some_and(|m| m.starts_with("image/"))
            || self.extension.as_deref().is_some_and(|ext| {
                matches!(
                    ext.to_ascii_lowercase().as_str(),
                    "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "bmp" | "ico" | "avif"
                )
            })
    }

    pub fn type_label(&self) -> String {
        if let Some(ext) = &self.extension
            && !ext.is_empty()
        {
            return ext.to_ascii_uppercase();
        }
        if let Some(ext) = self.name.rsplit_once('.').map(|(_, ext)| ext)
            && !ext.is_empty()
            && ext.len() <= 5
        {
            return ext.to_ascii_uppercase();
        }
        "FILE".into()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Preview {
    Loading { id: String, name: String },
    Ready(PreviewFile),
    Failed { id: String, name: String },
}

impl Preview {
    pub fn id(&self) -> &str {
        match self {
            Preview::Loading { id, .. } | Preview::Failed { id, .. } => id,
            Preview::Ready(file) => &file.id,
        }
    }

    pub fn name(&self) -> &str {
        match self {
            Preview::Loading { name, .. } | Preview::Failed { name, .. } => name,
            Preview::Ready(file) => &file.name,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ShareEntry {
    pub name: String,
    pub role: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ShareLoad {
    Loading,
    Ready(Vec<ShareEntry>),
    Failed,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Sharing {
    pub item: Node,
    pub load: ShareLoad,
    pub error: Option<String>,
    pub sending: bool,
    pub copied: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum MoveFolders {
    Loading,
    Ready(Vec<Node>),
    Failed,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MoveDialog {
    pub nodes: Vec<Node>,
    pub dest: Option<String>,
    pub path: Vec<(String, String)>,
    pub folders: MoveFolders,
}

#[derive(Clone, Debug, PartialEq)]
pub enum DialogKind {
    NewFolder { parent: Option<String> },
    Rename { node: Box<Node> },
    Move(MoveDialog),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Dialog {
    pub kind: DialogKind,
    pub error: Option<String>,
    pub pending: bool,
}

/// A panel's open/closed animation state: `Open` and `Closing` hold a generation so an
/// interrupted close cannot flicker a newer open closed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Phase {
    #[default]
    Closed,
    Open(u64),
    Closing(u64),
}

impl Phase {
    pub fn visible(self) -> bool {
        !matches!(self, Phase::Closed)
    }

    pub fn closing(self) -> bool {
        matches!(self, Phase::Closing(_))
    }

    pub fn generation(self) -> u64 {
        match self {
            Phase::Closed => 0,
            Phase::Open(g) | Phase::Closing(g) => g,
        }
    }

    fn next(self) -> u64 {
        self.generation().wrapping_add(1)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Animated<T> {
    pub value: Option<T>,
    pub phase: Phase,
}

impl<T> Default for Animated<T> {
    fn default() -> Self {
        Self {
            value: None,
            phase: Phase::Closed,
        }
    }
}

impl<T> Animated<T> {
    pub fn visible(&self) -> bool {
        self.phase.visible() && self.value.is_some()
    }

    fn show(&mut self, value: T) {
        self.phase = Phase::Open(self.phase.next());
        self.value = Some(value);
    }

    fn begin_close(&mut self) -> Option<u64> {
        if !self.phase.visible() || self.value.is_none() {
            return None;
        }
        let generation = self.phase.next();
        self.phase = Phase::Closing(generation);
        Some(generation)
    }

    fn reset(&mut self) {
        self.phase = Phase::Closed;
        self.value = None;
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Slot {
    Preview,
    Sharing,
    Filters,
    Menu,
    Selection,
    Dialog,
}

/// What the Library shows; the app reads it to build the request.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Library {
    pub tab: Tab,
    /// `Trash` (`trashed_only`) instead of the tab.
    pub trash: bool,
    /// The open folders, outermost first: `(id, name)`.
    pub path: Vec<(String, String)>,
    pub items: Items,
    /// An opened `/library/share/*` link; replaces the list while it is `Some`.
    pub share: Option<Share>,
    pub target: Option<ShareTarget>,
    /// The invitation the person just accepted; the next resolve skips it.
    pub accepted: Option<String>,
    /// The invitation dialog was answered and the request is in flight.
    pub answering: bool,
    /// The last answer failed; the dialog opens again with the error.
    pub answer_failed: bool,
    pub search: String,
    pub categories: Vec<Category>,
    pub sources: Vec<Source>,
    pub filters: Animated<()>,
    pub menu: Animated<String>,
    pub selected: Vec<String>,
    pub active: Option<String>,
    pub preview: Animated<Preview>,
    pub sharing: Animated<Sharing>,
    pub dialog: Animated<Dialog>,
    pub selection: Animated<()>,
    /// Focus the dialog text field on the next render.
    pub focus_field: bool,
}

impl Library {
    pub fn folder(&self) -> Option<&str> {
        self.path.last().map(|(id, _)| id.as_str())
    }

    pub fn filter_count(&self) -> usize {
        self.categories.len() + self.sources.len()
    }

    pub fn is_selected(&self, id: &str) -> bool {
        self.selected.iter().any(|selected| selected == id)
    }
}

/// What a `/library/share/*` link names (`share-link` `o(path, search)`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ShareTarget {
    pub file_id: Option<String>,
    pub folder_id: Option<String>,
    pub invitation_id: Option<String>,
}

/// A Library invitation (`/sharing/invitations/{id}`).
#[derive(Clone, Debug, PartialEq)]
pub struct Invitation {
    pub id: String,
    pub status: String,
    pub folder: bool,
    pub name: Option<String>,
    pub editor: bool,
    /// Sender name and email.
    pub inviter: Option<(String, String)>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Share {
    Loading,
    Invitation(Invitation),
    Unavailable,
}

/// How a share link resolved.
#[derive(Clone, Debug, PartialEq)]
pub enum Resolved {
    Invitation(Invitation),
    /// A folder the person can open.
    Folder(String, String),
    /// A shared file; the file preview opens in the Library.
    File {
        id: String,
        name: String,
    },
    Unavailable,
}

/// A Library request for the app to send.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// Read the list that [`SpacePage::library`] describes.
    Load,
    /// `library.favorites.add` or `library.favorites.remove`.
    Favorite(Node),
    /// `libraryNext.actions.delete`: move a file to Trash.
    Delete(Node),
    /// Delete a file forever or a folder permanently.
    DeletePermanent(Node),
    /// Delete a selection; folders are always permanent, files follow `permanently`.
    DeleteSelection { nodes: Vec<Node>, permanently: bool },
    /// `libraryNext.rename.*`.
    Rename { node: Node, name: String },
    /// `libraryNext.createFolder.*`.
    CreateFolder {
        parent: Option<String>,
        name: String,
    },
    /// `libraryNext.move.*`.
    Move {
        nodes: Vec<Node>,
        directory: Option<String>,
    },
    /// Read the folders of a move destination.
    LoadMoveFolders { directory: Option<String> },
    /// Read the file shown in the preview pane.
    LoadPreview { id: String, name: String },
    /// Read one item's shares for the sharing dialog.
    LoadShares(Node),
    /// `librarySharing*`: resolve an email and add it as a viewer.
    Invite { node: Node, email: String },
    /// `codex.space.trash.restore`.
    Restore(Node),
    /// `library.emptyTrash.confirm`.
    EmptyTrash,
    /// Resolve [`Library::target`] (a `/library/share/*` link).
    ResolveShare,
    /// `library.share.invitation.accept` or `.decline`.
    Answer {
        invitation: String,
        accept: bool,
        /// `always_accept_from_inviter`.
        always: bool,
    },
}

/// The share URL the original's `share-link` builder (`s`) writes to the clipboard.
pub fn share_link(node: &Node) -> String {
    if node.folder || is_shared_file_id(&node.id) {
        format!(
            "https://chatgpt.com/library/share/{}?account_id=personal",
            encode_path(&node.id)
        )
    } else {
        format!(
            "https://chatgpt.com/library/share?file_id={}&account_id=personal",
            encode_query(&node.id)
        )
    }
}

fn is_shared_file_id(id: &str) -> bool {
    id.strip_prefix("libfile_")
        .or_else(|| id.strip_prefix("libfile-"))
        .is_some_and(|rest| {
            !rest.is_empty()
                && rest
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        })
}

fn encode_path(value: &str) -> String {
    let mut url = url::Url::parse("http://h/").expect("valid base URL");
    url.path_segments_mut().expect("base URL").push(value);
    url.path()[1..].to_owned()
}

fn encode_query(value: &str) -> String {
    url::form_urlencoded::byte_serialize(value.as_bytes()).collect()
}

fn name_suffix(name: &str) -> &str {
    match name.rfind('.') {
        Some(index) if index > 0 && index + 1 < name.len() => &name[index..],
        _ => "",
    }
}

fn base_name(name: &str) -> &str {
    let suffix = name_suffix(name);
    &name[..name.len() - suffix.len()]
}

fn animate_panel<T>(id: &str, phase: Phase, el: T, cx: &gpui::App) -> gpui::AnyElement
where
    T: Styled + IntoElement + 'static,
{
    if motion::reduced(cx) || !phase.visible() {
        return el.into_any_element();
    }
    let closing = phase.closing();
    let generation = phase.generation();
    let easing = if closing {
        motion::EASE_EXIT_SNAPPY
    } else {
        motion::EASE_ENTER_SNAPPY
    };
    el.with_animation(
        SharedString::from(format!("{id}-{closing}-{generation}")),
        Animation::new(motion::BASIC).with_easing(easing),
        move |el, delta| {
            let progress = if closing { 1.0 - delta } else { delta };
            let progress = progress.clamp(0.0, 1.0);
            el.opacity(progress)
                .mt(px(if closing { 0. } else { (1.0 - progress) * 6.0 }))
        },
    )
    .into_any_element()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ButtonKind {
    Outline,
    Primary,
    Danger,
    Text,
}

fn control_button(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    kind: ButtonKind,
    height: f32,
    window: &mut Window,
    cx: &mut Context<SpacePage>,
    press: impl Fn(&mut SpacePage, &mut Window, &mut Context<SpacePage>) + 'static,
) -> Stateful<Div> {
    let id = id.into();
    let label = label.into();
    let selector = id.to_string();
    let t = cx.theme().clone();
    let focus = focus::handle(id.clone(), 0, window, cx);
    let press = std::rc::Rc::new(press);
    let key_press = press.clone();
    let (fill, hover, foreground, border) = match kind {
        ButtonKind::Outline => (t.surface, t.ghost_hover, t.text, Some(t.border_subtle)),
        ButtonKind::Primary => (
            t.button_primary_solid,
            t.button_primary_solid_hover,
            t.text_inverse,
            None,
        ),
        ButtonKind::Danger => (
            t.surface,
            t.ghost_hover,
            t.text_error,
            Some(t.border_subtle),
        ),
        ButtonKind::Text => (t.surface, t.ghost_hover, t.text_secondary, None),
    };
    focus::ring(
        div()
            .id(id)
            .role(gpui::Role::Button)
            .aria_label(label.clone())
            .h(px(height))
            .px(px(12.))
            .flex()
            .flex_none()
            .items_center()
            .rounded_full()
            .bg(fill)
            .when_some(border, |d, color| d.border_1().border_color(color))
            .hover(move |d| d.bg(hover))
            .child(text(label, 13., 18., 500., foreground)),
        &focus,
        px(14.),
        px(2.),
        cx,
    )
    .debug_selector(move || selector.clone())
    .on_click(cx.listener(move |page, _, window, cx| press(page, window, cx)))
    .on_key_down(cx.listener(move |page, event: &KeyDownEvent, window, cx| {
        if matches!(event.keystroke.key.as_str(), "enter" | "space") {
            key_press(page, window, cx);
            cx.stop_propagation();
        }
    }))
}

impl SpacePage {
    fn library_mut(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Library)) {
        if self.library.as_ref().is_some_and(|l| l.share.is_some()) {
            self.confirmation = None;
        }
        let library = self.library.get_or_insert_default();
        change(library);
        library.share = None;
        library.target = None;
        library.items = Items::Loading;
        cx.emit(Action::Load);
        cx.notify();
    }

    /// Reads the open Library list again.
    pub fn reload_library(&mut self, cx: &mut Context<Self>) {
        if self.library.is_some() {
            self.library_mut(cx, |_| {});
        }
    }

    /// `Files`: opens the Library on its `All` tab.
    pub fn open_library(&mut self, cx: &mut Context<Self>) {
        self.clear_library_field(cx);
        self.library_mut(cx, |library| *library = Library::default());
    }

    /// Opens a `/library/share/*` link in the Library.
    pub fn open_share(&mut self, target: ShareTarget, cx: &mut Context<Self>) {
        self.library = Some(Library {
            share: Some(Share::Loading),
            target: Some(target),
            ..Library::default()
        });
        cx.emit(Action::ResolveShare);
        cx.notify();
    }

    /// Whether the page still shows invitation `id`; a late answer for another page is dropped.
    pub fn shows_invitation(&self, id: &str) -> bool {
        matches!(
            self.library.as_ref().and_then(|l| l.share.as_ref()),
            Some(Share::Invitation(i)) if i.id == id
        )
    }

    /// The invitation was accepted: resolve the link again, as the original does.
    pub fn invitation_accepted(&mut self, id: String, cx: &mut Context<Self>) {
        if !self.shows_invitation(&id) {
            return;
        }
        if let Some(library) = &mut self.library {
            library.accepted = Some(id);
            library.answering = false;
            library.share = Some(Share::Loading);
            self.confirmation = None;
            cx.emit(Action::ResolveShare);
            cx.notify();
        }
    }

    /// The answer request failed: show the invitation dialog again with the error.
    pub fn answer_failed(&mut self, cx: &mut Context<Self>) {
        if let Some(library) = &mut self.library {
            library.answering = false;
            library.answer_failed = true;
            cx.notify();
        }
    }

    /// `library.share.invitation.*`: the original's compact dialog (`Confirmation` here), shown
    /// while a pending invitation is open and unanswered.
    pub(super) fn share_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(library) = &mut self.library else {
            return;
        };
        let failed = std::mem::take(&mut library.answer_failed);
        let pending = match &library.share {
            Some(Share::Invitation(i)) if i.status == "pending" && !library.answering => i.clone(),
            _ => return,
        };
        if self.confirmation.is_some() {
            return;
        }
        let role = if pending.editor { "edit" } else { "view" };
        let what = match &pending.name {
            Some(name) if !name.trim().is_empty() => name.clone(),
            _ if pending.folder => "this folder".into(),
            _ => "this file".into(),
        };
        let mut note = String::from("Only accept files from people you know");
        if let Some((name, email)) = &pending.inviter {
            note.push_str(&format!("\n{name} ({email})"));
        }
        let trust = pending
            .inviter
            .as_ref()
            .map(|(name, _)| format!("Always accept files and folders from {name}"));
        let id = pending.id;
        let dialog = cx.new(|cx| {
            let mut dialog = Confirmation::new(
                format!("You\u{2019}ve been invited to {role} {what}"),
                note,
                "Accept invite",
                window,
                cx,
            )
            .alternate("Decline", window, cx);
            if let Some(trust) = trust {
                dialog = dialog.with_opt_out(trust, cx);
            }
            if failed {
                dialog.failed(
                    "We couldn\u{2019}t update your invitation. Please try again",
                    window,
                    cx,
                );
            }
            dialog
        });
        cx.subscribe(&dialog, move |this, dialog, outcome, cx| {
            this.confirmation = None;
            match outcome {
                Outcome::Cancel => this.open_library(cx),
                Outcome::Confirm | Outcome::Alternate => {
                    let always = *outcome == Outcome::Confirm && dialog.read(cx).opt_out_checked();
                    if let Some(library) = &mut this.library {
                        library.answering = true;
                    }
                    cx.emit(Action::Answer {
                        invitation: id.clone(),
                        accept: *outcome == Outcome::Confirm,
                        always,
                    });
                }
            }
            cx.notify();
        })
        .detach();
        self.confirmation = Some(dialog);
    }

    /// Shows what the open share link resolved to.
    pub fn set_share(&mut self, resolved: Resolved, cx: &mut Context<Self>) {
        match resolved {
            Resolved::Invitation(invitation) => {
                if let Some(library) = &mut self.library {
                    library.share = Some(Share::Invitation(invitation));
                    cx.notify();
                }
            }
            Resolved::Unavailable => {
                if let Some(library) = &mut self.library {
                    library.share = Some(Share::Unavailable);
                    cx.notify();
                }
            }
            Resolved::Folder(id, name) => {
                self.preview_image = None;
                self.library_mut(cx, |library| {
                    *library = Library {
                        path: vec![(id, name)],
                        ..Library::default()
                    };
                });
            }
            Resolved::File { id, name } => {
                self.preview_image = None;
                self.library_mut(cx, |library| {
                    library.share = None;
                    library.target = None;
                    library.accepted = None;
                    library.path.clear();
                    library.tab = Tab::All;
                    library.trash = false;
                    library.selected.clear();
                    library.active = Some(id.clone());
                    library.preview.show(Preview::Loading {
                        id: id.clone(),
                        name: name.clone(),
                    });
                });
                cx.emit(Action::LoadPreview { id, name });
            }
        }
    }

    /// Back to the Spaces list.
    pub fn close_library(&mut self, cx: &mut Context<Self>) {
        self.library = None;
        self.confirmation = None;
        cx.notify();
    }

    pub fn set_tab(&mut self, tab: Tab, cx: &mut Context<Self>) {
        self.clear_search(cx);
        self.library_mut(cx, |library| {
            *library = Library {
                tab,
                ..Library::default()
            }
        });
    }

    pub fn open_folder(&mut self, node: &Node, cx: &mut Context<Self>) {
        let entry = (node.id.clone(), node.name.clone());
        self.clear_search(cx);
        self.library_mut(cx, |library| {
            library.path.push(entry);
            library.selected.clear();
            library.menu.reset();
            library.filters.reset();
            library.sharing.reset();
            library.preview.reset();
            library.active = None;
            library.selection.reset();
        });
        self.preview_image = None;
    }

    /// A breadcrumb: keeps the first `depth` open folders (0 is the Library root).
    pub fn open_crumb(&mut self, depth: usize, cx: &mut Context<Self>) {
        self.clear_search(cx);
        self.library_mut(cx, |library| {
            library.trash = false;
            library.path.truncate(depth);
            library.selected.clear();
            library.menu.reset();
            library.filters.reset();
            library.sharing.reset();
            library.preview.reset();
            library.active = None;
            library.selection.reset();
        });
        self.preview_image = None;
    }

    pub fn open_trash(&mut self, cx: &mut Context<Self>) {
        self.clear_search(cx);
        self.library_mut(cx, |library| {
            *library = Library {
                trash: true,
                ..Library::default()
            }
        });
    }

    pub fn set_items(&mut self, items: Items, cx: &mut Context<Self>) {
        if let Some(library) = &mut self.library {
            library.items = items;
            cx.notify();
        }
    }

    pub(super) fn library_search_edited(&mut self, cx: &mut Context<Self>) {
        let text = self.search_field.read(cx).field_text().trim().to_owned();
        self.apply_search(text, cx);
    }

    fn clear_library_field(&mut self, cx: &mut Context<Self>) {
        self.library_field
            .update(cx, |field, cx| field.set_text("", cx));
    }

    fn clear_search(&mut self, cx: &mut Context<Self>) {
        if let Some(library) = &mut self.library {
            library.search.clear();
        }
        self.search_field.update(cx, |field, cx| {
            if !field.field_text().is_empty() {
                field.set_text("", cx);
            }
        });
    }

    pub fn set_search(&mut self, query: &str, cx: &mut Context<Self>) {
        self.search_field.update(cx, |field, cx| {
            if field.field_text() != query {
                field.set_text(query, cx);
            }
        });
        self.apply_search(query.trim().to_owned(), cx);
    }

    fn apply_search(&mut self, text: String, cx: &mut Context<Self>) {
        let Some(library) = &mut self.library else {
            return;
        };
        if library.search == text {
            return;
        }
        library.search = text;
        library.selected.clear();
        library.selection.reset();
        library.menu.reset();
        library.filters.reset();
        cx.emit(Action::Load);
        cx.notify();
    }

    pub fn set_invite(&mut self, email: &str, cx: &mut Context<Self>) {
        self.library_invite.update(cx, |field, cx| {
            field.set_text(email, cx);
        });
    }

    pub fn set_dialog_field(&mut self, value: &str, cx: &mut Context<Self>) {
        self.library_field.update(cx, |field, cx| {
            field.set_text(value, cx);
        });
    }

    fn phase_slot(library: &mut Library, slot: Slot) -> &mut Phase {
        match slot {
            Slot::Preview => &mut library.preview.phase,
            Slot::Sharing => &mut library.sharing.phase,
            Slot::Filters => &mut library.filters.phase,
            Slot::Menu => &mut library.menu.phase,
            Slot::Selection => &mut library.selection.phase,
            Slot::Dialog => &mut library.dialog.phase,
        }
    }

    fn clear_slot(library: &mut Library, slot: Slot) {
        match slot {
            Slot::Preview => library.preview.reset(),
            Slot::Sharing => library.sharing.reset(),
            Slot::Filters => library.filters.reset(),
            Slot::Menu => library.menu.reset(),
            Slot::Selection => library.selection.reset(),
            Slot::Dialog => {
                library.dialog.reset();
                library.focus_field = false;
            }
        }
    }

    fn close_slot(&mut self, slot: Slot, cx: &mut Context<Self>) {
        let Some(library) = self.library.as_mut() else {
            return;
        };
        if motion::reduced(cx) {
            Self::clear_slot(library, slot);
            cx.notify();
            return;
        }
        let Some(generation) = (match slot {
            Slot::Preview => library.preview.begin_close(),
            Slot::Sharing => library.sharing.begin_close(),
            Slot::Filters => library.filters.begin_close(),
            Slot::Menu => library.menu.begin_close(),
            Slot::Selection => library.selection.begin_close(),
            Slot::Dialog => library.dialog.begin_close(),
        }) else {
            return;
        };
        cx.notify();
        cx.spawn(async move |page, cx| {
            cx.background_executor().timer(motion::BASIC).await;
            page.update(cx, |page, cx| {
                let Some(library) = page.library.as_mut() else {
                    return;
                };
                if *Self::phase_slot(library, slot) == Phase::Closing(generation) {
                    Self::clear_slot(library, slot);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn finish_slot_after(&mut self, slot: Slot, cx: &mut Context<Self>) {
        self.close_slot(slot, cx);
    }

    /// `library.emptyTrash.action`: asks before it deletes every file in Trash.
    pub fn confirm_empty_trash(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let confirmation = cx.new(|cx| {
            Confirmation::new(
                "Delete forever?",
                "Files in Trash will be deleted forever. This can't be undone.",
                "Delete forever",
                window,
                cx,
            )
            .destructive()
        });
        cx.subscribe(&confirmation, |this, _, outcome, cx| {
            this.confirmation = None;
            if *outcome == Outcome::Confirm {
                cx.emit(Action::EmptyTrash);
            }
            cx.notify();
        })
        .detach();
        self.confirmation = Some(confirmation);
        cx.notify();
    }

    pub fn toggle_filters(&mut self, cx: &mut Context<Self>) {
        let Some(library) = self.library.as_mut() else {
            return;
        };
        let is_open = matches!(library.filters.phase, Phase::Open(_));
        if is_open {
            library.filters.begin_close();
            let generation = library.filters.phase.generation();
            cx.notify();
            cx.spawn(async move |page, cx| {
                cx.background_executor().timer(motion::BASIC).await;
                page.update(cx, |page, cx| {
                    if let Some(library) = page.library.as_mut()
                        && library.filters.phase == Phase::Closing(generation)
                    {
                        library.filters.reset();
                        cx.notify();
                    }
                })
                .ok();
            })
            .detach();
        } else {
            library.filters.show(());
            cx.notify();
        }
        self.close_menu_inner(cx);
    }

    fn close_filters(&mut self, cx: &mut Context<Self>) {
        let Some(library) = self.library.as_mut() else {
            return;
        };
        if matches!(library.filters.phase, Phase::Open(_)) {
            library.filters.begin_close();
        }
        cx.notify();
        self.finish_slot_after(Slot::Filters, cx);
    }

    fn close_menu_inner(&mut self, cx: &mut Context<Self>) {
        if let Some(library) = self.library.as_mut() {
            if matches!(library.menu.phase, Phase::Open(_)) {
                library.menu.begin_close();
            }
            cx.notify();
        }
        self.finish_slot_after(Slot::Menu, cx);
    }

    pub fn toggle_category(&mut self, category: Category, cx: &mut Context<Self>) {
        if let Some(library) = self.library.as_mut() {
            if let Some(index) = library
                .categories
                .iter()
                .position(|existing| *existing == category)
            {
                library.categories.remove(index);
            } else {
                library.categories.push(category);
            }
            library.selected.clear();
            library.selection.reset();
            cx.emit(Action::Load);
            cx.notify();
        }
    }

    pub fn toggle_source(&mut self, source: Source, cx: &mut Context<Self>) {
        if let Some(library) = self.library.as_mut() {
            if let Some(index) = library
                .sources
                .iter()
                .position(|existing| *existing == source)
            {
                library.sources.remove(index);
            } else {
                library.sources.push(source);
            }
            library.selected.clear();
            library.selection.reset();
            cx.emit(Action::Load);
            cx.notify();
        }
    }

    pub fn clear_filters(&mut self, cx: &mut Context<Self>) {
        if let Some(library) = self.library.as_mut() {
            library.categories.clear();
            library.sources.clear();
            cx.emit(Action::Load);
            cx.notify();
        }
    }

    pub fn toggle_menu(&mut self, node_id: &str, cx: &mut Context<Self>) {
        let Some(library) = self.library.as_mut() else {
            return;
        };
        let same = matches!(library.menu.phase, Phase::Open(_))
            && library.menu.value.as_deref() == Some(node_id);
        if same {
            self.close_menu_inner(cx);
            return;
        }
        library.menu.show(node_id.to_owned());
        if let Some(library) = self.library.as_mut() {
            library.filters.begin_close();
        }
        cx.notify();
    }

    fn close_menu(&mut self, cx: &mut Context<Self>) {
        self.close_menu_inner(cx);
    }

    fn selection_changed(&mut self, cx: &mut Context<Self>) {
        let has_selection = self
            .library
            .as_ref()
            .is_some_and(|library| !library.selected.is_empty());
        if has_selection {
            if let Some(library) = self.library.as_mut()
                && matches!(library.selection.phase, Phase::Closed | Phase::Closing(_))
            {
                library.selection.show(());
                cx.notify();
            }
        } else if self
            .library
            .as_ref()
            .is_some_and(|library| matches!(library.selection.phase, Phase::Open(_)))
        {
            self.close_slot(Slot::Selection, cx);
        }
    }

    pub fn toggle_selected(&mut self, node: &Node, cx: &mut Context<Self>) {
        let mut selected_now = false;
        if let Some(library) = self.library.as_mut() {
            if let Some(index) = library
                .selected
                .iter()
                .position(|selected| selected == &node.id)
            {
                library.selected.remove(index);
            } else {
                library.selected.push(node.id.clone());
                selected_now = true;
            }
        }
        if selected_now && !node.folder {
            self.open_preview(node, cx);
        } else if !selected_now
            && self
                .library
                .as_ref()
                .is_some_and(|library| library.active.as_deref() == Some(node.id.as_str()))
            && self
                .library
                .as_ref()
                .is_some_and(|library| library.selected.is_empty())
        {
            self.close_preview(cx);
        }
        self.selection_changed(cx);
        cx.notify();
    }

    pub fn clear_selection(&mut self, cx: &mut Context<Self>) {
        if let Some(library) = self.library.as_mut() {
            library.selected.clear();
            library.selection.reset();
            cx.notify();
        }
    }

    pub fn open_preview(&mut self, node: &Node, cx: &mut Context<Self>) {
        if node.folder {
            return;
        }
        let Some(library) = self.library.as_mut() else {
            return;
        };
        let same = library.active.as_deref() == Some(node.id.as_str())
            && matches!(library.preview.phase, Phase::Open(_));
        if same {
            return;
        }
        library.active = Some(node.id.clone());
        library.preview.show(Preview::Loading {
            id: node.id.clone(),
            name: node.name.clone(),
        });
        if library
            .sharing
            .value
            .as_ref()
            .is_some_and(|sharing| sharing.item.id != node.id)
        {
            library.sharing.reset();
        }
        let id = node.id.clone();
        let name = node.name.clone();
        self.preview_image = None;
        cx.emit(Action::LoadPreview { id, name });
        cx.notify();
    }

    pub fn close_preview(&mut self, cx: &mut Context<Self>) {
        if let Some(library) = self.library.as_mut() {
            library.active = None;
            if let Some(index) = library
                .preview
                .value
                .as_ref()
                .map(Preview::id)
                .map(str::to_owned)
                .and_then(|id| library.selected.iter().position(|s| *s == id))
            {
                library.selected.remove(index);
            }
        }
        self.selection_changed(cx);
        self.close_slot(Slot::Preview, cx);
    }

    pub fn set_preview(
        &mut self,
        id: &str,
        result: Result<PreviewFile, String>,
        cx: &mut Context<Self>,
    ) {
        let Some(library) = self.library.as_mut() else {
            return;
        };
        if library.active.as_deref() != Some(id) {
            return;
        }
        let name = library
            .preview
            .value
            .as_ref()
            .map(|preview| preview.name().to_owned())
            .unwrap_or_default();
        let preview = match result {
            Ok(file) => Preview::Ready(file),
            Err(_) => Preview::Failed {
                id: id.to_owned(),
                name,
            },
        };
        library.preview.show(preview);
        cx.notify();
    }

    pub fn set_preview_image(
        &mut self,
        id: String,
        image: std::sync::Arc<gpui::Image>,
        cx: &mut Context<Self>,
    ) {
        if self
            .library
            .as_ref()
            .is_some_and(|library| library.active.as_deref() == Some(id.as_str()))
        {
            self.preview_image = Some((id, image));
            cx.notify();
        }
    }

    pub fn open_sharing(&mut self, node: &Node, cx: &mut Context<Self>) {
        if !node.folder {
            self.open_preview(node, cx);
        }
        let Some(library) = self.library.as_mut() else {
            return;
        };
        let same = matches!(library.sharing.phase, Phase::Open(_))
            && library
                .sharing
                .value
                .as_ref()
                .is_some_and(|sharing| sharing.item.id == node.id);
        if same {
            self.close_sharing(cx);
            return;
        }
        library.sharing.show(Sharing {
            item: node.clone(),
            load: ShareLoad::Loading,
            error: None,
            sending: false,
            copied: false,
        });
        let item = node.clone();
        cx.emit(Action::LoadShares(item));
        cx.notify();
    }

    pub fn close_sharing(&mut self, cx: &mut Context<Self>) {
        self.close_slot(Slot::Sharing, cx);
    }

    pub fn set_shares(
        &mut self,
        node_id: &str,
        result: Result<Vec<ShareEntry>, String>,
        cx: &mut Context<Self>,
    ) {
        let Some(library) = self.library.as_mut() else {
            return;
        };
        let Some(sharing) = library.sharing.value.as_mut() else {
            return;
        };
        if sharing.item.id != node_id {
            return;
        }
        sharing.sending = false;
        match result {
            Ok(entries) => {
                sharing.load = ShareLoad::Ready(entries);
                sharing.error = None;
            }
            Err(_) => {
                if matches!(sharing.load, ShareLoad::Loading) {
                    sharing.load = ShareLoad::Failed;
                }
            }
        }
        cx.notify();
    }

    pub fn share_invite_result(
        &mut self,
        node_id: &str,
        result: Result<Vec<ShareEntry>, String>,
        cx: &mut Context<Self>,
    ) {
        let Some(library) = self.library.as_mut() else {
            return;
        };
        let Some(sharing) = library.sharing.value.as_mut() else {
            return;
        };
        if sharing.item.id != node_id {
            return;
        }
        sharing.sending = false;
        match result {
            Ok(entries) => {
                sharing.load = ShareLoad::Ready(entries);
                sharing.error = None;
                self.library_invite
                    .update(cx, |field, cx| field.set_text("", cx));
            }
            Err(error) => sharing.error = Some(error),
        }
        cx.notify();
    }

    pub fn submit_library_invite(&mut self, cx: &mut Context<Self>) {
        let Some(library) = self.library.as_ref() else {
            return;
        };
        let Some(sharing) = library.sharing.value.as_ref() else {
            return;
        };
        if sharing.sending {
            return;
        }
        let email = self.library_invite.read(cx).field_text().trim().to_owned();
        let valid = email.contains('@') && !email.contains(char::is_whitespace);
        if !valid {
            if let Some(library) = self.library.as_mut()
                && let Some(sharing) = library.sharing.value.as_mut()
            {
                sharing.error = Some("Enter a valid email address".into());
                cx.notify();
            }
            return;
        }
        let node = sharing.item.clone();
        if let Some(library) = self.library.as_mut()
            && let Some(sharing) = library.sharing.value.as_mut()
        {
            sharing.sending = true;
            sharing.error = None;
            cx.notify();
            cx.emit(Action::Invite { node, email });
        }
    }

    pub fn copy_library_share_link(&mut self, node: &Node, cx: &mut Context<Self>) {
        let url = share_link(node);
        cx.write_to_clipboard(ClipboardItem::new_string(url));
        let Some(library) = self.library.as_mut() else {
            return;
        };
        let Some(sharing) = library.sharing.value.as_mut() else {
            return;
        };
        sharing.copied = true;
        let id = node.id.clone();
        cx.notify();
        cx.spawn(async move |page, cx| {
            cx.background_executor().timer(Duration::from_secs(2)).await;
            page.update(cx, |page, cx| {
                if let Some(library) = page.library.as_mut()
                    && let Some(sharing) = library.sharing.value.as_mut()
                    && sharing.item.id == id
                {
                    sharing.copied = false;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn open_dialog(
        &mut self,
        dialog: Dialog,
        field_text: &str,
        placeholder: &str,
        cx: &mut Context<Self>,
    ) {
        self.library_field.update(cx, |field, cx| {
            field.set_text(field_text, cx);
            field.set_placeholder(placeholder, cx);
        });
        if let Some(library) = self.library.as_mut() {
            library.dialog.show(dialog);
            library.focus_field = true;
            library.menu.reset();
        }
        cx.notify();
    }

    pub fn open_new_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let parent = self
            .library
            .as_ref()
            .and_then(|library| library.folder().map(str::to_owned));
        self.open_dialog(
            Dialog {
                kind: DialogKind::NewFolder { parent },
                error: None,
                pending: false,
            },
            "",
            "Folder name",
            cx,
        );
        let field = self.library_field.clone();
        window.focus(&field.read(cx).focus_handle(cx), cx);
    }

    pub fn open_rename(&mut self, node: &Node, window: &mut Window, cx: &mut Context<Self>) {
        let initial = if node.folder {
            node.name.clone()
        } else {
            base_name(&node.name).to_owned()
        };
        self.open_dialog(
            Dialog {
                kind: DialogKind::Rename {
                    node: Box::new(node.clone()),
                },
                error: None,
                pending: false,
            },
            &initial,
            if node.folder {
                "Folder name"
            } else {
                "File name"
            },
            cx,
        );
        let field = self.library_field.clone();
        window.focus(&field.read(cx).focus_handle(cx), cx);
    }

    pub fn open_move(&mut self, nodes: Vec<Node>, cx: &mut Context<Self>) {
        let (dest, path) = self
            .library
            .as_ref()
            .map(|library| (library.folder().map(str::to_owned), library.path.clone()))
            .unwrap_or((None, Vec::new()));
        if let Some(library) = self.library.as_mut() {
            library.dialog.show(Dialog {
                kind: DialogKind::Move(MoveDialog {
                    nodes,
                    dest: dest.clone(),
                    path,
                    folders: MoveFolders::Loading,
                }),
                error: None,
                pending: false,
            });
            library.menu.reset();
            library.focus_field = false;
            cx.emit(Action::LoadMoveFolders { directory: dest });
            cx.notify();
        }
    }

    pub fn enter_move_folder(&mut self, node: &Node, cx: &mut Context<Self>) {
        let Some(library) = self.library.as_mut() else {
            return;
        };
        let Some(dialog) = library.dialog.value.as_mut() else {
            return;
        };
        let DialogKind::Move(move_dialog) = &mut dialog.kind else {
            return;
        };
        move_dialog.path.push((node.id.clone(), node.name.clone()));
        move_dialog.dest = Some(node.id.clone());
        move_dialog.folders = MoveFolders::Loading;
        let dest = move_dialog.dest.clone();
        cx.emit(Action::LoadMoveFolders { directory: dest });
        cx.notify();
    }

    pub fn move_crumb(&mut self, depth: usize, cx: &mut Context<Self>) {
        let Some(library) = self.library.as_mut() else {
            return;
        };
        let Some(dialog) = library.dialog.value.as_mut() else {
            return;
        };
        let DialogKind::Move(move_dialog) = &mut dialog.kind else {
            return;
        };
        move_dialog.path.truncate(depth);
        let dest = move_dialog.path.last().map(|(id, _)| id.clone());
        move_dialog.dest = dest.clone();
        move_dialog.folders = MoveFolders::Loading;
        cx.emit(Action::LoadMoveFolders { directory: dest });
        cx.notify();
    }

    pub fn set_move_folders(
        &mut self,
        directory: Option<String>,
        result: Result<Vec<Node>, String>,
        cx: &mut Context<Self>,
    ) {
        let Some(library) = self.library.as_mut() else {
            return;
        };
        let Some(dialog) = library.dialog.value.as_mut() else {
            return;
        };
        let DialogKind::Move(move_dialog) = &mut dialog.kind else {
            return;
        };
        if move_dialog.dest != directory {
            return;
        }
        move_dialog.folders = match result {
            Ok(folders) => MoveFolders::Ready(folders),
            Err(_) => MoveFolders::Failed,
        };
        cx.notify();
    }

    pub fn cancel_library_dialog(&mut self, cx: &mut Context<Self>) {
        self.close_slot(Slot::Dialog, cx);
    }

    pub fn submit_library_dialog(&mut self, cx: &mut Context<Self>) {
        let Some(library) = self.library.as_mut() else {
            return;
        };
        let Some(dialog) = library.dialog.value.as_ref() else {
            return;
        };
        if dialog.pending {
            return;
        }
        let text = self.library_field.read(cx).field_text().trim().to_owned();
        let kind = dialog.kind.clone();
        match kind {
            DialogKind::NewFolder { parent } => {
                let error = if text.is_empty() {
                    Some("Enter a folder name".to_owned())
                } else if text.starts_with('.') {
                    Some("Folder names cannot start with \".\"".to_owned())
                } else {
                    None
                };
                if let Some(error) = error {
                    self.set_dialog_error(error, cx);
                    return;
                }
                if let Some(dialog) = self
                    .library
                    .as_mut()
                    .and_then(|library| library.dialog.value.as_mut())
                {
                    dialog.pending = true;
                    dialog.error = None;
                }
                cx.emit(Action::CreateFolder { parent, name: text });
                cx.notify();
            }
            DialogKind::Rename { node } => {
                let full = if node.folder {
                    text.clone()
                } else {
                    format!("{text}{}", name_suffix(&node.name))
                };
                let error = if full.trim().is_empty() {
                    Some("Enter a name".to_owned())
                } else if !node.folder
                    && !text.is_empty()
                    && name_suffix(&full) != name_suffix(&node.name)
                {
                    Some("File extensions cannot be changed".to_owned())
                } else {
                    None
                };
                if let Some(error) = error {
                    self.set_dialog_error(error, cx);
                    return;
                }
                if full == node.name {
                    self.cancel_library_dialog(cx);
                    return;
                }
                if let Some(dialog) = self
                    .library
                    .as_mut()
                    .and_then(|library| library.dialog.value.as_mut())
                {
                    dialog.pending = true;
                    dialog.error = None;
                }
                cx.emit(Action::Rename {
                    node: *node,
                    name: full,
                });
                cx.notify();
            }
            DialogKind::Move(_) => {
                let Some(dialog) = library.dialog.value.as_mut() else {
                    return;
                };
                let DialogKind::Move(move_dialog) = &mut dialog.kind else {
                    return;
                };
                dialog.pending = true;
                dialog.error = None;
                let nodes = move_dialog.nodes.clone();
                let directory = move_dialog.dest.clone();
                cx.emit(Action::Move { nodes, directory });
                cx.notify();
            }
        }
    }

    fn set_dialog_error(&mut self, error: String, cx: &mut Context<Self>) {
        if let Some(library) = self.library.as_mut()
            && let Some(dialog) = library.dialog.value.as_mut()
        {
            dialog.pending = false;
            dialog.error = Some(error);
            cx.notify();
        }
    }

    pub fn dialog_result(&mut self, error: Option<String>, cx: &mut Context<Self>) {
        match error {
            None => self.close_slot(Slot::Dialog, cx),
            Some(error) => self.set_dialog_error(error, cx),
        }
    }

    pub fn confirm_delete(
        &mut self,
        nodes: Vec<Node>,
        permanently: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if nodes.is_empty() {
            return;
        }
        let trash = self.library.as_ref().is_some_and(|library| library.trash);
        let permanent = permanently || trash;
        let folders = nodes.iter().filter(|node| node.folder).count();
        let (title, body, confirm_label) = if permanent {
            if nodes.len() == 1 {
                (
                    "Delete forever".to_owned(),
                    format!(
                        "\"{}\" will be deleted forever. This can't be undone.",
                        nodes[0].name
                    ),
                    "Delete forever",
                )
            } else {
                (
                    "Delete forever".to_owned(),
                    format!(
                        "These {} selected items will be deleted forever. This can't be undone.",
                        nodes.len()
                    ),
                    "Delete forever",
                )
            }
        } else if nodes.len() == 1 && folders == 1 {
            (
                "Delete folder".to_owned(),
                format!(
                    "\"{}\" will be permanently deleted with all files and subfolders.\nThis can't be undone.",
                    nodes[0].name
                ),
                "Delete folder",
            )
        } else if folders > 0 {
            (
                "Delete selected items?".to_owned(),
                format!(
                    "{} folders and all their files and subfolders will be permanently deleted.\nThis can't be undone.",
                    folders
                ),
                "Delete",
            )
        } else if nodes.len() == 1 {
            (
                "Delete file?".to_owned(),
                format!(
                    "\"{}\" will be moved to Trash and permanently deleted after 30 days.",
                    nodes[0].name
                ),
                "Delete",
            )
        } else {
            (
                format!("Delete {} files?", nodes.len()),
                format!(
                    "These {} files will be moved to Trash and permanently deleted after 30 days.",
                    nodes.len()
                ),
                "Delete",
            )
        };
        let confirmation =
            cx.new(|cx| Confirmation::new(title, body, confirm_label, window, cx).destructive());
        let nodes_for_action = nodes.clone();
        cx.subscribe(&confirmation, move |this, _, outcome, cx| {
            this.confirmation = None;
            if *outcome == Outcome::Confirm {
                let nodes = nodes_for_action.clone();
                if permanent {
                    if nodes.len() == 1 {
                        cx.emit(Action::DeletePermanent(nodes[0].clone()));
                    } else {
                        cx.emit(Action::DeleteSelection {
                            nodes,
                            permanently: true,
                        });
                    }
                } else if nodes.len() == 1 && !nodes[0].folder {
                    cx.emit(Action::Delete(nodes[0].clone()));
                } else if nodes.len() == 1 && nodes[0].folder {
                    cx.emit(Action::DeletePermanent(nodes[0].clone()));
                } else {
                    cx.emit(Action::DeleteSelection {
                        nodes,
                        permanently: false,
                    });
                }
            }
            cx.notify();
        })
        .detach();
        self.confirmation = Some(confirmation);
        cx.notify();
    }

    pub(super) fn library_header(
        &self,
        library: &Library,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let t = cx.theme().clone();
        let mut crumbs = vec![
            (SharedString::from("Space"), None),
            ("Library".into(), Some(0)),
        ];
        crumbs.extend(
            library
                .path
                .iter()
                .enumerate()
                .map(|(i, (_, name))| (SharedString::from(name.clone()), Some(i + 1))),
        );
        if library.trash {
            crumbs.push(("Trash".into(), Some(usize::MAX)));
        }
        let last = crumbs.len() - 1;
        let mut trail = div().flex().items_center().gap(px(4.)).min_w_0();
        for (i, (label, depth)) in crumbs.into_iter().enumerate() {
            if i > 0 {
                trail = trail.child(icon("chevron-right", 16., t.text_tertiary));
            }
            trail = trail.child(if i == last {
                text(label, 24., 28.8, 500., t.text)
                    .truncate()
                    .into_any_element()
            } else {
                button(
                    format!("library-crumb-{i}"),
                    label,
                    window,
                    cx,
                    move |page, _, cx| match depth {
                        None => page.close_library(cx),
                        Some(depth) => page.open_crumb(depth, cx),
                    },
                )
                .into_any_element()
            });
        }
        let side = if library.trash {
            button(
                "library-empty-trash",
                "Empty file trash",
                window,
                cx,
                |page, window, cx| page.confirm_empty_trash(window, cx),
            )
        } else {
            button("library-trash", "Trash", window, cx, |page, _, cx| {
                page.open_trash(cx)
            })
        };

        let placeholder = if library.trash {
            "Search trash"
        } else if !library.path.is_empty() {
            "Search folder"
        } else {
            "Search files"
        };
        if self.search_field.read(cx).placeholder() != placeholder {
            self.search_field.update(cx, |field, cx| {
                field.set_placeholder(placeholder, cx);
            });
        }
        let search_focus = self.search_field.clone();
        let search_wrapper = div()
            .id("library-search")
            .debug_selector(|| "library-search".into())
            .w(px(260.))
            .h(px(32.))
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(12.))
            .rounded_full()
            .border_1()
            .border_color(t.border_strong)
            .bg(t.surface)
            .child(icon("search", 16., t.text_secondary))
            .child(div().flex_1().min_w_0().child(self.search_field.clone()))
            .on_click(cx.listener(move |_, _, window, cx| {
                window.focus(&search_focus.read(cx).focus_handle(cx), cx);
            }));

        let filter_label = if library.filter_count() == 0 {
            "Filter".to_owned()
        } else {
            format!("Filter ({})", library.filter_count())
        };
        let filter_button = control_button(
            "library-filter",
            filter_label,
            ButtonKind::Outline,
            32.,
            window,
            cx,
            |page, _, cx| page.toggle_filters(cx),
        );
        let filter_slot = div().relative().child(filter_button).children(
            (library.filters.visible()
                && matches!(library.filters.phase, Phase::Open(_) | Phase::Closing(_)))
            .then(|| {
                let menu = self.filter_popup(t.clone(), window, cx);
                let phase = library.filters.phase;
                let menu = animate_panel("library-filter-panel", phase, menu, cx);
                deferred(
                    div().absolute().top(px(34.)).left_0().child(
                        anchored()
                            .anchor(Anchor::TopLeft)
                            .snap_to_window_with_margin(px(7.))
                            .child(menu),
                    ),
                )
                .with_priority(1)
            }),
        );

        let controls = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(search_wrapper)
            .child(filter_slot)
            .when(!library.trash, |row| {
                row.child(control_button(
                    "library-new-folder",
                    "New folder",
                    ButtonKind::Outline,
                    32.,
                    window,
                    cx,
                    |page, window, cx| page.open_new_folder(window, cx),
                ))
            });

        let tabs: Vec<_> = Tab::ALL
            .into_iter()
            .map(|tab| {
                let current = !library.trash
                    && if library.path.is_empty() {
                        library.tab == tab
                    } else {
                        tab == Tab::Folders
                    };
                let tab_button = button(
                    format!("library-tab-{}", tab.label()),
                    tab.label(),
                    window,
                    cx,
                    move |page, _, cx| page.set_tab(tab, cx),
                )
                .role(gpui::Role::Tab)
                .aria_selected(current);
                if current {
                    tab_button.bg(t.ghost_hover)
                } else {
                    tab_button
                }
            })
            .collect();

        div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .mb(px(16.))
            .child(
                div()
                    .h(px(32.))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(16.))
                    .child(trail)
                    .child(side),
            )
            .child(controls)
            .child(if library.trash {
                text(
                    "Restore files you've recently deleted. Files are deleted forever after 30 days.",
                    14.,
                    20.,
                    400.,
                    t.text_secondary,
                )
                .into_any_element()
            } else {
                div()
                    .id("library-tabs")
                    .debug_selector(|| "library-tabs".into())
                    .flex()
                    .gap(px(4.))
                    .role(gpui::Role::TabList)
                    .aria_label("Library sections")
                    .children(tabs)
                    .into_any_element()
            })
    }

    fn filter_popup(
        &self,
        t: theme::Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let Some(library) = self.library.as_ref() else {
            return div().id("library-filter-menu");
        };
        let categories = library.categories.clone();
        let sources = library.sources.clone();
        let category_items: Vec<_> = Category::ALL
            .into_iter()
            .map(|category| {
                let checked = categories.contains(&category);
                Self::filter_row(
                    SharedString::from(format!("library-filter-category-{}", category.key())),
                    category.label(),
                    checked,
                    t.clone(),
                    window,
                    cx,
                    move |page, _, cx| page.toggle_category(category, cx),
                )
            })
            .collect();
        let source_items: Vec<_> = Source::ALL
            .into_iter()
            .map(|source| {
                let checked = sources.contains(&source);
                Self::filter_row(
                    SharedString::from(format!("library-filter-source-{}", source.key())),
                    source.label(),
                    checked,
                    t.clone(),
                    window,
                    cx,
                    move |page, _, cx| page.toggle_source(source, cx),
                )
            })
            .collect();
        div()
            .id("library-filter-menu")
            .debug_selector(|| "library-filter-menu".into())
            .occlude()
            .role(gpui::Role::Menu)
            .aria_label("Filters")
            .on_mouse_down_out(cx.listener(|page, _, _, cx| page.close_filters(cx)))
            .child(crate::composer::popover(&t, 220., |menu| {
                menu.child(div().px(px(8.)).py(px(6.)).child(text(
                    "File type",
                    12.,
                    16.,
                    400.,
                    t.text_tertiary,
                )))
                .children(category_items)
                .child(div().h(px(1.)).mx(px(8.)).my(px(4.)).bg(t.border_subtle))
                .child(div().px(px(8.)).py(px(6.)).child(text(
                    "Source",
                    12.,
                    16.,
                    400.,
                    t.text_tertiary,
                )))
                .children(source_items)
            }))
    }

    fn filter_row(
        id: SharedString,
        label: &'static str,
        checked: bool,
        t: theme::Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
        press: impl Fn(&mut SpacePage, &mut Window, &mut Context<SpacePage>) + 'static,
    ) -> Stateful<Div> {
        let selector = id.to_string();
        let focus = focus::handle(id.clone(), 0, window, cx);
        let press = std::rc::Rc::new(press);
        let click_press = press.clone();
        focus::ring(
            div()
                .id(id)
                .role(gpui::Role::MenuItemCheckBox)
                .aria_label(label)
                .aria_toggled(if checked {
                    gpui::Toggled::True
                } else {
                    gpui::Toggled::False
                })
                .h(px(28.))
                .px(px(8.))
                .rounded(px(14.))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .hover(|d| d.bg(t.menu_item_hover))
                .child(text(label, 13., 18., 430., t.text))
                .when(checked, |d| {
                    d.child(icon("menu-check", 16., t.text).opacity(0.75))
                }),
            &focus,
            px(10.),
            px(2.),
            cx,
        )
        .debug_selector(move || selector.clone())
        .on_click(cx.listener(move |page, _, window, cx| click_press(page, window, cx)))
        .on_key_down(cx.listener(move |page, event: &KeyDownEvent, window, cx| {
            if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                press(page, window, cx);
                cx.stop_propagation();
            }
        }))
    }

    pub(super) fn library_body(
        &self,
        library: &Library,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let t = cx.theme().clone();
        if let Some(share) = &library.share {
            return self.share_body(share, window, cx);
        }
        let list = self.library_list(library, window, cx);
        let preview = self.preview_panel(library, &t, window, cx);
        let sharing = self.share_panel(library, &t, window, cx);
        let has_side = preview.is_some() || sharing.is_some();
        if has_side {
            let side = div()
                .w(px(264.))
                .flex_none()
                .flex()
                .flex_col()
                .gap(px(12.))
                .children(preview)
                .children(sharing);
            div()
                .flex()
                .items_start()
                .gap(px(16.))
                .child(div().flex_1().min_w_0().child(list))
                .child(side)
        } else {
            list
        }
    }

    fn library_list(&self, library: &Library, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let t = cx.theme().clone();
        let message = |s: &'static str| text(s, 14., 20., 400., t.text_secondary);
        let selection_bar = if library.selection.visible() {
            let selected_nodes: Vec<Node> = match &library.items {
                Items::Ready(nodes) => nodes
                    .iter()
                    .filter(|node| library.is_selected(&node.id))
                    .cloned()
                    .collect(),
                _ => Vec::new(),
            };
            let count = library.selected.len();
            let bar = div()
                .id("library-selection-bar")
                .debug_selector(|| "library-selection-bar".into())
                .h(px(36.))
                .mb(px(8.))
                .px(px(10.))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .rounded(px(10.))
                .bg(t.surface_secondary)
                .child(text(format!("{count} selected"), 13., 18., 500., t.text))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .when(!library.trash, |row| {
                            let nodes = selected_nodes.clone();
                            row.child(control_button(
                                "library-selection-move",
                                "Move…",
                                ButtonKind::Outline,
                                28.,
                                window,
                                cx,
                                move |page, _, cx| page.open_move(nodes.clone(), cx),
                            ))
                        })
                        .child({
                            let nodes = selected_nodes.clone();
                            let trash = library.trash;
                            control_button(
                                "library-selection-delete",
                                if trash { "Delete forever" } else { "Delete" },
                                ButtonKind::Danger,
                                28.,
                                window,
                                cx,
                                move |page, window, cx| {
                                    page.confirm_delete(nodes.clone(), trash, window, cx)
                                },
                            )
                        })
                        .child(control_button(
                            "library-selection-clear",
                            "Clear",
                            ButtonKind::Text,
                            28.,
                            window,
                            cx,
                            |page, _, cx| page.clear_selection(cx),
                        )),
                );
            Some(animate_panel(
                "library-selection-panel",
                library.selection.phase,
                bar,
                cx,
            ))
        } else {
            None
        };
        let nodes = match &library.items {
            Items::Loading => {
                return div().flex().flex_col().children(selection_bar).child(div());
            }
            Items::Failed => {
                return div().flex().flex_col().children(selection_bar).child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(message(
                            if library.tab == Tab::Favorites && !library.trash {
                                "Failed to load favorites"
                            } else {
                                "Failed to load files."
                            },
                        ))
                        .child(button(
                            "library-retry",
                            "Try again",
                            window,
                            cx,
                            |_, _, cx| cx.emit(Action::Load),
                        )),
                );
            }
            Items::Ready(nodes) if nodes.is_empty() => {
                let empty_folder = !library.trash && !library.path.is_empty();
                let filtered = library.filter_count() > 0 || !library.search.is_empty();
                let source = if library.categories.contains(&Category::Images) {
                    "No images yet"
                } else {
                    "No files found"
                };
                let line = message(if library.trash {
                    "No files found"
                } else if filtered {
                    source
                } else if empty_folder {
                    "This folder is empty."
                } else {
                    match library.tab {
                        Tab::All => "Create something new",
                        Tab::Suggested => "No suggested files yet",
                        Tab::Images => "No images yet",
                        Tab::Folders => "Create your first folder",
                        Tab::Favorites => "No favorites yet",
                    }
                });
                return div().flex().flex_col().children(selection_bar).child(
                    div()
                        .pl(px(if empty_folder { 12. } else { 0. }))
                        .child(line),
                );
            }
            Items::Ready(nodes) => nodes,
        };
        let rows: Vec<_> = nodes
            .iter()
            .enumerate()
            .map(|(i, node)| self.library_row(library, i, node, &t, window, cx))
            .collect();
        div().flex().flex_col().children(selection_bar).child(
            div()
                .id("library-list")
                .debug_selector(|| "library-list".into())
                .flex()
                .flex_col()
                .gap(px(2.))
                .role(gpui::Role::List)
                .aria_label("Library files")
                .children(rows),
        )
    }

    fn library_row(
        &self,
        library: &Library,
        index: usize,
        node: &Node,
        t: &theme::Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let selected = library.is_selected(&node.id);
        let active = library.active.as_deref() == Some(node.id.as_str());
        let menu_open = matches!(library.menu.phase, Phase::Open(_) | Phase::Closing(_))
            && library.menu.value.as_deref() == Some(node.id.as_str());
        let check_id = SharedString::from(format!("library-check-{index}"));
        let check_selector = check_id.to_string();
        let check_focus = focus::handle(check_id.clone(), 0, window, cx);
        let check_node = node.clone();
        let checkbox = focus::ring(
            div()
                .id(check_id)
                .role(gpui::Role::CheckBox)
                .aria_label(format!("Select {}", node.name))
                .aria_toggled(if selected {
                    gpui::Toggled::True
                } else {
                    gpui::Toggled::False
                })
                .size(px(16.))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .rounded(px(5.))
                .border_1()
                .border_color(if selected { t.accent } else { t.border_strong })
                .when(selected, |d| {
                    d.bg(t.accent)
                        .child(icon("menu-check-small", 12., t.text_inverse))
                }),
            &check_focus,
            px(10.),
            px(2.),
            cx,
        )
        .debug_selector(move || check_selector.clone())
        .on_click(cx.listener(move |page, _, _, cx| {
            page.toggle_selected(&check_node, cx);
            cx.stop_propagation();
        }));

        let menu_button = {
            let id = SharedString::from(format!("library-row-menu-{index}"));
            let focus = focus::handle(id.clone(), 0, window, cx);
            let node_id = node.id.clone();
            let node_name = node.name.clone();
            focus::ring(
                div()
                    .id(id)
                    .role(gpui::Role::Button)
                    .aria_label(format!("Open actions menu for {node_name}"))
                    .size(px(26.))
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .hover(|d| d.bg(t.ghost_hover))
                    .child(icon("diff-more", 16., t.text_secondary)),
                &focus,
                px(10.),
                px(2.),
                cx,
            )
            .debug_selector({
                let selector = format!("library-row-menu-{index}");
                move || selector.clone()
            })
            .on_click(cx.listener(move |page, _, _, cx| {
                page.toggle_menu(&node_id, cx);
                cx.stop_propagation();
            }))
        };

        let click_node = node.clone();
        let row_id = SharedString::from(format!("library-row-{}", node.id));
        let row_selector = row_id.to_string();
        let row = div()
            .id(row_id)
            .debug_selector(move || row_selector.clone())
            .h(px(52.))
            .flex()
            .items_center()
            .gap(px(10.))
            .px(px(8.))
            .rounded(px(10.))
            .when(selected || active, |d| d.bg(t.ghost_hover))
            .hover(|d| d.bg(t.ghost_hover))
            .child(checkbox)
            .child(icon(
                if node.folder {
                    "folder"
                } else if node.is_image() {
                    "diff-file-image"
                } else {
                    "diff-file-default"
                },
                18.,
                t.text_secondary,
            ))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(text(node.name.clone(), 14., 20., 430., t.text).truncate())
                    .child(text(node.subtitle(), 12., 16., 400., t.text_secondary).truncate()),
            )
            .child(menu_button)
            .on_click(cx.listener(move |page, _, _, cx| {
                if let Some(library) = page.library.as_ref()
                    && matches!(library.menu.phase, Phase::Open(_))
                {
                    return;
                }
                if click_node.folder {
                    if !library_is_trash(page) {
                        page.open_folder(&click_node, cx);
                    }
                } else {
                    page.open_preview(&click_node, cx);
                }
            }));
        if menu_open {
            let popup = self.menu_popup(library, node, t, window, cx);
            row.child(popup)
        } else {
            row
        }
    }

    fn menu_item(
        id: SharedString,
        label: impl Into<SharedString>,
        danger: bool,
        t: &theme::Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
        press: impl Fn(&mut SpacePage, &mut Window, &mut Context<SpacePage>) + 'static,
    ) -> Stateful<Div> {
        let label = label.into();
        let selector = id.to_string();
        let focus = focus::handle(id.clone(), 0, window, cx);
        let press = std::rc::Rc::new(press);
        let click_press = press.clone();
        focus::ring(
            div()
                .id(id)
                .role(gpui::Role::MenuItem)
                .aria_label(label.clone())
                .h(px(30.))
                .px(px(10.))
                .rounded(px(10.))
                .flex()
                .items_center()
                .hover(|d| d.bg(t.menu_item_hover))
                .child(text(
                    label,
                    13.,
                    18.,
                    430.,
                    if danger { t.text_error } else { t.text },
                )),
            &focus,
            px(10.),
            px(2.),
            cx,
        )
        .debug_selector(move || selector.clone())
        .on_click(cx.listener(move |page, _, window, cx| {
            click_press(page, window, cx);
            cx.stop_propagation();
        }))
        .on_key_down(cx.listener(move |page, event: &KeyDownEvent, window, cx| {
            if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                press(page, window, cx);
                cx.stop_propagation();
            }
        }))
    }

    fn menu_popup(
        &self,
        library: &Library,
        node: &Node,
        t: &theme::Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let mut items: Vec<gpui::AnyElement> = Vec::new();
        let fav_label = if node.favorite_id.is_some() {
            "Remove from Favorites"
        } else {
            "Add to Favorites"
        };
        if library.trash {
            let restore = node.clone();
            items.push(
                Self::menu_item(
                    "library-menu-restore".into(),
                    "Restore",
                    false,
                    t,
                    window,
                    cx,
                    move |_, _, cx| cx.emit(Action::Restore(restore.clone())),
                )
                .into_any_element(),
            );
            let delete = node.clone();
            items.push(
                Self::menu_item(
                    "library-menu-permanent-delete".into(),
                    "Permanently delete",
                    true,
                    t,
                    window,
                    cx,
                    move |page, window, cx| {
                        page.confirm_delete(vec![delete.clone()], true, window, cx)
                    },
                )
                .into_any_element(),
            );
        } else if node.folder {
            let share = node.clone();
            items.push(
                Self::menu_item(
                    "library-menu-share".into(),
                    "Share",
                    false,
                    t,
                    window,
                    cx,
                    move |page, _, cx| page.open_sharing(&share, cx),
                )
                .into_any_element(),
            );
            let rename = node.clone();
            items.push(
                Self::menu_item(
                    "library-menu-rename".into(),
                    "Rename",
                    false,
                    t,
                    window,
                    cx,
                    move |page, window, cx| page.open_rename(&rename, window, cx),
                )
                .into_any_element(),
            );
            let move_node = node.clone();
            items.push(
                Self::menu_item(
                    "library-menu-move".into(),
                    "Move…",
                    false,
                    t,
                    window,
                    cx,
                    move |page, _, cx| page.open_move(vec![move_node.clone()], cx),
                )
                .into_any_element(),
            );
            let delete = node.clone();
            items.push(
                Self::menu_item(
                    "library-menu-delete".into(),
                    "Delete folder",
                    true,
                    t,
                    window,
                    cx,
                    move |page, window, cx| {
                        page.confirm_delete(vec![delete.clone()], false, window, cx)
                    },
                )
                .into_any_element(),
            );
        } else {
            let preview = node.clone();
            items.push(
                Self::menu_item(
                    "library-menu-preview".into(),
                    "Preview",
                    false,
                    t,
                    window,
                    cx,
                    move |page, _, cx| page.open_preview(&preview, cx),
                )
                .into_any_element(),
            );
            let share = node.clone();
            items.push(
                Self::menu_item(
                    "library-menu-share".into(),
                    "Share",
                    false,
                    t,
                    window,
                    cx,
                    move |page, _, cx| page.open_sharing(&share, cx),
                )
                .into_any_element(),
            );
            let rename = node.clone();
            items.push(
                Self::menu_item(
                    "library-menu-rename".into(),
                    "Rename",
                    false,
                    t,
                    window,
                    cx,
                    move |page, window, cx| page.open_rename(&rename, window, cx),
                )
                .into_any_element(),
            );
            let move_node = node.clone();
            items.push(
                Self::menu_item(
                    "library-menu-move".into(),
                    "Move…",
                    false,
                    t,
                    window,
                    cx,
                    move |page, _, cx| page.open_move(vec![move_node.clone()], cx),
                )
                .into_any_element(),
            );
            let favorite = node.clone();
            items.push(
                Self::menu_item(
                    "library-menu-favorite".into(),
                    fav_label,
                    false,
                    t,
                    window,
                    cx,
                    move |_, _, cx| cx.emit(Action::Favorite(favorite.clone())),
                )
                .into_any_element(),
            );
            let delete = node.clone();
            items.push(
                Self::menu_item(
                    "library-menu-delete".into(),
                    "Delete",
                    true,
                    t,
                    window,
                    cx,
                    move |page, window, cx| {
                        page.confirm_delete(vec![delete.clone()], false, window, cx)
                    },
                )
                .into_any_element(),
            );
        }
        let menu = div()
            .id("library-actions-menu")
            .debug_selector(|| "library-actions-menu".into())
            .occlude()
            .role(gpui::Role::Menu)
            .aria_label("Library item actions")
            .on_mouse_down_out(cx.listener(|page, _, _, cx| page.close_menu(cx)))
            .child(crate::composer::popover(t, 190., |menu| {
                menu.children(items)
            }));
        deferred(
            div().absolute().top(px(44.)).right(px(4.)).child(
                anchored()
                    .anchor(Anchor::TopRight)
                    .snap_to_window_with_margin(px(7.))
                    .child(menu),
            ),
        )
        .with_priority(1)
        .into_any_element()
    }

    fn preview_panel(
        &self,
        library: &Library,
        t: &theme::Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let preview = library.preview.value.as_ref()?;
        if !library.preview.visible() {
            return None;
        }
        let box_content: gpui::AnyElement = match preview {
            Preview::Loading { .. } => {
                text("Loading preview…", 12., 16., 400., t.text_secondary).into_any_element()
            }
            Preview::Failed { name, .. } => div()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(4.))
                .child(icon("diff-file-default", 28., t.text_secondary))
                .child(text(name.clone(), 12., 16., 400., t.text_secondary))
                .into_any_element(),
            Preview::Ready(file) => {
                if file.is_image()
                    && let Some((id, image)) = &self.preview_image
                    && id == &file.id
                {
                    div()
                        .size_full()
                        .child(gpui::img(image.clone()).size_full())
                        .into_any_element()
                } else if file.is_image() {
                    div()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(px(4.))
                        .child(icon("diff-file-image", 28., t.text_secondary))
                        .child(text(file.type_label(), 12., 16., 500., t.text_secondary))
                        .into_any_element()
                } else {
                    div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(text(file.type_label(), 16., 20., 500., t.text_secondary))
                        .into_any_element()
                }
            }
        };
        let (name, size) = match preview {
            Preview::Ready(file) => (file.name.clone(), file.size),
            Preview::Loading { name, .. } | Preview::Failed { name, .. } => (name.clone(), None),
        };
        let body = div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(text("Preview", 14., 20., 500., t.text))
            .child(
                div()
                    .w_full()
                    .h(px(124.))
                    .rounded(px(12.))
                    .border_1()
                    .border_color(t.border_subtle)
                    .bg(t.surface_secondary)
                    .overflow_hidden()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(box_content),
            )
            .child(text(name, 13., 18., 500., t.text).truncate())
            .when_some(size, |d, size| {
                d.child(text(format_size(size), 12., 16., 400., t.text_secondary))
            });
        let close_node = match preview {
            Preview::Ready(file) => Node {
                id: file.id.clone(),
                name: file.name.clone(),
                folder: false,
                parent: None,
                file_id: None,
                favorite_id: None,
                size: file.size,
                mime_type: file.mime_type.clone(),
                extension: file.extension.clone(),
                category: file.category.clone(),
                source: file.source.clone(),
                download_url: file.download_url.clone(),
                thumbnail_url: file.thumbnail_url.clone(),
                updated_at: file.updated_at.clone(),
            },
            Preview::Loading { id, name } | Preview::Failed { id, name } => Node {
                id: id.clone(),
                name: name.clone(),
                folder: false,
                parent: None,
                file_id: None,
                favorite_id: None,
                size: None,
                mime_type: None,
                extension: None,
                category: None,
                source: None,
                download_url: None,
                thumbnail_url: None,
                updated_at: None,
            },
        };
        let body = body.child(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .child(control_button(
                    "library-preview-share",
                    "Share",
                    ButtonKind::Outline,
                    28.,
                    window,
                    cx,
                    move |page, _, cx| page.open_sharing(&close_node, cx),
                )),
        );
        Some(animate_panel(
            "library-preview-panel",
            library.preview.phase,
            body,
            cx,
        ))
    }

    fn share_panel(
        &self,
        library: &Library,
        t: &theme::Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let sharing = library.sharing.value.as_ref()?;
        if !library.sharing.visible() {
            return None;
        }
        let title = format!("Share '{}'", sharing.item.name);
        let entries: Vec<gpui::AnyElement> = match &sharing.load {
            ShareLoad::Loading => {
                vec![text("Loading sharing…", 12., 16., 400., t.text_secondary).into_any_element()]
            }
            ShareLoad::Failed => vec![
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(text(
                        "Couldn't load sharing",
                        12.,
                        16.,
                        400.,
                        t.text_secondary,
                    ))
                    .child(button("library-share-retry", "Try again", window, cx, {
                        let item = sharing.item.clone();
                        move |_, _, cx| cx.emit(Action::LoadShares(item.clone()))
                    }))
                    .into_any_element(),
            ],
            ShareLoad::Ready(list) if list.is_empty() => {
                vec![
                    text("Only you have access", 12., 16., 400., t.text_secondary)
                        .into_any_element(),
                ]
            }
            ShareLoad::Ready(list) => list
                .iter()
                .map(|entry| {
                    div()
                        .flex()
                        .items_center()
                        .justify_end()
                        .gap(px(4.))
                        .child(text(
                            format!("{} · {}", entry.name, entry.role),
                            12.,
                            16.,
                            400.,
                            t.text_secondary,
                        ))
                        .into_any_element()
                })
                .collect(),
        };
        let invite_focus = self.library_invite.clone();
        let invite_box = div()
            .id("library-share-invite")
            .debug_selector(|| "library-share-invite".into())
            .flex_1()
            .min_w_0()
            .h(px(32.))
            .px(px(10.))
            .flex()
            .items_center()
            .rounded(px(10.))
            .border_1()
            .border_color(t.border_subtle)
            .bg(t.surface)
            .on_key_down(cx.listener(|page, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key.as_str() == "enter" {
                    page.submit_library_invite(cx);
                    cx.stop_propagation();
                }
            }))
            .on_click(cx.listener(move |_, _, window, cx| {
                window.focus(&invite_focus.read(cx).focus_handle(cx), cx);
            }))
            .child(self.library_invite.clone());
        let sending = sharing.sending;
        let item = sharing.item.clone();
        let send_label = if sending { "Sending…" } else { "Send" };
        let copy_label = if sharing.copied {
            "Copied"
        } else {
            "Copy link"
        };
        let close_item = item.clone();
        let card = div()
            .id("library-share-panel")
            .debug_selector(|| "library-share-panel".into())
            .role(gpui::Role::Dialog)
            .aria_label(format!("Share {}", item.name))
            .w_full()
            .p(px(14.))
            .rounded(px(16.))
            .border_1()
            .border_color(t.border_strong)
            .bg(t.surface_elevated)
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.))
                    .child(text(title, 14., 20., 600., t.text).truncate())
                    .child({
                        let id = SharedString::from("library-share-close");
                        let focus = focus::handle(id.clone(), 0, window, cx);
                        focus::ring(
                            div()
                                .id(id)
                                .role(gpui::Role::Button)
                                .aria_label("Close sharing")
                                .size(px(24.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded_full()
                                .hover(|d| d.bg(t.ghost_hover))
                                .child(icon("close", 14., t.text_secondary)),
                            &focus,
                            px(10.),
                            px(2.),
                            cx,
                        )
                        .debug_selector(|| "library-share-close".into())
                        .on_click(cx.listener(move |page, _, _, cx| {
                            let _ = &close_item;
                            page.close_sharing(cx);
                            cx.stop_propagation();
                        }))
                    }),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(invite_box)
                    .child(control_button(
                        "library-share-send",
                        send_label,
                        ButtonKind::Outline,
                        32.,
                        window,
                        cx,
                        move |page, _, cx| page.submit_library_invite(cx),
                    )),
            )
            .when_some(sharing.error.clone(), |d, error| {
                d.child(text(error, 12., 16., 400., t.text_error))
            })
            .child(
                div().flex().flex_col().gap(px(4.)).child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .flex_wrap()
                        .child(control_button(
                            "library-share-copy",
                            copy_label,
                            ButtonKind::Outline,
                            28.,
                            window,
                            cx,
                            {
                                let item = item.clone();
                                move |page, _, cx| page.copy_library_share_link(&item, cx)
                            },
                        ))
                        .children(entries),
                ),
            );
        Some(animate_panel(
            "library-share-dialog",
            library.sharing.phase,
            card,
            cx,
        ))
    }

    /// The dialog overlay for New folder, Rename and Move.
    pub(super) fn library_dialog_overlay(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let library = self.library.as_ref()?;
        let dialog = library.dialog.value.as_ref()?;
        if !library.dialog.visible() {
            return None;
        }
        let t = cx.theme().clone();
        let card = match &dialog.kind {
            DialogKind::NewFolder { .. } | DialogKind::Rename { .. } => {
                let (title, label, submit_label) = match &dialog.kind {
                    DialogKind::NewFolder { .. } => ("New folder", "Folder name", "Create"),
                    DialogKind::Rename { node } => (
                        if node.folder {
                            "Rename folder"
                        } else {
                            "Rename file"
                        },
                        if node.folder {
                            "Folder name"
                        } else {
                            "File name"
                        },
                        if dialog.pending {
                            "Renaming…"
                        } else {
                            "Rename"
                        },
                    ),
                    DialogKind::Move(_) => unreachable!(),
                };
                let suffix = match &dialog.kind {
                    DialogKind::Rename { node } if !node.folder => {
                        name_suffix(&node.name).to_owned()
                    }
                    _ => String::new(),
                };
                let mut field_row = div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .h(px(36.))
                    .px(px(10.))
                    .rounded(px(10.))
                    .border_1()
                    .border_color(t.border_subtle)
                    .bg(t.surface)
                    .child(div().flex_1().min_w_0().child(self.library_field.clone()));
                if !suffix.is_empty() {
                    field_row = field_row.child(text(suffix, 14., 20., 430., t.text_secondary));
                }
                div()
                    .w(px(420.))
                    .max_w(relative(0.92))
                    .p(px(20.))
                    .rounded(px(20.))
                    .border_1()
                    .border_color(t.border_strong)
                    .bg(t.surface_elevated)
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .child(text(title, 18., 26., 600., t.text))
                    .child(text(label, 13., 19., 500., t.text_secondary))
                    .child(field_row)
                    .when_some(dialog.error.clone(), |d, error| {
                        d.child(text(error, 13., 18., 430., t.text_error))
                    })
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap(px(8.))
                            .child(control_button(
                                "library-dialog-cancel",
                                "Cancel",
                                ButtonKind::Outline,
                                36.,
                                window,
                                cx,
                                |page, _, cx| page.cancel_library_dialog(cx),
                            ))
                            .child(control_button(
                                "library-dialog-submit",
                                submit_label,
                                ButtonKind::Primary,
                                36.,
                                window,
                                cx,
                                |page, _, cx| page.submit_library_dialog(cx),
                            )),
                    )
            }
            DialogKind::Move(move_dialog) => {
                let mut trail = div().flex().items_center().gap(px(4.)).min_w_0();
                trail = trail.child(button(
                    "library-move-root",
                    "Library",
                    window,
                    cx,
                    |page, _, cx| page.move_crumb(0, cx),
                ));
                for (i, (_, name)) in move_dialog.path.iter().enumerate() {
                    trail = trail
                        .child(icon("chevron-right", 14., t.text_tertiary))
                        .child(button(
                            format!("library-move-crumb-{i}"),
                            name.clone(),
                            window,
                            cx,
                            move |page, _, cx| page.move_crumb(i + 1, cx),
                        ));
                }
                let folders: Vec<gpui::AnyElement> = match &move_dialog.folders {
                    MoveFolders::Loading => vec![
                        text("Loading folders…", 13., 18., 400., t.text_secondary)
                            .into_any_element(),
                    ],
                    MoveFolders::Failed => vec![
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(text(
                                "Failed to load files.",
                                13.,
                                18.,
                                400.,
                                t.text_secondary,
                            ))
                            .child(button(
                                "library-move-retry",
                                "Try again",
                                window,
                                cx,
                                |page, _, cx| {
                                    let directory = page
                                        .library
                                        .as_ref()
                                        .and_then(|library| library.dialog.value.as_ref())
                                        .and_then(|dialog| match &dialog.kind {
                                            DialogKind::Move(move_dialog) => {
                                                move_dialog.dest.clone()
                                            }
                                            _ => None,
                                        });
                                    cx.emit(Action::LoadMoveFolders { directory });
                                },
                            ))
                            .into_any_element(),
                    ],
                    MoveFolders::Ready(list) if list.is_empty() => vec![
                        text("This folder is empty", 13., 18., 400., t.text_secondary)
                            .into_any_element(),
                    ],
                    MoveFolders::Ready(list) => list
                        .iter()
                        .map(|folder| {
                            let folder = folder.clone();
                            let id =
                                SharedString::from(format!("library-move-folder-{}", folder.id));
                            let selector = id.to_string();
                            let focus = focus::handle(id.clone(), 0, window, cx);
                            focus::ring(
                                div()
                                    .id(id)
                                    .role(gpui::Role::Button)
                                    .aria_label(folder.name.clone())
                                    .h(px(38.))
                                    .px(px(10.))
                                    .flex()
                                    .items_center()
                                    .gap(px(8.))
                                    .rounded(px(10.))
                                    .hover(|d| d.bg(t.ghost_hover))
                                    .child(icon("folder", 16., t.text_secondary))
                                    .child(text(folder.name.clone(), 13., 18., 430., t.text)),
                                &focus,
                                px(10.),
                                px(2.),
                                cx,
                            )
                            .debug_selector(move || selector)
                            .on_click(cx.listener(move |page, _, _, cx| {
                                page.enter_move_folder(&folder, cx);
                            }))
                            .into_any_element()
                        })
                        .collect(),
                };
                let current_dest = move_dialog.dest.clone();
                let same_dest = move_dialog
                    .nodes
                    .iter()
                    .all(|node| node.parent == current_dest);
                let move_nodes = move_dialog.nodes.clone();
                div()
                    .w(px(480.))
                    .max_w(relative(0.92))
                    .p(px(20.))
                    .rounded(px(20.))
                    .border_1()
                    .border_color(t.border_strong)
                    .bg(t.surface_elevated)
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .child(text("Move to…", 18., 26., 600., t.text))
                    .child(
                        div()
                            .id("library-move-breadcrumbs")
                            .flex()
                            .items_center()
                            .gap(px(4.))
                            .min_w_0()
                            .child(trail),
                    )
                    .child(
                        div()
                            .id("library-move-folders")
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .max_h(px(260.))
                            .overflow_y_scroll()
                            .children(folders),
                    )
                    .when_some(dialog.error.clone(), |d, error| {
                        d.child(text(error, 13., 18., 430., t.text_error))
                    })
                    .child(
                        div()
                            .flex()
                            .justify_between()
                            .items_center()
                            .gap(px(8.))
                            .child(control_button(
                                "library-move-new-folder",
                                "New folder",
                                ButtonKind::Text,
                                36.,
                                window,
                                cx,
                                move |page, window, cx| {
                                    let parent = current_dest.clone();
                                    page.open_dialog(
                                        Dialog {
                                            kind: DialogKind::NewFolder { parent },
                                            error: None,
                                            pending: false,
                                        },
                                        "",
                                        "Folder name",
                                        cx,
                                    );
                                    let field = page.library_field.clone();
                                    window.focus(&field.read(cx).focus_handle(cx), cx);
                                },
                            ))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.))
                                    .child(control_button(
                                        "library-move-cancel",
                                        "Cancel",
                                        ButtonKind::Outline,
                                        36.,
                                        window,
                                        cx,
                                        |page, _, cx| page.cancel_library_dialog(cx),
                                    ))
                                    .child(control_button(
                                        "library-move-confirm",
                                        if dialog.pending {
                                            "Moving…"
                                        } else {
                                            "Move here"
                                        },
                                        ButtonKind::Primary,
                                        36.,
                                        window,
                                        cx,
                                        move |page, _, cx| {
                                            let _ = &move_nodes;
                                            page.submit_library_dialog(cx)
                                        },
                                    )),
                            ),
                    )
                    .when(same_dest, |d| {
                        d.child(text(
                            "Items are already in this folder",
                            12.,
                            16.,
                            400.,
                            t.text_secondary,
                        ))
                    })
            }
        };
        let card = div()
            .id("library-dialog")
            .debug_selector(|| "library-dialog".into())
            .role(gpui::Role::Dialog)
            .aria_label("Library dialog")
            .capture_key_down(cx.listener(|page, event: &KeyDownEvent, _, cx| {
                match event.keystroke.key.as_str() {
                    "escape" => {
                        page.cancel_library_dialog(cx);
                        cx.stop_propagation();
                    }
                    "enter" => {
                        page.submit_library_dialog(cx);
                        cx.stop_propagation();
                    }
                    _ => {}
                }
            }))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(card);
        let overlay = div()
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .bg(t.dialog_overlay)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|page, _, _, cx| page.cancel_library_dialog(cx)),
            )
            .child(card);
        Some(animate_panel(
            "library-dialog-panel",
            library.dialog.phase,
            overlay,
            cx,
        ))
    }

    /// The original's `/library/share/*` page: an invitation card or the unavailable state.
    fn share_body(&self, share: &Share, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let t = cx.theme().clone();
        let heading = |s: String| text(s, 20., 28., 500., t.text);
        let note = |s: String| text(s, 14., 20., 400., t.text_secondary);
        let back = |window: &mut Window, cx: &mut Context<Self>| {
            button(
                "library-share-back",
                "Back to Library",
                window,
                cx,
                |page, _, cx| page.open_library(cx),
            )
        };
        let card = div()
            .flex()
            .flex_col()
            .items_start()
            .gap(px(12.))
            .py(px(24.));
        match share {
            Share::Loading => div(),
            Share::Unavailable => card
                .child(heading("Unable to open this shared item".into()))
                .child(note(
                    "Ask the owner to share it with you, or switch to an account with access"
                        .into(),
                ))
                .child(
                    div()
                        .flex()
                        .gap(px(8.))
                        .child(button(
                            "library-share-retry",
                            "Try again",
                            window,
                            cx,
                            |_, _, cx| cx.emit(Action::ResolveShare),
                        ))
                        .child(back(window, cx)),
                ),
            Share::Invitation(i) if i.status == "accepted" => {
                let id = i.id.clone();
                card.child(heading("This invitation was already accepted".into()))
                    .child(button(
                        "library-share-open",
                        "Open in ChatGPT",
                        window,
                        cx,
                        move |page, _, cx| page.invitation_accepted(id.clone(), cx),
                    ))
            }
            Share::Invitation(i) if i.status != "pending" => card
                .child(heading("This invitation is no longer available".into()))
                .child(back(window, cx)),
            // The invitation itself is the dialog [`Self::share_dialog`] opens.
            Share::Invitation(_) => div(),
        }
    }
}

fn library_is_trash(page: &SpacePage) -> bool {
    page.library.as_ref().is_some_and(|library| library.trash)
}
