//! A Page's live document, as the original's Pages editor syncs it (`state-4ac93ccd06d2.js`):
//! `POST /pages/{id}/realtime-token`, then a WebSocket room that carries Yjs v1 updates.

use ui::screens::space::SpacePage;
use ui::screens::space::document::Content;

use crate::*;
use anyhow::bail;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use yrs::updates::decoder::Decode as _;
use yrs::{
    Array as _, ArrayRef, GetString as _, Map as _, MapRef, Out, Text as _, TextRef, Transact as _,
    Update,
};

/// One top-level block: the original stores each as Markdown under its `kind`.
#[derive(Debug, PartialEq)]
pub(crate) struct Block {
    pub id: String,
    pub kind: String,
    pub markdown: String,
}

/// An open room: dropping it closes the socket.
pub(crate) struct Connection {
    pub room: bridge::Room,
    pub frames: async_channel::Receiver<String>,
    /// The token's `granted_scope` is `write`.
    pub writable: bool,
}

/// Asks for a `write` token, else a `read` one, opens the room and sends `sync_step_1`.
/// Blocks: call off the UI thread.
pub(crate) fn connect(host: &dyn host::Host, page_id: &str) -> Result<Connection> {
    // The original's `Bt`: the room is routed by the Page ID through the subprotocol.
    ensure!(
        (1..=200).contains(&page_id.len())
            && page_id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._~-".contains(&b)),
        "invalid Page ID for realtime routing"
    );
    // Only a refused write (403) falls back to read; other errors reach `open`'s retry.
    let grant = token(host, page_id, "write").or_else(|error| {
        if format!("{error:#}").contains("status 403") {
            token(host, page_id, "read")
        } else {
            Err(error)
        }
    })?;
    let mut url = url::Url::parse(
        grant["endpoint"]
            .as_str()
            .context("realtime token has no endpoint")?,
    )?;
    let token = grant["token"]
        .as_str()
        .filter(|token| !token.is_empty())
        .context("realtime token is empty")?;
    url.query_pairs_mut().append_pair("token", token);
    if let Some(grant) = grant["authorization_grant"]
        .as_str()
        .filter(|grant| !grant.is_empty())
    {
        url.query_pairs_mut()
            .append_pair("authorization_grant", grant);
    }
    let (room, frames) =
        bridge::Room::connect(url.as_str(), &format!("pages-realtime-room.{page_id}"))?;
    room.send(json!({"type": "sync_step_1", "state_vector": "AA=="}).to_string())?;
    Ok(Connection {
        room,
        frames,
        writable: grant["granted_scope"] == "write",
    })
}

/// `POST /pages/{id}/realtime-token` with the original's body and edge headers.
fn token(host: &dyn host::Host, page_id: &str, scope: &str) -> Result<Value> {
    let mut request = super::request(
        "POST",
        &format!("/pages/{page_id}/realtime-token"),
        Some(json!({"requested_scope": scope, "allow_read_fallback": false})),
    );
    let host::Request::Http(http) = &mut request else {
        unreachable!("space requests are HTTP");
    };
    http["headers"]["X-Pages-Realtime-Edge-Capable"] = "1".into();
    http["headers"]["X-OpenAI-Pages-Realtime-Host"] = "ws".into();
    host::json_body(&host.fetch(&request)?)
}

