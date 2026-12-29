use crate::common;

use anyhow::{Context as _, Result, anyhow, bail, ensure};
use app::SidePanel;
use app::host::{Host, Identity, Request};
use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use common::{Fx, SUBTRACT};
use gpui::Entity;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;
use tungstenite::Message;
use tungstenite::handshake::server::{Request as Handshake, Response};
use ui::screens::space::{
    Pages,
    document::{Content, PageView},
};
use ui::workspace::WorkspaceLayout;
use yrs::{
    Array as _, Doc, Map as _, MapPrelim, ReadTxn as _, StateVector, Text as _, TextPrelim,
    Transact as _, TransactionMut, WriteTxn as _,
};

struct Room {
    doc: Doc,
    sequence: u64,
    frames: Option<mpsc::Sender<String>>,
    left: bool,
}

struct Rooms(Mutex<HashMap<String, Room>>);

impl Rooms {
    fn with_page(id: &str, title: &str, blocks: &[(&str, &str)]) -> Arc<Self> {
        let rooms = Arc::new(Self(Mutex::default()));
        rooms.add(id, title, blocks);
        rooms
    }

    fn add(&self, id: &str, title: &str, blocks: &[(&str, &str)]) {
        let doc = Doc::new();
        {
            let mut txn = doc.transact_mut();
            txn.get_or_insert_text("title").insert(&mut txn, 0, title);
            for (id, markdown) in blocks {
                add_block(&mut txn, id, markdown);
            }
        }
        let room = Room {
            doc,
            sequence: 4,
            frames: None,
            left: false,
        };
        self.0.lock().unwrap().insert(id.to_owned(), room);
    }

    fn commit(&self, id: &str, change: impl FnOnce(&mut TransactionMut)) -> Result<()> {
        let mut rooms = self.0.lock().unwrap();
        let room = rooms.get_mut(id).context("room")?;
        let update = {
            let mut txn = room.doc.transact_mut();
            change(&mut txn);
            BASE64.encode(txn.encode_update_v1())
        };
        room.sequence += 1;
        let frame = json!({
            "type": "committed_update",
            "sequence": room.sequence,
            "update": update,
        });
        room.frames
            .as_ref()
            .context("nobody is in the room")?
            .send(frame.to_string())?;
        Ok(())
    }

    fn left(&self, id: &str) -> bool {
        self.0.lock().unwrap()[id].left
    }

    #[allow(clippy::result_large_err)]
    fn serve(&self, stream: TcpStream) -> Result<()> {
        let mut page_id = String::new();
        let mut socket =
            tungstenite::accept_hdr(stream, |request: &Handshake, mut response: Response| {
                let protocol = request.headers()["sec-websocket-protocol"].clone();
                page_id = protocol
                    .to_str()
                    .unwrap()
                    .strip_prefix("pages-realtime-room.")
                    .unwrap()
                    .to_owned();
                response
                    .headers_mut()
                    .insert("sec-websocket-protocol", protocol);
                Ok(response)
            })
            .map_err(|error| anyhow!("{error}"))?;
        let hello: Value = serde_json::from_str(socket.read()?.to_text()?)?;
        ensure!(hello["type"] == "sync_step_1", "{hello}");
        let (sender, frames) = mpsc::channel();
        let sync = {
            let mut rooms = self.0.lock().unwrap();
            let room = rooms.get_mut(&page_id).context("room")?;
            room.frames = Some(sender);
            json!({
                "type": "sync_step_2",
                "document_type": "page",
                "committed_sequence": room.sequence,
                "update": BASE64.encode(
                    room.doc.transact().encode_state_as_update_v1(&StateVector::default())
                ),
            })
        };
        socket.send(Message::Text(sync.to_string().into()))?;
        socket
            .get_ref()
            .set_read_timeout(Some(Duration::from_millis(20)))?;
        loop {
            while let Ok(frame) = frames.try_recv() {
                socket.send(Message::Text(frame.into()))?;
            }
            match socket.read() {
                Err(tungstenite::Error::Io(error))
                    if matches!(
                        error.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                    ) => {}
                Ok(Message::Close(_)) | Err(_) => break,
                Ok(_) => {}
            }
        }
        self.0.lock().unwrap().get_mut(&page_id).unwrap().left = true;
        Ok(())
    }
}

fn add_block(txn: &mut TransactionMut, id: &str, markdown: &str) {
    let order = txn.get_or_insert_array("topLevelBlockIds");
    let end = order.len(txn);
    order.insert(txn, end, id);
    let blocks = txn.get_or_insert_map("blocksById");
    let block = blocks.insert(txn, id, MapPrelim::default());
    block.insert(txn, "kind", "markdown");
    block.insert(txn, "markdown", TextPrelim::new(markdown));
}

struct PagesHost {
    rooms: Arc<Rooms>,
    endpoint: String,
    scopes: Mutex<Vec<String>>,
}

