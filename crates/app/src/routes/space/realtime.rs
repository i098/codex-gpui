use ui::screens::space::SpacePage;
use ui::screens::space::document::{BlockEntry, Content, Edit};

use crate::*;
use anyhow::bail;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use std::collections::BTreeSet;
use yrs::updates::decoder::Decode as _;
use yrs::{
    Array as _, ArrayRef, GetString as _, Map as _, MapPrelim, MapRef, Out, Text as _, TextPrelim,
    TextRef, Transact as _, TransactionMut, Update,
};

#[derive(Debug, PartialEq)]
pub(crate) struct Block {
    pub id: String,
    pub kind: String,
    pub markdown: String,
}

pub(crate) struct Connection {
    pub room: bridge::Room,
    pub frames: async_channel::Receiver<String>,
    pub writable: bool,
}

pub(crate) fn connect(host: &dyn host::Host, page_id: &str) -> Result<Connection> {
    ensure!(
        (1..=200).contains(&page_id.len())
            && page_id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._~-".contains(&b)),
        "invalid Page ID for realtime routing"
    );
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

fn send_document_update(
    room: &bridge::Room,
    document: &mut Document,
    update: String,
) -> Result<()> {
    send_document_update_with(document, update, |frame| room.send(frame))
}

fn send_document_update_with(
    document: &mut Document,
    update: String,
    send: impl FnOnce(String) -> Result<()>,
) -> Result<()> {
    let client_update_id = uuid::Uuid::new_v4().to_string();
    send(
        json!({
            "type": "document_update",
            "client_update_id": client_update_id,
            "update": update,
        })
        .to_string(),
    )?;
    document.track_update(client_update_id);
    Ok(())
}

fn ready_content(document: &Document, edit: Option<async_channel::Sender<Edit>>) -> Content {
    Content::Ready {
        title: document.title(),
        blocks: document
            .blocks()
            .into_iter()
            .map(|b| BlockEntry {
                id: b.id,
                markdown: b.markdown,
            })
            .collect(),
        edit,
    }
}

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
        let (edit, edits) = async_channel::unbounded::<Edit>();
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
                    Local(Edit),
                    Tick,
                }
                let tick = cx.background_executor().timer(Duration::from_secs(1));
                let next = futures_lite::future::or(
                    futures_lite::future::or(async { Next::Frame(frames.recv().await) }, async {
                        edits.recv().await.map_or(Next::Tick, Next::Local)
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
                    Next::Local(local) if writable && document.sequence.is_some() => {
                        let (update, refresh) = match local {
                            Edit::Title(title) => (Some(document.set_title(&title)), false),
                            Edit::Block { id, markdown } => {
                                (document.set_block(&id, &markdown), false)
                            }
                            Edit::InsertBlock { after, markdown } => {
                                let (_, update) =
                                    document.insert_block(after.as_deref(), &markdown);
                                (Some(update), true)
                            }
                            Edit::RemoveBlock { id } => (document.remove_block(&id), true),
                            Edit::MoveBlock { id, up } => (document.move_block(&id, up), true),
                            Edit::InsertTemplate { blocks } => {
                                (Some(document.insert_blocks(&blocks)), true)
                            }
                        };
                        match update {
                            Some(update) => {
                                send_document_update(&room, &mut document, update).map(|()| refresh)
                            }
                            None => Ok(false),
                        }
                    }
                    Next::Local(_) => Ok(false),
                };
                match received {
                    Ok(false) => {}
                    Ok(true) => show(ready_content(&document, writable.then(|| edit.clone())), cx),
                    Err(error) => break error,
                }
            };
            if error.to_string() != "resync_required" {
                eprintln!("codex-gpui: page room ended: {error:#}");
                return show(Content::Failed, cx);
            }
            cx.background_executor().timer(Duration::from_secs(1)).await;
        }
    })
    .detach();
}

pub(crate) struct Document {
    doc: yrs::Doc,
    title: TextRef,
    order: ArrayRef,
    blocks: MapRef,
    sequence: Option<u64>,
    pending_updates: HashSet<String>,
    acked_sequences: BTreeSet<u64>,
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
            pending_updates: HashSet::new(),
            acked_sequences: BTreeSet::new(),
        }
    }
}