/// Shows Page `id` in the Space screen from its room, live while it stays the open Page.
/// A `resync_required` reconnects, as the original's room does; any other failure shows the
/// `connectionFailed` heading.
pub(super) fn open(root: &Root, page: Entity<SpacePage>, id: String, cx: &mut Context<Root>) {
    let host = root.host.clone();
    let page = page.downgrade();
    cx.spawn(async move |_, cx| {
        let is_open = |cx: &mut gpui::AsyncApp| {
            page.read_with(cx, |page, _| {
                page.document.as_ref().is_some_and(|d| d.id == id)
            })
            .unwrap_or(false)
        };
        let show = |content, cx: &mut gpui::AsyncApp| {
            page.update(cx, |page, cx| page.set_document(&id, content, cx))
                .ok();
        };
        // Held here so the channel never closes while the room runs.
        let (edit, edits) = async_channel::unbounded::<String>();
        loop {
            let (host, page_id) = (host.clone(), id.clone());
            let connection = cx
                .background_spawn(async move { connect(&*host, &page_id) })
                .await;
            let Connection {
                room,
                frames,
                writable,
            } = match connection {
                Ok(connection) => connection,
                Err(error) => {
                    eprintln!("codex-gpui: cannot open page: {error:#}");
                    return show(Content::Failed, cx);
                }
            };
            let mut document = Document::default();
            let error = loop {
                enum Next {
                    Frame(Result<String, async_channel::RecvError>),
                    Title(String),
                    Tick,
                }
                let tick = cx.background_executor().timer(Duration::from_secs(1));
                let next = futures_lite::future::or(
                    futures_lite::future::or(async { Next::Frame(frames.recv().await) }, async {
                        edits.recv().await.map_or(Next::Tick, Next::Title)
                    }),
                    async {
                        tick.await;
                        Next::Tick
                    },
                )
                .await;
                if !is_open(cx) {
                    return;
                }
                let received = match next {
                    Next::Tick => Ok(false),
                    Next::Frame(frame) => frame
                        .map_err(anyhow::Error::from)
                        .and_then(|frame| document.receive(&frame)),
                    // The original sends each local change as a `document_update`.
                    Next::Title(title) if writable && document.sequence.is_some() => room
                        .send(
                            json!({
                                "type": "document_update",
                                "client_update_id": uuid::Uuid::new_v4().to_string(),
                                "update": document.set_title(&title),
                            })
                            .to_string(),
                        )
                        .map(|()| false),
                    Next::Title(_) => Ok(false),
                };
                match received {
                    Ok(false) => {}
                    Ok(true) => show(
                        Content::Ready {
                            title: document.title(),
                            blocks: document.blocks().into_iter().map(|b| b.markdown).collect(),
                            edit: writable.then(|| edit.clone()),
                        },
                        cx,
                    ),
                    Err(error) => break error,
                }
            };
            if error.to_string() != "resync_required" {
                eprintln!("codex-gpui: page room ended: {error:#}");
                return show(Content::Failed, cx);
            }
            // shortcut: fixed 1 s pause, no backoff; add one if a room repeats resync_required.
            cx.background_executor().timer(Duration::from_secs(1)).await;
        }
    })
    .detach();
}

/// The Page's Yjs document: `title`, `topLevelBlockIds` and `blocksById`.
pub(crate) struct Document {
    doc: yrs::Doc,
    title: TextRef,
    order: ArrayRef,
    blocks: MapRef,
    /// `committed_sequence` of the last applied server update; `None` until `sync_step_2`.
    sequence: Option<u64>,
}

impl Default for Document {
    fn default() -> Self {
        let doc = yrs::Doc::new();
        Self {
            title: doc.get_or_insert_text("title"),
            order: doc.get_or_insert_array("topLevelBlockIds"),
            blocks: doc.get_or_insert_map("blocksById"),
            doc,
            sequence: None,
        }
    }
}

impl Document {
    /// Applies one server frame; returns whether the content changed.
    /// An `Err` means the room must be dropped: an `error` frame, a sequence gap or a bad update.
    pub(crate) fn receive(&mut self, frame: &str) -> Result<bool> {
        let frame: Value = serde_json::from_str(frame)?;
        match frame["type"].as_str() {
            Some("sync_step_2") => {
                // The live room (2026-12-05) omits `document_type` for Pages; only a different
                // type is rejected, as the original's bootstrap check does.
                let kind = &frame["document_type"];
                ensure!(
                    kind.is_null() || kind == "page",
                    "expected_page, got {kind}"
                );
                self.apply(&frame)?;
                self.sequence = Some(sequence(&frame["committed_sequence"])?);
                Ok(true)
            }
            Some("committed_update") => {
                let Some(current) = self.sequence else {
                    return Ok(false);
                };
                let next = sequence(&frame["sequence"])?;
                if next <= current {
                    return Ok(false);
                }
                ensure!(next == current + 1, "resync_required");
                self.apply(&frame)?;
                self.sequence = Some(next);
                Ok(true)
            }
            Some("resync_required") => bail!("resync_required"),
            Some("error") => bail!("{}", frame["code"].as_str().unwrap_or("error")),
            _ => Ok(false),
        }
    }