impl PagesHost {
    fn serving(rooms: Arc<Rooms>) -> Result<Arc<Self>> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let endpoint = format!("ws://{}/ws", listener.local_addr()?);
        let served = rooms.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let rooms = served.clone();
                std::thread::spawn(move || rooms.serve(stream));
            }
        });
        Ok(Arc::new(Self {
            rooms,
            endpoint,
            scopes: Mutex::default(),
        }))
    }
}

impl Host for PagesHost {
    fn fetch(&self, request: &Request) -> Result<Value> {
        let Request::Http(http) = request else {
            bail!("unexpected local request");
        };
        let method = http["method"].as_str().context("method")?;
        let url = http["url"].as_str().context("url")?;
        let path = url.split_once('?').map_or(url, |(path, _)| path);
        let body = match (method, path) {
            ("GET", "/spaces/v2") => json!({"items": [], "next_cursor": null}),
            ("GET", "/pages") => json!({
                "items": [{
                    "page_id": "page_plan",
                    "title": "Launch plan",
                    "document_type": "page",
                    "last_used_at": "2026-12-28T09:00:00Z",
                }],
                "next_cursor": null,
            }),
            ("POST", "/pages") => {
                self.rooms.add("page_new", "", &[]);
                json!({"metadata": {"page_id": "page_new", "document_type": "page"}})
            }
            ("POST", "/pages/page_plan/realtime-token" | "/pages/page_new/realtime-token") => {
                let body: Value = serde_json::from_str(http["body"].as_str().context("body")?)?;
                let scope = body["requested_scope"]
                    .as_str()
                    .context("scope")?
                    .to_owned();
                self.scopes.lock().unwrap().push(scope.clone());
                if scope == "write" && path.contains("page_plan") {
                    return Ok(json!({"status": 403, "body": "{}"}));
                }
                json!({
                    "endpoint": self.endpoint,
                    "token": "room-token",
                    "granted_scope": scope,
                })
            }
            _ => bail!("unexpected {method} {url}"),
        };
        Ok(json!({"status": 200, "body": body.to_string()}))
    }

    fn identity(&self) -> Option<Identity> {
        Some(Identity {
            account_id: "00000000-0000-4000-8000-000000000000".into(),
            user_id: "user-000000000000000000000000".into(),
            device_id: "space-page-fixture".into(),
        })
    }

    fn projects(&self) -> Result<Vec<ui::screens::sidebar::Project>> {
        Ok(Vec::new())
    }
}

fn open_page(fx: &Fx) -> Option<Entity<PageView>> {
    fx.read(|root, _| match root.side_panel()? {
        SidePanel::Page(key) => root.page_tab(key).cloned(),
        _ => None,
    })
}

fn shown(fx: &Fx) -> Option<(String, Vec<String>, bool)> {
    let page = open_page(fx)?;
    fx.read(|_, cx| match &page.read(cx).document.content {
        Content::Ready {
            title,
            blocks,
            edit,
        } => Some((
            title.clone(),
            blocks.iter().map(|block| block.markdown.clone()).collect(),
            edit.is_some(),
        )),
        _ => None,
    })
}

fn tab_names(fx: &Fx) -> Vec<String> {
    fx.read(|root, cx| {
        root.split().map_or_else(Vec::new, |split| {
            let tabs = split.read(cx).tabs();
            tabs.iter().map(|tab| tab.label.to_string()).collect()
        })
    })
}

fn listed(fx: &Fx) -> Vec<String> {
    fx.read(
        |root, cx| match &root.space_page().unwrap().read(cx).pages {
            Pages::Ready(pages) => pages.iter().map(|page| page.label().to_owned()).collect(),
            _ => Vec::new(),
        },
    )
}

fn layout(fx: &Fx) -> WorkspaceLayout {
    fx.read(|root, _| root.workspace_layout())
}

fn open_from_list(rooms: &Arc<Rooms>) -> Result<(Fx, Arc<PagesHost>)> {
    let host = PagesHost::serving(rooms.clone())?;
    let mut fx = Fx::new()?;
    fx.root
        .update(&mut fx.cx, |root, cx| root.set_host(host.clone(), cx));
    fx.action(Box::new(ui::OpenSpace))?;
    fx.wait("the Pages list", |fx| fx.visible_id("page-page_plan"))?;
    fx.click_id("page-page_plan")?;
    fx.wait("the Page", |fx| shown(fx).is_some())?;
    Ok((fx, host))
}