fn replace_diff(text: &TextRef, txn: &mut TransactionMut, value: &str) {
    let old = text.get_string(txn);
    let same = |a: &mut dyn Iterator<Item = char>, b: &mut dyn Iterator<Item = char>| {
        a.zip(b)
            .take_while(|(a, b)| a == b)
            .map(|(c, _)| c.len_utf8())
            .sum::<usize>()
    };
    let prefix = same(&mut old.chars(), &mut value.chars());
    let suffix = same(
        &mut old[prefix..].chars().rev(),
        &mut value[prefix..].chars().rev(),
    );
    let removed = old.len() - prefix - suffix;
    if removed > 0 {
        text.remove_range(txn, prefix as u32, removed as u32);
    }
    let inserted = &value[prefix..value.len() - suffix];
    if !inserted.is_empty() {
        text.insert(txn, prefix as u32, inserted);
    }
}

impl Document {
    fn track_update(&mut self, client_update_id: String) {
        self.pending_updates.insert(client_update_id);
    }

    fn advance_acked(&mut self) {
        while let Some(next) = self.sequence.and_then(|seq| seq.checked_add(1)) {
            if !self.acked_sequences.remove(&next) {
                break;
            }
            self.sequence = Some(next);
        }
    }

    pub(crate) fn receive(&mut self, frame: &str) -> Result<bool> {
        let frame: Value = serde_json::from_str(frame)?;
        match frame["type"].as_str() {
            Some("sync_step_2") => {
                let kind = &frame["document_type"];
                ensure!(
                    kind.is_null() || kind == "page",
                    "expected_page, got {kind}"
                );
                self.apply(&frame)?;
                self.sequence = Some(sequence(&frame["committed_sequence"])?);
                self.pending_updates.clear();
                self.acked_sequences.clear();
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
                ensure!(current.checked_add(1) == Some(next), "resync_required");
                self.apply(&frame)?;
                self.sequence = Some(next);
                self.advance_acked();
                Ok(true)
            }
            Some("ack") => {
                let Some(current) = self.sequence else {
                    return Ok(false);
                };
                let Some(id) = frame["client_update_id"].as_str() else {
                    return Ok(false);
                };
                if !self.pending_updates.remove(id) {
                    return Ok(false);
                }
                let next = sequence(&frame["sequence"])?;
                if next > current {
                    if current.checked_add(1) == Some(next) {
                        self.sequence = Some(next);
                        self.advance_acked();
                    } else {
                        self.acked_sequences.insert(next);
                    }
                }
                Ok(false)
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

    pub(crate) fn set_title(&mut self, title: &str) -> String {
        let mut txn = self.doc.transact_mut();
        replace_diff(&self.title, &mut txn, title);
        BASE64.encode(txn.encode_update_v1())
    }

    pub(crate) fn set_block(&mut self, id: &str, markdown: &str) -> Option<String> {
        let mut txn = self.doc.transact_mut();
        let Out::YMap(block) = self.blocks.get(&txn, id)? else {
            return None;
        };
        match block.get(&txn, "markdown") {
            Some(Out::YText(text)) => replace_diff(&text, &mut txn, markdown),
            _ => {
                block.insert(&mut txn, "markdown", TextPrelim::new(markdown));
            }
        }
        Some(BASE64.encode(txn.encode_update_v1()))
    }

    pub(crate) fn insert_block(&mut self, after: Option<&str>, markdown: &str) -> (String, String) {
        let mut txn = self.doc.transact_mut();
        let id = uuid::Uuid::new_v4().to_string();
        let index = after
            .and_then(|target| {
                self.order
                    .iter(&txn)
                    .position(|value| value.to_string(&txn) == target)
                    .map(|pos| pos as u32 + 1)
            })
            .unwrap_or_else(|| self.order.len(&txn));
        self.order.insert(&mut txn, index, id.as_str());
        let block = self
            .blocks
            .insert(&mut txn, id.as_str(), MapPrelim::default());
        block.insert(&mut txn, "kind", "markdown");
        block.insert(&mut txn, "markdown", TextPrelim::new(markdown));
        (id, BASE64.encode(txn.encode_update_v1()))
    }

    pub(crate) fn insert_blocks(&mut self, blocks: &[String]) -> String {
        let mut txn = self.doc.transact_mut();
        for markdown in blocks {
            let id = uuid::Uuid::new_v4().to_string();
            let index = self.order.len(&txn);
            self.order.insert(&mut txn, index, id.as_str());
            let block = self
                .blocks
                .insert(&mut txn, id.as_str(), MapPrelim::default());
            block.insert(&mut txn, "kind", "markdown");
            block.insert(&mut txn, "markdown", TextPrelim::new(markdown.as_str()));
        }
        BASE64.encode(txn.encode_update_v1())
    }

    pub(crate) fn remove_block(&mut self, id: &str) -> Option<String> {
        let mut txn = self.doc.transact_mut();
        let index = self
            .order
            .iter(&txn)
            .position(|value| value.to_string(&txn) == id)?;
        self.order.remove(&mut txn, index as u32);
        self.blocks.remove(&mut txn, id);
        Some(BASE64.encode(txn.encode_update_v1()))
    }

    pub(crate) fn move_block(&mut self, id: &str, up: bool) -> Option<String> {
        let mut txn = self.doc.transact_mut();
        let len = self.order.len(&txn) as usize;
        let index = self
            .order
            .iter(&txn)
            .position(|value| value.to_string(&txn) == id)?;
        let target = if up {
            index.checked_sub(1)?
        } else {
            (index + 1 < len).then_some(index + 1)?
        };
        self.order.remove(&mut txn, index as u32);
        self.order.insert(&mut txn, target as u32, id);
        Some(BASE64.encode(txn.encode_update_v1()))
    }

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
    use yrs::{Doc, ReadTxn as _, StateVector, WriteTxn as _};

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
        assert!(!page.receive(&frame(4))?);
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
        assert!(page.receive(&frame(7)).is_err());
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
    fn block_insert_edit_move_and_remove_keep_order_consistent() -> Result<()> {
        let mut page = Document::default();
        let (first_id, _) = page.insert_block(None, "First");
        let (second_id, _) = page.insert_block(Some(&first_id), "Second");
        assert_eq!(
            page.blocks()
                .iter()
                .map(|b| b.markdown.as_str())
                .collect::<Vec<_>>(),
            vec!["First", "Second"]
        );

        assert!(page.set_block(&second_id, "Second updated").is_some());
        assert!(page.set_block("missing", "Ignored").is_none());
        assert!(page.move_block(&second_id, true).is_some());
        assert_eq!(
            page.blocks()
                .iter()
                .map(|b| b.markdown.as_str())
                .collect::<Vec<_>>(),
            vec!["Second updated", "First"]
        );
        assert!(page.move_block(&second_id, true).is_none());

        assert!(page.remove_block(&first_id).is_some());
        assert_eq!(
            page.blocks()
                .iter()
                .map(|b| b.id.as_str())
                .collect::<Vec<_>>(),
            vec![second_id.as_str()]
        );

        page.insert_blocks(&["## Template".to_owned(), "- Item".to_owned()]);
        assert_eq!(
            page.blocks()
                .iter()
                .map(|b| b.markdown.as_str())
                .collect::<Vec<_>>(),
            vec!["Second updated", "## Template", "- Item"]
        );
        Ok(())
    }

    #[test]
    fn concurrent_block_edits_merge_on_server_update() -> Result<()> {
        let server = Server(Doc::new());
        let first = server.update(|txn| Server::add_block(txn, "b1", "Notes"));
        let mut page = Document::default();
        page.receive(
            &json!({"type": "sync_step_2", "committed_sequence": 0, "update": first}).to_string(),
        )?;
        server.update(|txn| {
            if let Some(Out::YMap(block)) = txn.get_or_insert_map("blocksById").get(txn, "b1")
                && let Some(Out::YText(text)) = block.get(txn, "markdown")
            {
                text.insert(txn, 5, " B");
            }
        });
        let encoded = page.set_block("b1", "Notes A").unwrap();
        let update = BASE64.decode(encoded)?;
        server
            .0
            .transact_mut()
            .apply_update(Update::decode_v1(&update)?)?;
        let blocks = server.0.get_or_insert_map("blocksById");
        let txn = server.0.transact();
        let Out::YMap(block) = blocks.get(&txn, "b1").unwrap() else {
            panic!("missing block");
        };
        let Out::YText(text) = block.get(&txn, "markdown").unwrap() else {
            panic!("missing markdown");
        };
        let merged = text.get_string(&txn);
        assert!(
            matches!(merged.as_str(), "Notes A B" | "Notes B A"),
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
    fn ack_matches_pending_update_and_ignores_duplicate_stale_and_unknown_receipts() -> Result<()> {
        let server = Server(Doc::new());
        let first = server.update(|txn| {
            txn.get_or_insert_text("title").insert(txn, 0, "Plan");
            Server::add_block(txn, "b1", "## Goals");
        });
        let mut page = Document::default();
        page.track_update("pre".into());
        assert!(!page.receive(
            &json!({"type": "ack", "client_update_id": "pre", "sequence": 1}).to_string()
        )?);
        assert_eq!(page.sequence, None);
        assert!(page.pending_updates.contains("pre"));

        assert!(page.receive(
            &json!({"type": "sync_step_2", "committed_sequence": 4, "update": first}).to_string()
        )?);
        assert!(page.pending_updates.is_empty());

        for id in ["u1", "u2", "u3", "u4", "u5"] {
            page.track_update(id.into());
        }
        let expected_blocks = vec![Block {
            id: "b1".into(),
            kind: "markdown".into(),
            markdown: "## Goals".into(),
        }];
        let ack = |id: &str, sequence: Value| {
            json!({"type": "ack", "client_update_id": id, "sequence": sequence}).to_string()
        };

        assert!(!page.receive(&ack("unknown", json!(5)))?);
        assert!(!page.receive(&json!({"type": "ack", "sequence": 5}).to_string())?);
        assert!(!page.receive(&ack("unknown", json!("bad")))?);
        assert_eq!(page.sequence, Some(4));
        assert_eq!(page.pending_updates.len(), 5);

        assert!(!page.receive(&ack("u1", json!(5)))?);
        assert_eq!(page.sequence, Some(5));
        assert!(!page.pending_updates.contains("u1"));
        assert!(!page.receive(&ack("u1", json!(5)))?);
        assert!(!page.receive(&ack("u1", json!(9)))?);
        assert_eq!(page.sequence, Some(5));
        assert!(page.acked_sequences.is_empty());

        assert!(!page.receive(&ack("u2", json!(4)))?);
        assert!(!page.receive(&ack("u3", json!(5)))?);
        assert_eq!(page.sequence, Some(5));
        assert!(!page.pending_updates.contains("u2"));
        assert!(!page.pending_updates.contains("u3"));
        assert_eq!(page.title(), "Plan");
        assert_eq!(page.blocks(), expected_blocks);

        assert!(!page.receive(&ack("u5", json!(7)))?);
        assert_eq!(page.sequence, Some(5));
        assert!(page.acked_sequences.contains(&7));

        let second = server.update(|txn| Server::add_block(txn, "b2", "- ship"));
        assert!(page.receive(
            &json!({"type": "committed_update", "sequence": 6, "update": second}).to_string()
        )?);
        assert_eq!(page.sequence, Some(7));
        assert!(page.acked_sequences.is_empty());
        assert!(!page.receive(
            &json!({"type": "committed_update", "sequence": 7, "update": second}).to_string()
        )?);
        assert_eq!(page.blocks().len(), 2);

        let err = page.receive(&ack("u4", json!("bad"))).unwrap_err();
        assert!(err.to_string().contains("invalid_page_schema"), "{err:#}");

        let empty = BASE64.encode(
            Doc::new()
                .transact()
                .encode_state_as_update_v1(&StateVector::default()),
        );
        page.receive(
            &json!({"type": "sync_step_2", "committed_sequence": u64::MAX - 1, "update": empty})
                .to_string(),
        )?;
        page.track_update("max".into());
        assert!(!page.receive(&ack("max", json!(u64::MAX)))?);
        assert_eq!(page.sequence, Some(u64::MAX));
        Ok(())
    }

    #[test]
    fn send_document_update_tracks_only_sent_ids() -> Result<()> {
        let mut page = Document::default();
        let mut sent = Vec::new();
        assert!(send_document_update_with(&mut page, "AQ==".into(), |_| bail!("closed")).is_err());
        assert!(page.pending_updates.is_empty());

        send_document_update_with(&mut page, "AQ==".into(), |frame| {
            sent.push(frame);
            Ok(())
        })?;
        assert_eq!(sent.len(), 1);
        let payload: Value = serde_json::from_str(&sent[0])?;
        assert_eq!(payload["type"], "document_update");
        assert_eq!(payload["update"], "AQ==");
        let id = payload["client_update_id"].as_str().unwrap();
        uuid::Uuid::parse_str(id)?;
        assert_eq!(page.pending_updates, HashSet::from([id.to_owned()]));
        Ok(())
    }

    #[test]
    fn ack_receipts_preserve_sequence_invariants_across_event_orders() -> Result<()> {
        let empty = BASE64.encode(
            Doc::new()
                .transact()
                .encode_state_as_update_v1(&StateVector::default()),
        );
        let mut seed = 0x1722_0001_u64;
        let mut next_u64 = || {
            seed ^= seed >> 12;
            seed ^= seed << 25;
            seed ^= seed >> 27;
            seed.wrapping_mul(0x2545_f491_4f6c_dd1d)
        };
        let expected_sequence = |base: Option<u64>, confirmed: &BTreeSet<u64>| {
            let mut seq = base?;
            while let Some(next) = seq.checked_add(1) {
                if !confirmed.contains(&next) {
                    break;
                }
                seq = next;
            }
            Some(seq)
        };
        for case in 0..1000 {
            let mut page = Document::default();
            let mut base_seq = None;
            let mut confirmed = BTreeSet::new();
            let mut pending = HashSet::new();
            let mut pending_list = Vec::new();
            let mut acked_ids = Vec::new();
            let mut next_id = 0_u64;
            for step in 0..24 {
                let previous = page.sequence;
                let choice = next_u64() % 10;
                match choice {
                    0 if step == 0 || next_u64() % 6 == 0 => {
                        let seq = next_u64() % 10;
                        let frame = json!({
                            "type": "sync_step_2",
                            "committed_sequence": seq,
                            "update": empty,
                        });
                        assert!(page.receive(&frame.to_string())?);
                        base_seq = Some(seq);
                        confirmed.clear();
                        pending.clear();
                        pending_list.clear();
                    }
                    1 | 2 => {
                        let id = format!("u-{case}-{next_id}");
                        next_id += 1;
                        page.track_update(id.clone());
                        pending.insert(id.clone());
                        pending_list.push(id);
                    }
                    3..=5 if !pending_list.is_empty() => {
                        let ix = (next_u64() as usize) % pending_list.len();
                        let id = pending_list[ix].clone();
                        let anchor = expected_sequence(base_seq, &confirmed).unwrap_or(0);
                        let offset = next_u64() % 5;
                        let seq = match offset {
                            0 => anchor.saturating_sub(1),
                            1 => anchor,
                            2 => anchor.saturating_add(1),
                            3 => anchor.saturating_add(2),
                            _ => anchor.saturating_add(3),
                        };
                        let frame = json!({"type": "ack", "client_update_id": id, "sequence": seq});
                        let redraw = page.receive(&frame.to_string())?;
                        assert!(!redraw);
                        if base_seq.is_some() {
                            pending.remove(&id);
                            pending_list.swap_remove(ix);
                            acked_ids.push(id);
                            confirmed.insert(seq);
                        }
                    }
                    6 if !acked_ids.is_empty() => {
                        let id = &acked_ids[(next_u64() as usize) % acked_ids.len()];
                        let seq = expected_sequence(base_seq, &confirmed)
                            .unwrap_or(0)
                            .saturating_add(next_u64() % 4);
                        let frame = json!({"type": "ack", "client_update_id": id, "sequence": seq});
                        assert!(!page.receive(&frame.to_string())?);
                    }
                    7 => {
                        let frame = if next_u64() % 2 == 0 {
                            json!({"type": "ack", "sequence": 999})
                        } else {
                            json!({"type": "ack", "client_update_id": "unknown", "sequence": 999})
                        };
                        assert!(!page.receive(&frame.to_string())?);
                    }
                    _ => {
                        let anchor = expected_sequence(base_seq, &confirmed).unwrap_or(0);
                        let seq = match next_u64() % 4 {
                            0 => anchor.saturating_sub(1),
                            1 => anchor,
                            2 => anchor.saturating_add(1),
                            _ => anchor.saturating_add(2),
                        };
                        let frame = json!({
                            "type": "committed_update",
                            "sequence": seq,
                            "update": empty,
                        });
                        let res = page.receive(&frame.to_string());
                        if let Some(current) = expected_sequence(base_seq, &confirmed) {
                            if seq <= current {
                                assert!(!res?);
                            } else if current.checked_add(1) == Some(seq) {
                                assert!(res?);
                                confirmed.insert(seq);
                            } else {
                                assert!(res.is_err());
                            }
                        } else {
                            assert!(!res?);
                        }
                    }
                }
                let expected = expected_sequence(base_seq, &confirmed);
                assert_eq!(page.sequence, expected, "case {case} step {step}");
                if choice != 0 {
                    assert!(page.sequence >= previous, "case {case} step {step}");
                }
                assert_eq!(page.pending_updates, pending, "case {case} step {step}");
                assert!(
                    page.acked_sequences
                        .iter()
                        .all(|&s| Some(s) > page.sequence),
                    "case {case} step {step}"
                );
            }
        }
        Ok(())
    }

    #[test]
    fn connect_asks_for_write_then_read_with_the_original_headers() {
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