    fn apply(&mut self, frame: &Value) -> Result<()> {
        let update = BASE64.decode(frame["update"].as_str().context("frame has no update")?)?;
        self.doc
            .transact_mut()
            .apply_update(Update::decode_v1(&update)?)?;
        Ok(())
    }

    pub(crate) fn title(&self) -> String {
        self.title.get_string(&self.doc.transact())
    }

    /// Replaces the title and returns the change as a base64 Yjs v1 update for the room.
    /// Only the differing middle is replaced, so a collaborator's concurrent edit merges.
    pub(crate) fn set_title(&mut self, title: &str) -> String {
        let mut txn = self.doc.transact_mut();
        let old = self.title.get_string(&txn);
        let same = |a: &mut dyn Iterator<Item = char>, b: &mut dyn Iterator<Item = char>| {
            a.zip(b)
                .take_while(|(a, b)| a == b)
                .map(|(c, _)| c.len_utf8())
                .sum::<usize>()
        };
        let prefix = same(&mut old.chars(), &mut title.chars());
        let suffix = same(
            &mut old[prefix..].chars().rev(),
            &mut title[prefix..].chars().rev(),
        );
        let removed = old.len() - prefix - suffix;
        if removed > 0 {
            self.title
                .remove_range(&mut txn, prefix as u32, removed as u32);
        }
        let inserted = &title[prefix..title.len() - suffix];
        if !inserted.is_empty() {
            self.title.insert(&mut txn, prefix as u32, inserted);
        }
        BASE64.encode(txn.encode_update_v1())
    }

    /// The blocks in `topLevelBlockIds` order; ids with no block map are skipped.
    pub(crate) fn blocks(&self) -> Vec<Block> {
        let txn = self.doc.transact();
        self.order
            .iter(&txn)
            .filter_map(|id| {
                let id = id.to_string(&txn);
                let Some(Out::YMap(block)) = self.blocks.get(&txn, &id) else {
                    return None;
                };
                let text = |key| match block.get(&txn, key) {
                    Some(Out::YText(text)) => text.get_string(&txn),
                    Some(Out::Any(value)) => value.to_string(),
                    _ => String::new(),
                };
                Some(Block {
                    kind: text("kind"),
                    markdown: text("markdown"),
                    id,
                })
            })
            .collect()
    }
}

fn sequence(value: &Value) -> Result<u64> {
    value.as_u64().context("invalid_page_schema: sequence")
}

#[cfg(test)]
mod tests {
    use super::*;
    use yrs::{Doc, MapPrelim, ReadTxn as _, StateVector, TextPrelim, WriteTxn as _};

    /// A server-side copy of a Page, built the way the original's `Ugr` adds a block.
    struct Server(Doc);

    impl Server {
        fn update(&self, change: impl FnOnce(&mut yrs::TransactionMut)) -> String {
            let before = self.0.transact().state_vector();
            change(&mut self.0.transact_mut());
            BASE64.encode(self.0.transact().encode_diff_v1(&before))
        }

        fn add_block(txn: &mut yrs::TransactionMut, id: &str, markdown: &str) {
            let order = txn.get_or_insert_array("topLevelBlockIds");
            let len = order.len(txn);
            order.insert(txn, len, id);
            let block = txn
                .get_or_insert_map("blocksById")
                .insert(txn, id, MapPrelim::default());
            block.insert(txn, "kind", "markdown");
            block.insert(txn, "markdown", TextPrelim::new(markdown));
        }
    }