#[test]
fn a_read_only_page_tab_follows_committed_updates_until_it_closes() -> Result<()> {
    let rooms = Rooms::with_page("page_plan", "", &[("b1", "Goals for the week")]);
    let (mut fx, host) = open_from_list(&rooms)?;
    ensure!(
        shown(&fx) == Some((String::new(), vec!["Goals for the week".into()], false)),
        "{:?}",
        shown(&fx)
    );
    ensure!(*host.scopes.lock().unwrap() == ["write", "read"]);
    ensure!(!fx.visible_id("page-formatting-toolbar"));
    ensure!(tab_names(&fx) == ["Page"], "{:?}", tab_names(&fx));

    rooms.commit("page_plan", |txn| {
        let title = txn.get_or_insert_text("title");
        title.insert(txn, 0, "Launch plan v2");
        add_block(txn, "b2", "- Send the invites");
    })?;
    fx.wait("the committed update", |fx| {
        shown(fx)
            == Some((
                "Launch plan v2".into(),
                vec!["Goals for the week".into(), "- Send the invites".into()],
                false,
            ))
    })?;
    ensure!(tab_names(&fx) == ["Launch plan v2"], "{:?}", tab_names(&fx));
    ensure!(listed(&fx) == ["Launch plan v2"], "{:?}", listed(&fx));
    ensure!(!rooms.left("page_plan"));

    fx.keys("cmd-w")?;
    ensure!(open_page(&fx).is_none());
    fx.wait("the room to close", |fx| {
        fx.advance(Duration::from_secs(1)).is_ok() && rooms.left("page_plan")
    })?;
    ensure!(fx.visible_id("page-page_plan"));

    fx.keys("cmd-shift-t")?;
    fx.wait("the reopened Page", |fx| {
        shown(fx).is_some_and(|(title, ..)| title == "Launch plan v2")
    })?;
    Ok(())
}

#[test]
fn a_page_from_the_space_list_fills_the_window_until_the_full_view_button() -> Result<()> {
    let rooms = Rooms::with_page("page_plan", "Launch plan", &[("b1", "Goals for the week")]);
    let (mut fx, _host) = open_from_list(&rooms)?;
    ensure!(layout(&fx) == WorkspaceLayout::Full);
    ensure!(!fx.visible_id("page-page_plan"));
    let (forward, tab) = (
        fx.require_bounds_id("forward")?,
        fx.require_bounds_id("side-tab-0")?,
    );
    ensure!(
        tab.left() >= forward.right(),
        "the tab {tab:?} covers the Forward button {forward:?}"
    );

    fx.click_id("workspace-full-view")?;
    ensure!(layout(&fx) == WorkspaceLayout::Split);
    ensure!(fx.visible_id("page-page_plan"));
    ensure!(
        fx.read(|root, cx| root.space_page().unwrap().read(cx).hovered.is_none()),
        "the Page row still counts as hovered after the pointer left it"
    );
    let page = open_page(&fx).context("the Page beside the list")?;

    fx.click_id("page-page_plan")?;
    ensure!(open_page(&fx) == Some(page));
    ensure!(tab_names(&fx) == ["Launch plan"], "{:?}", tab_names(&fx));
    ensure!(layout(&fx) == WorkspaceLayout::Split);

    fx.click_id("workspace-full-view")?;
    ensure!(layout(&fx) == WorkspaceLayout::Full);
    ensure!(!fx.visible_id("page-page_plan"));
    Ok(())
}

#[test]
fn space_and_a_chat_keep_their_own_tabs() -> Result<()> {
    let rooms = Rooms::with_page("page_plan", "Launch plan", &[("b1", "Goals for the week")]);
    let (mut fx, _host) = open_from_list(&rooms)?;
    fx.keys("cmd-2")?;
    fx.wait_thread(SUBTRACT)?;
    ensure!(fx.read(|root, _| root.side_tabs().is_empty()));
    fx.action(Box::new(ui::OpenChangesPanel))?;
    ensure!(fx.read(|root, _| root.side_tabs() == [SidePanel::Changes]));

    fx.action(Box::new(ui::OpenSpace))?;
    ensure!(tab_names(&fx) == ["Launch plan"], "{:?}", tab_names(&fx));
    ensure!(!rooms.left("page_plan"));
    Ok(())
}

#[test]
fn new_page_in_the_space_tabs_puts_the_cursor_in_its_title() -> Result<()> {
    let rooms = Rooms::with_page("page_plan", "Launch plan", &[("b1", "Goals for the week")]);
    let (mut fx, _host) = open_from_list(&rooms)?;
    fx.click_id("strip-new-tab")?;
    fx.wait("New page", |fx| fx.visible_id("new-tab-new-page"))?;
    crate::new_tab::click_left(&mut fx, "new-tab-new-page")?;
    fx.wait("the editable new Page", |fx| {
        shown(fx) == Some((String::new(), Vec::new(), true))
    })?;
    ensure!(
        tab_names(&fx) == ["Launch plan", "Page"],
        "{:?}",
        tab_names(&fx)
    );

    fx.advance(Duration::ZERO)?;
    fx.type_text("Ideas")?;
    ensure!(
        shown(&fx) == Some(("Ideas".into(), Vec::new(), true)),
        "{:?}",
        shown(&fx)
    );
    ensure!(
        tab_names(&fx) == ["Launch plan", "Ideas"],
        "{:?}",
        tab_names(&fx)
    );
    ensure!(listed(&fx) == ["Ideas", "Launch plan"], "{:?}", listed(&fx));
    Ok(())
}