    #[test]
    fn syncs_then_applies_committed_updates_in_sequence() -> Result<()> {
        let server = Server(Doc::new());
        let first = server.update(|txn| {
            txn.get_or_insert_text("title").insert(txn, 0, "Plan");
            Server::add_block(txn, "b1", "## Goals");
        });
        let mut page = Document::default();
        assert!(!page.receive(
            &json!({"type": "committed_update", "sequence": 1, "update": first}).to_string()
        )?);
        assert!(page.receive(
            &json!({"type": "sync_step_2", "committed_sequence": 4, "update": first}).to_string()
        )?);
        let second = server.update(|txn| Server::add_block(txn, "b2", "- [ ] ship"));
        let frame = |sequence: u64| {
            json!({"type": "committed_update", "sequence": sequence, "update": second}).to_string()
        };
        assert!(!page.receive(&frame(4))?, "an old sequence is ignored");
        assert!(page.receive(&frame(5))?);
        assert_eq!(page.title(), "Plan");
        assert_eq!(
            page.blocks(),
            [("b1", "## Goals"), ("b2", "- [ ] ship")].map(|(id, markdown)| Block {
                id: id.into(),
                kind: "markdown".into(),
                markdown: markdown.into(),
            })
        );
        assert!(page.receive(&frame(7)).is_err(), "a gap needs a resync");
        Ok(())
    }

    #[test]
    fn concurrent_title_edits_merge_without_duplicating_the_title() -> Result<()> {
        let server = Server(Doc::new());
        let first = server.update(|txn| {
            txn.get_or_insert_text("title").insert(txn, 0, "Plan");
        });
        let mut page = Document::default();
        page.receive(
            &json!({"type": "sync_step_2", "committed_sequence": 0, "update": first}).to_string(),
        )?;
        // A collaborator types " B" before the app's " A" reaches the room.
        server.update(|txn| txn.get_or_insert_text("title").insert(txn, 4, " B"));
        let update = BASE64.decode(page.set_title("Plan A"))?;
        assert_eq!(page.title(), "Plan A");
        server
            .0
            .transact_mut()
            .apply_update(Update::decode_v1(&update)?)?;
        let title = server.0.get_or_insert_text("title");
        let merged = title.get_string(&server.0.transact());
        assert!(
            matches!(merged.as_str(), "Plan A B" | "Plan B A"),
            "{merged}"
        );
        Ok(())
    }

    #[test]
    fn rejects_another_document_type_and_error_frames() {
        let mut page = Document::default();
        let sync = json!({"type": "sync_step_2", "document_type": "granola_workbook",
            "committed_sequence": 0, "update": BASE64.encode(Doc::new().transact().encode_state_as_update_v1(&StateVector::default()))});
        assert!(page.receive(&sync.to_string()).is_err());
        let error = page
            .receive(r#"{"type":"error","code":"page_read_forbidden"}"#)
            .unwrap_err();
        assert_eq!(error.to_string(), "page_read_forbidden");
    }

    #[test]
    fn connect_asks_for_write_then_read_with_the_original_headers() {
        /// Refuses `write` with 403; records every request.
        struct Grant(std::sync::Mutex<Vec<Value>>);
        impl host::Host for Grant {
            fn fetch(&self, request: &host::Request) -> Result<Value> {
                let host::Request::Http(http) = request else {
                    panic!("unexpected local request");
                };
                self.0.lock().unwrap().push(http.clone());
                if http["body"].as_str().unwrap().contains("\"write\"") {
                    return Ok(json!({"status": 403, "body": "{}"}));
                }
                // A plain endpoint off loopback is refused before any network use.
                Ok(
                    json!({"status": 200, "body": r#"{"endpoint":"ws://example.com/ws","token":"t"}"#}),
                )
            }
        }
        let host = Grant(Default::default());
        assert!(connect(&host, "page/../x").is_err());
        assert!(host.0.lock().unwrap().is_empty());
        assert!(connect(&host, "page_1").is_err());
        let sent = host.0.lock().unwrap();
        let scopes: Vec<Value> = sent
            .iter()
            .map(|http| {
                assert_eq!(http["url"], "/pages/page_1/realtime-token");
                assert_eq!(http["headers"]["X-Pages-Realtime-Edge-Capable"], "1");
                assert_eq!(http["headers"]["X-OpenAI-Pages-Realtime-Host"], "ws");
                serde_json::from_str(http["body"].as_str().unwrap()).unwrap()
            })
            .collect();
        assert_eq!(
            scopes,
            ["write", "read"]
                .map(|scope| json!({"requested_scope": scope, "allow_read_fallback": false}))
        );
    }
}
