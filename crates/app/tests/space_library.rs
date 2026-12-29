//! Space ▸ `Files`: the Library lists, opens folders, toggles Favorites, moves files
//! through Trash, previews, organizes, searches, filters, multi-selects, and shares.

use crate::common;

use anyhow::{Context as _, Result, bail, ensure};
use app::host::{Host, Request};
use common::Fx;
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
use ui::confirmation::Outcome;
use ui::screens::space::{
    SpacePage,
    library::{Action, Category, Items, Node, Preview, Source, Tab},
};

#[derive(Clone)]
struct Folder {
    id: String,
    name: String,
    parent: Option<String>,
}

#[derive(Clone)]
struct File {
    id: String,
    name: String,
    parent: Option<String>,
    trashed: bool,
    favorite: Option<String>,
    category: &'static str,
    source: &'static str,
    size: u64,
}

#[derive(Clone)]
struct ShareRecord {
    item_id: String,
    email: String,
    role_id: String,
}

#[derive(Default)]
struct Backend {
    folders: Mutex<Vec<Folder>>,
    files: Mutex<Vec<File>>,
    shares: Mutex<Vec<ShareRecord>>,
    refuse_permanent_delete: Mutex<bool>,
    log: Mutex<Vec<String>>,
    bodies: Mutex<Vec<(String, Value)>>,
}

const FOLDER: &str = "dir-walks";

fn folder_json(folder: &Folder) -> Value {
    json!({
        "id": folder.id,
        "kind": "directory",
        "name": folder.name,
        "parent_directory_id": folder.parent,
    })
}

fn node(file: &File) -> Value {
    json!({
        "id": file.id,
        "kind": "file",
        "name": file.name,
        "file_id": format!("f-{}", file.id),
        "parent_directory_id": file.parent,
        "category": file.category,
        "source": file.source,
        "size": file.size,
    })
}

fn seed_backend() -> Arc<Backend> {
    let backend = Arc::new(Backend::default());
    *backend.folders.lock().unwrap() = vec![Folder {
        id: FOLDER.into(),
        name: "Walks".into(),
        parent: None,
    }];
    *backend.files.lock().unwrap() = vec![
        File {
            id: "notes".into(),
            name: "walking-notes.txt".into(),
            parent: None,
            trashed: false,
            favorite: None,
            category: "document",
            source: "uploaded",
            size: 1024,
        },
        File {
            id: "route".into(),
            name: "walking-route.svg".into(),
            parent: Some(FOLDER.into()),
            trashed: false,
            favorite: Some("fav-route".into()),
            category: "image",
            source: "generated",
            size: 2048,
        },
    ];
    backend
}

impl Host for Backend {
    fn fetch(&self, request: &Request) -> Result<Value> {
        let Request::Http(http) = request else {
            bail!("unexpected local request");
        };
        let method = http["method"].as_str().context("method")?;
        let url = http["url"].as_str().context("url")?;
        let body: Value = http["body"]
            .as_str()
            .map(serde_json::from_str)
            .transpose()?
            .unwrap_or(Value::Null);
        self.log.lock().unwrap().push(format!("{method} {url}"));
        if !body.is_null() {
            self.bodies
                .lock()
                .unwrap()
                .push((format!("{method} {url}"), body.clone()));
        }
        let (path, query) = url.split_once('?').unwrap_or((url, ""));
        let param = |key: &str| {
            url::form_urlencoded::parse(query.as_bytes())
                .find(|(k, _)| k == key)
                .map(|(_, v)| v.into_owned())
        };
        let mut folders = self.folders.lock().unwrap();
        let mut files = self.files.lock().unwrap();
        let mut shares = self.shares.lock().unwrap();
        let reply = match (method, path) {
            ("GET", "/spaces/v2") => json!({"items": [], "next_cursor": null}),
            ("GET", "/files/library/nodes") => {
                ensure!(param("entry_surface").as_deref() == Some("library"));
                let parent = param("parent_directory_id");
                let mut items: Vec<Value> = folders
                    .iter()
                    .filter(|d| d.parent == parent)
                    .map(folder_json)
                    .collect();
                if param("include_files").as_deref() == Some("true") {
                    items.extend(
                        files
                            .iter()
                            .filter(|f| !f.trashed && f.parent == parent)
                            .map(node),
                    );
                }
                json!({"items": items, "cursor": null})
            }
            ("POST", "/files/library/directories") => {
                let name = body["name"].as_str().context("folder name")?.to_owned();
                let parent = body["parent_directory_id"].as_str().map(str::to_owned);
                let id = format!("dir-{}", name.to_ascii_lowercase().replace(' ', "-"));
                let folder = Folder { id, name, parent };
                let out = folder_json(&folder);
                folders.push(folder);
                out
            }
            ("POST", "/files/library/favorites/status") => {
                let items: Vec<Value> = body["target_refs"]
                    .as_array()
                    .context("target_refs")?
                    .iter()
                    .map(|target| {
                        let id = target["library_file_id"].as_str().unwrap_or_default();
                        let favorite = files
                            .iter()
                            .find(|f| f.id == id)
                            .and_then(|f| f.favorite.clone());
                        json!({"target_ref": target, "availability": "available",
                            "favorite": favorite.map(|id| json!({"favorite_id": id}))})
                    })
                    .collect();
                json!({"items": items})
            }
            ("GET", "/files/library/favorites") => {
                let items: Vec<Value> = files
                    .iter()
                    .filter(|f| f.favorite.is_some() && !f.trashed)
                    .map(|f| {
                        json!({"favorite_id": f.favorite, "availability": "available",
                            "item": {"id": f.id, "file_name": f.name, "directory_id": f.parent}})
                    })
                    .collect();
                json!({"items": items, "cursor": null})
            }
            ("POST", "/files/library/favorites") => {
                let id = body["target_ref"]["library_file_id"]
                    .as_str()
                    .context("id")?;
                let file = files.iter_mut().find(|f| f.id == id).context("file")?;
                file.favorite = Some(format!("fav-{id}"));
                json!({"favorite_id": file.favorite})
            }
            ("POST", "/files/library") => {
                let items: Vec<Value> = if body["trashed_only"] == true {
                    files
                        .iter()
                        .filter(|f| f.trashed)
                        .map(|f| json!({"id": f.id, "file_name": f.name, "directory_id": f.parent}))
                        .collect()
                } else if body["ranking"] == "suggested" {
                    files
                        .iter()
                        .filter(|f| !f.trashed && f.category == "document")
                        .map(node)
                        .collect()
                } else if body["categories"]
                    .as_array()
                    .is_some_and(|c| c.iter().any(|v| v == "image"))
                {
                    files
                        .iter()
                        .filter(|f| !f.trashed && f.category == "image")
                        .map(node)
                        .collect()
                } else {
                    files.iter().filter(|f| !f.trashed).map(node).collect()
                };
                json!({"items": items, "cursor": null})
            }
            ("POST", "/global/search") => {
                let query = body["query"]
                    .as_str()
                    .unwrap_or_default()
                    .to_ascii_lowercase();
                let filters = &body["source_requests"][0]["filters"];
                let file_types: Vec<&str> = filters["file_types"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|v| v.as_str())
                    .collect();
                let source = filters["source"].as_str();
                let items: Vec<Value> = files
                    .iter()
                    .filter(|f| {
                        let cat_match = file_types.is_empty()
                            || file_types.iter().any(|t| {
                                *t == f.category
                                    || (*t == "images" && f.category == "image")
                                    || (*t == "documents" && f.category == "document")
                                    || (*t == "pdfs" && f.category == "pdf")
                                    || (*t == "spreadsheets" && f.category == "spreadsheet")
                                    || (*t == "presentations" && f.category == "presentation")
                            });
                        !f.trashed
                            && f.name.to_ascii_lowercase().contains(&query)
                            && cat_match
                            && (source.is_none() || source == Some(f.source))
                    })
                    .map(|f| json!({"node": node(f)}))
                    .collect();
                json!({"items": items, "cursor": null})
            }
            ("POST", "/files/library/files/delete-batch") => {
                let requested = body["files"].as_array().context("files")?;
                let mut results = Vec::new();
                for entry in requested {
                    let id = entry["library_file_id"].as_str().unwrap_or_default();
                    if let Some(file) = files.iter_mut().find(|f| f.id == id) {
                        file.trashed = true;
                        results.push(json!({"library_file_id": id, "success": true}));
                    } else {
                        results.push(json!({"library_file_id": id, "success": false}));
                    }
                }
                json!({"files": results})
            }
            ("DELETE", "/files/library/trash") => {
                let before = files.len();
                files.retain(|f| !f.trashed);
                json!({"deleted_count": before - files.len(), "failed_count": 0})
            }
            ("POST", "/sharing/recipients/resolve") => {
                let email = body["email"].as_str().unwrap_or_default();
                json!({"eligible": email.contains('@'), "email": email})
            }
            ("GET", "/sharing/invitations") => json!({"invitations": [], "next_cursor": null}),
            _ => {
                let id = path.trim_start_matches("/files/library/");
                if let ("DELETE", Some(favorite)) = (method, id.strip_prefix("favorites/")) {
                    let file = files
                        .iter_mut()
                        .find(|f| f.favorite.as_deref() == Some(favorite));
                    file.context("favorite")?.favorite = None;
                    json!({})
                } else if let Some(dir_id) = id.strip_prefix("directories/") {
                    if let ("PATCH", None) = (method, dir_id.find('/')) {
                        let folder = folders
                            .iter_mut()
                            .find(|d| d.id == dir_id)
                            .context("folder")?;
                        if let Some(name) = body["name"].as_str() {
                            folder.name = name.to_owned();
                        }
                        if body.get("parent_directory_id").is_some() {
                            folder.parent = body["parent_directory_id"].as_str().map(str::to_owned);
                        }
                        folder_json(folder)
                    } else if let ("DELETE", None) = (method, dir_id.find('/')) {
                        folders.retain(|d| d.id != dir_id);
                        json!({"success": true})
                    } else {
                        bail!("unexpected {method} {url}");
                    }
                } else if let Some(rest) = id.strip_prefix("files/") {
                    if let ("DELETE", None) = (method, rest.find('/')) {
                        let soft = param("soft_delete").as_deref() == Some("true");
                        if !soft && *self.refuse_permanent_delete.lock().unwrap() {
                            return Ok(json!({
                                "status": 403,
                                "body": json!({"detail": "Permanent delete refused"}).to_string()
                            }));
                        }
                        if soft {
                            files
                                .iter_mut()
                                .find(|f| f.id == rest)
                                .context("file")?
                                .trashed = true;
                        } else {
                            files.retain(|f| f.id != rest);
                        }
                        json!({"success": true})
                    } else if let ("GET", None) = (method, rest.find('/')) {
                        let file = files.iter().find(|f| f.id == rest).context("file")?;
                        node(file)
                    } else if let ("PATCH", None) = (method, rest.find('/')) {
                        let file = files.iter_mut().find(|f| f.id == rest).context("file")?;
                        if let Some(name) = body["file_name"].as_str() {
                            file.name = name.to_owned();
                        }
                        node(file)
                    } else if let Some(file_id) = rest.strip_suffix("/move") {
                        let file = files.iter_mut().find(|f| f.id == file_id).context("file")?;
                        file.parent = body["directory_id"].as_str().map(str::to_owned);
                        node(file)
                    } else if let Some(file_id) = rest.strip_suffix("/restore") {
                        files
                            .iter_mut()
                            .find(|f| f.id == file_id)
                            .context("file")?
                            .trashed = false;
                        json!({})
                    } else if let Some(file_id) = rest.strip_suffix("/shares") {
                        if method == "GET" {
                            let list: Vec<Value> = shares
                                .iter()
                                .filter(|s| s.item_id == file_id)
                                .map(|s| {
                                    json!({
                                        "recipient": {"recipient_type": "email", "email": s.email},
                                        "role_id": s.role_id,
                                    })
                                })
                                .collect();
                            json!({"owner": {"id": "owner-1"}, "shares": list})
                        } else if method == "POST" {
                            let email = body["recipient"]["email"]
                                .as_str()
                                .context("email")?
                                .to_owned();
                            let role_id = body["role_id"]
                                .as_str()
                                .unwrap_or("role-library-file-viewer")
                                .to_owned();
                            shares.push(ShareRecord {
                                item_id: file_id.to_owned(),
                                email,
                                role_id,
                            });
                            json!({"ok": true})
                        } else {
                            bail!("unexpected {method} {url}");
                        }
                    } else if rest.ends_with("/collaborators") {
                        json!({"collaborators": []})
                    } else if rest.ends_with("/content_url")
                        || rest.ends_with("/thumbnail_url")
                        || rest.ends_with("/download_url")
                    {
                        json!({})
                    } else {
                        bail!("unexpected {method} {url}");
                    }
                } else {
                    bail!("unexpected {method} {url}");
                }
            }
        };
        Ok(json!({"status": 200, "body": reply.to_string()}))
    }
}

fn names(fx: &Fx) -> Option<Vec<(String, bool)>> {
    fx.read(|root, cx| {
        let Items::Ready(nodes) = &root.space_page()?.read(cx).library.as_ref()?.items else {
            return None;
        };
        Some(
            nodes
                .iter()
                .map(|n| (n.name.clone(), n.favorite_id.is_some()))
                .collect(),
        )
    })
}

fn rows(list: &[(&str, bool)]) -> Option<Vec<(String, bool)>> {
    Some(list.iter().map(|(n, f)| (n.to_string(), *f)).collect())
}

fn node_named(fx: &Fx, name: &str) -> Node {
    fx.read(|root, cx| {
        let Some(Items::Ready(nodes)) = root
            .space_page()
            .and_then(|p| p.read(cx).library.as_ref().map(|l| l.items.clone()))
        else {
            panic!("no Library list");
        };
        nodes.into_iter().find(|n| n.name == name).expect(name)
    })
}

fn open_page(fx: &mut Fx, backend: Arc<Backend>) -> Result<gpui::Entity<SpacePage>> {
    fx.root
        .update(&mut fx.cx, |root, cx| root.set_host(backend, cx));
    fx.action(Box::new(ui::OpenSpace))?;
    fx.read(|root, _| root.space_page().cloned())
        .context("space page")
}

fn confirm_dialog(fx: &mut Fx, page: &gpui::Entity<SpacePage>) -> Result<()> {
    fx.cx.run_until_parked();
    let confirmation = fx
        .read(|_, cx| page.read(cx).confirmation().cloned())
        .context("confirmation dialog")?;
    fx.cx
        .update(|cx| confirmation.update(cx, |_, cx| cx.emit(Outcome::Confirm)));
    fx.cx.run_until_parked();
    Ok(())
}

#[test]
fn library_lists_favorites_and_trash() -> Result<()> {
    let mut fx = Fx::new()?;
    let backend = seed_backend();
    let page = open_page(&mut fx, backend.clone())?;
    fx.capture_evidence("CGX_LIBRARY_EVIDENCE", "before-space")?;
    let update = |fx: &mut Fx, f: &dyn Fn(&mut SpacePage, &mut gpui::Context<SpacePage>)| {
        fx.cx.update(|cx| page.update(cx, |p, cx| f(p, cx)));
    };

    update(&mut fx, &|p, cx| p.open_library(cx));
    fx.wait("the Library root", |fx| names(fx).is_some())?;
    ensure!(names(&fx) == rows(&[("Walks", false), ("walking-notes.txt", false)]));
    fx.capture_evidence("CGX_LIBRARY_EVIDENCE", "after-library-all")?;

    let walks = node_named(&fx, "Walks");
    update(&mut fx, &|p, cx| p.open_folder(&walks, cx));
    fx.wait("the folder", |fx| {
        names(fx) == rows(&[("walking-route.svg", true)])
    })?;
    update(&mut fx, &|p, cx| p.open_crumb(0, cx));
    fx.wait("the root again", |fx| {
        names(fx).is_some_and(|n| n.len() == 2)
    })?;

    update(&mut fx, &|p, cx| p.set_tab(Tab::Folders, cx));
    fx.wait("the Folders tab", |fx| {
        names(fx) == rows(&[("Walks", false)])
    })?;

    update(&mut fx, &|p, cx| p.set_tab(Tab::All, cx));
    fx.wait("All", |fx| names(fx).is_some_and(|n| n.len() == 2))?;
    let notes = node_named(&fx, "walking-notes.txt");
    update(&mut fx, &|_, cx| cx.emit(Action::Favorite(notes.clone())));
    fx.wait("the favorite mark", |fx| {
        names(fx) == rows(&[("Walks", false), ("walking-notes.txt", true)])
    })?;
    update(&mut fx, &|p, cx| p.set_tab(Tab::Favorites, cx));
    fx.wait("Favorites", |fx| {
        names(fx) == rows(&[("walking-notes.txt", true), ("walking-route.svg", true)])
    })?;
    fx.capture_evidence("CGX_LIBRARY_EVIDENCE", "after-library-favorites")?;

    let notes = node_named(&fx, "walking-notes.txt");
    update(&mut fx, &|_, cx| cx.emit(Action::Favorite(notes.clone())));
    fx.wait("one favorite", |fx| {
        names(fx) == rows(&[("walking-route.svg", true)])
    })?;

    update(&mut fx, &|p, cx| p.set_tab(Tab::All, cx));
    fx.wait("All", |fx| names(fx).is_some_and(|n| n.len() == 2))?;
    let notes = node_named(&fx, "walking-notes.txt");
    update(&mut fx, &|_, cx| cx.emit(Action::Delete(notes.clone())));
    fx.wait("the deleted file gone", |fx| {
        names(fx) == rows(&[("Walks", false)])
    })?;
    update(&mut fx, &|p, cx| p.open_trash(cx));
    fx.wait("Trash", |fx| {
        names(fx) == rows(&[("walking-notes.txt", false)])
    })?;
    fx.capture_evidence("CGX_LIBRARY_EVIDENCE", "after-library-trash")?;
    let trashed = node_named(&fx, "walking-notes.txt");
    update(&mut fx, &|_, cx| cx.emit(Action::Restore(trashed.clone())));
    fx.wait("an empty Trash", |fx| names(fx) == rows(&[]))?;

    update(&mut fx, &|p, cx| p.set_tab(Tab::All, cx));
    fx.wait("All", |fx| names(fx).is_some_and(|n| n.len() == 2))?;
    let notes = node_named(&fx, "walking-notes.txt");
    update(&mut fx, &|_, cx| cx.emit(Action::Delete(notes.clone())));
    fx.wait("the deleted file gone", |fx| {
        names(fx) == rows(&[("Walks", false)])
    })?;
    update(&mut fx, &|p, cx| p.open_trash(cx));
    fx.wait("Trash", |fx| names(fx).is_some_and(|n| n.len() == 1))?;
    fx.cx.update_window(fx.window, |_, window, cx| {
        page.update(cx, |p, cx| p.confirm_empty_trash(window, cx))
    })?;
    fx.cx.run_until_parked();
    fx.capture_evidence("CGX_LIBRARY_EVIDENCE", "after-library-empty-trash-confirm")?;
    confirm_dialog(&mut fx, &page)?;
    fx.wait("Trash emptied", |fx| names(fx) == rows(&[]))?;
    ensure!(backend.files.lock().unwrap().len() == 1);

    let log = backend.log.lock().unwrap();
    for line in [
        "GET /files/library/nodes?entry_surface=library&include_files=true&include_saved_entities=true",
        "GET /files/library/nodes?entry_surface=library&parent_directory_id=dir-walks&include_files=true&include_saved_entities=true",
        "GET /files/library/nodes?entry_surface=library&include_files=false&include_saved_entities=true",
        "POST /files/library/favorites/status",
        "POST /files/library/favorites",
        "GET /files/library/favorites?limit=50&include_sites=false",
        "DELETE /files/library/favorites/fav-notes",
        "DELETE /files/library/files/notes?file_id=f-notes&file_name=walking-notes.txt&soft_delete=true",
        "POST /files/library",
        "POST /files/library/files/notes/restore",
        "DELETE /files/library/trash",
    ] {
        ensure!(log.iter().any(|l| l == line), "no request {line}: {log:#?}");
    }
    Ok(())
}

#[test]
fn library_permanent_delete_confirms_and_reports_refusal() -> Result<()> {
    let mut fx = Fx::new()?;
    let backend = seed_backend();
    backend.files.lock().unwrap()[0].trashed = true;
    *backend.refuse_permanent_delete.lock().unwrap() = true;
    let page = open_page(&mut fx, backend.clone())?;
    fx.cx
        .update(|cx| page.update(cx, |p, cx| p.open_library(cx)));
    fx.wait("root", |fx| names(fx).is_some())?;
    fx.cx.update(|cx| page.update(cx, |p, cx| p.open_trash(cx)));
    fx.wait("Trash", |fx| {
        names(fx) == rows(&[("walking-notes.txt", false)])
    })?;

    let trashed = node_named(&fx, "walking-notes.txt");
    fx.cx.update_window(fx.window, |_, window, cx| {
        page.update(cx, |p, cx| {
            p.confirm_delete(vec![trashed.clone()], true, window, cx)
        })
    })?;
    fx.capture_evidence(
        "CGX_LIBRARY_EVIDENCE",
        "after-library-permanent-delete-confirm",
    )?;
    confirm_dialog(&mut fx, &page)?;
    fx.wait("refused delete keeps file in Trash", |fx| {
        backend
            .log
            .lock()
            .unwrap()
            .iter()
            .any(|l| l.contains("soft_delete=false"))
            && names(fx) == rows(&[("walking-notes.txt", false)])
    })?;
    ensure!(
        backend
            .files
            .lock()
            .unwrap()
            .iter()
            .any(|f| f.id == "notes")
    );

    *backend.refuse_permanent_delete.lock().unwrap() = false;
    fx.cx.update_window(fx.window, |_, window, cx| {
        page.update(cx, |p, cx| {
            p.confirm_delete(vec![trashed.clone()], true, window, cx)
        })
    })?;
    confirm_dialog(&mut fx, &page)?;
    fx.wait("permanent delete removes file", |fx| names(fx) == rows(&[]))?;
    ensure!(
        !backend
            .files
            .lock()
            .unwrap()
            .iter()
            .any(|f| f.id == "notes")
    );
    Ok(())
}

#[test]
fn library_creates_renames_and_deletes_folder() -> Result<()> {
    let mut fx = Fx::new()?;
    let backend = seed_backend();
    let page = open_page(&mut fx, backend.clone())?;
    fx.cx
        .update(|cx| page.update(cx, |p, cx| p.open_library(cx)));
    fx.wait("root", |fx| names(fx).is_some())?;

    fx.cx.update_window(fx.window, |_, window, cx| {
        page.update(cx, |p, cx| p.open_new_folder(window, cx))
    })?;
    fx.cx.update(|cx| {
        page.update(cx, |p, cx| {
            p.set_dialog_field("Plans", cx);
            p.submit_library_dialog(cx);
        })
    });
    fx.wait("new folder listed", |fx| {
        names(fx).is_some_and(|list| list.iter().any(|(n, _)| n == "Plans"))
    })?;
    fx.capture_evidence("CGX_LIBRARY_EVIDENCE", "after-library-new-folder")?;

    let plans = node_named(&fx, "Plans");
    fx.cx.update_window(fx.window, |_, window, cx| {
        page.update(cx, |p, cx| p.open_rename(&plans, window, cx))
    })?;
    fx.cx.update(|cx| {
        page.update(cx, |p, cx| {
            p.set_dialog_field("Roadmap", cx);
            p.submit_library_dialog(cx);
        })
    });
    fx.wait("folder renamed", |fx| {
        names(fx).is_some_and(|list| list.iter().any(|(n, _)| n == "Roadmap"))
    })?;

    let roadmap = node_named(&fx, "Roadmap");
    fx.cx.update_window(fx.window, |_, window, cx| {
        page.update(cx, |p, cx| {
            p.confirm_delete(vec![roadmap.clone()], true, window, cx)
        })
    })?;
    confirm_dialog(&mut fx, &page)?;
    fx.wait("folder deleted", |fx| {
        names(fx).is_some_and(|list| !list.iter().any(|(n, _)| n == "Roadmap"))
    })?;
    let log = backend.log.lock().unwrap();
    ensure!(log.iter().any(|l| l == "POST /files/library/directories"));
    ensure!(
        log.iter()
            .any(|l| l == "PATCH /files/library/directories/dir-plans")
    );
    ensure!(
        log.iter()
            .any(|l| l == "DELETE /files/library/directories/dir-plans")
    );
    Ok(())
}

#[test]
fn library_renames_and_moves_file() -> Result<()> {
    let mut fx = Fx::new()?;
    let backend = seed_backend();
    let page = open_page(&mut fx, backend.clone())?;
    fx.cx
        .update(|cx| page.update(cx, |p, cx| p.open_library(cx)));
    fx.wait("root", |fx| {
        names(fx) == rows(&[("Walks", false), ("walking-notes.txt", false)])
    })?;

    let notes = node_named(&fx, "walking-notes.txt");
    fx.cx.update_window(fx.window, |_, window, cx| {
        page.update(cx, |p, cx| p.open_rename(&notes, window, cx))
    })?;
    fx.capture_evidence("CGX_LIBRARY_EVIDENCE", "after-library-rename-dialog")?;
    fx.cx.update(|cx| {
        page.update(cx, |p, cx| {
            p.set_dialog_field("field-notes", cx);
            p.submit_library_dialog(cx);
        })
    });
    fx.wait("file renamed", |fx| {
        names(fx) == rows(&[("Walks", false), ("field-notes.txt", false)])
    })?;

    let renamed = node_named(&fx, "field-notes.txt");
    fx.cx
        .update(|cx| page.update(cx, |p, cx| p.open_move(vec![renamed.clone()], cx)));
    let walks = node_named(&fx, "Walks");
    fx.cx
        .update(|cx| page.update(cx, |p, cx| p.enter_move_folder(&walks, cx)));
    fx.capture_evidence("CGX_LIBRARY_EVIDENCE", "after-library-move-dialog")?;
    fx.cx
        .update(|cx| page.update(cx, |p, cx| p.submit_library_dialog(cx)));
    fx.wait("file moved out of root", |fx| {
        names(fx) == rows(&[("Walks", false)])
    })?;
    fx.cx
        .update(|cx| page.update(cx, |p, cx| p.open_folder(&walks, cx)));
    fx.wait("file present in Walks", |fx| {
        names(fx) == rows(&[("field-notes.txt", false), ("walking-route.svg", true)])
    })?;
    let bodies = backend.bodies.lock().unwrap();
    ensure!(bodies.iter().any(
        |(u, b)| u == "PATCH /files/library/files/notes" && b["file_name"] == "field-notes.txt"
    ));
    ensure!(
        bodies
            .iter()
            .any(|(u, b)| u == "PATCH /files/library/files/notes/move"
                && b["directory_id"] == FOLDER)
    );
    Ok(())
}

#[test]
fn library_multi_select_batch_delete() -> Result<()> {
    let mut fx = Fx::new()?;
    let backend = seed_backend();
    backend.files.lock().unwrap().push(File {
        id: "second".into(),
        name: "packing-list.txt".into(),
        parent: None,
        trashed: false,
        favorite: None,
        category: "document",
        source: "uploaded",
        size: 512,
    });
    let page = open_page(&mut fx, backend.clone())?;
    fx.cx
        .update(|cx| page.update(cx, |p, cx| p.open_library(cx)));
    fx.wait("root with two files", |fx| {
        names(fx).is_some_and(|list| list.len() == 3)
    })?;

    let first = node_named(&fx, "walking-notes.txt");
    let second = node_named(&fx, "packing-list.txt");
    fx.cx.update(|cx| {
        page.update(cx, |p, cx| {
            p.toggle_selected(&first, cx);
            p.toggle_selected(&second, cx);
        })
    });
    fx.capture_evidence("CGX_LIBRARY_EVIDENCE", "after-library-multi-select")?;
    fx.cx.update_window(fx.window, |_, window, cx| {
        page.update(cx, |p, cx| {
            p.confirm_delete(vec![first.clone(), second.clone()], false, window, cx)
        })
    })?;
    confirm_dialog(&mut fx, &page)?;
    fx.wait("both selected files deleted", |fx| {
        names(fx) == rows(&[("Walks", false)])
    })?;
    let log = backend.log.lock().unwrap();
    ensure!(
        log.iter()
            .any(|l| l == "POST /files/library/files/delete-batch")
    );
    Ok(())
}

#[test]
fn library_sharing_dialog_lists_invites_and_copies_link() -> Result<()> {
    let mut fx = Fx::new()?;
    let backend = seed_backend();
    backend.shares.lock().unwrap().push(ShareRecord {
        item_id: "notes".into(),
        email: "ada@example.com".into(),
        role_id: "role-library-file-viewer".into(),
    });
    let page = open_page(&mut fx, backend.clone())?;
    fx.cx
        .update(|cx| page.update(cx, |p, cx| p.open_library(cx)));
    fx.wait("root", |fx| names(fx).is_some())?;

    let notes = node_named(&fx, "walking-notes.txt");
    fx.cx
        .update(|cx| page.update(cx, |p, cx| p.open_sharing(&notes, cx)));
    fx.wait("existing share loaded", |fx| {
        fx.read(|_, cx| {
            page.read(cx)
                .library
                .as_ref()
                .and_then(|l| l.sharing.value.as_ref())
                .is_some_and(|s| {
                    matches!(
                        &s.load,
                        ui::screens::space::library::ShareLoad::Ready(list)
                            if list.iter().any(|e| e.name.contains("ada@example.com"))
                    )
                })
        })
    })?;
    fx.capture_evidence("CGX_LIBRARY_EVIDENCE", "after-library-sharing-dialog")?;

    fx.cx.update(|cx| {
        page.update(cx, |p, cx| {
            p.set_invite("grace@example.com", cx);
            p.submit_library_invite(cx);
        })
    });
    fx.wait("invite added", |fx| {
        fx.read(|_, cx| {
            page.read(cx)
                .library
                .as_ref()
                .and_then(|l| l.sharing.value.as_ref())
                .is_some_and(|s| {
                    matches!(
                        &s.load,
                        ui::screens::space::library::ShareLoad::Ready(list)
                            if list.iter().any(|e| e.name.contains("grace@example.com"))
                    )
                })
        })
    })?;

    fx.cx
        .update(|cx| page.update(cx, |p, cx| p.copy_library_share_link(&notes, cx)));
    let copied = fx
        .cx
        .update(|cx| cx.read_from_clipboard().and_then(|item| item.text()));
    ensure!(
        copied.as_deref()
            == Some("https://chatgpt.com/library/share?file_id=notes&account_id=personal"),
        "unexpected clipboard URL: {copied:?}"
    );
    let log = backend.log.lock().unwrap();
    ensure!(log.iter().any(|l| l == "POST /sharing/recipients/resolve"));
    ensure!(
        log.iter()
            .any(|l| l == "POST /files/library/files/notes/shares")
    );
    Ok(())
}

#[test]
fn library_search_with_filters() -> Result<()> {
    let mut fx = Fx::new()?;
    let backend = seed_backend();
    let page = open_page(&mut fx, backend.clone())?;
    fx.cx
        .update(|cx| page.update(cx, |p, cx| p.open_library(cx)));
    fx.wait("root", |fx| names(fx).is_some())?;

    fx.cx.update(|cx| {
        page.update(cx, |p, cx| {
            p.toggle_category(Category::Images, cx);
            p.toggle_source(Source::Generated, cx);
            p.set_search("walking", cx);
        })
    });
    fx.wait("filtered search results", |fx| {
        names(fx) == rows(&[("walking-route.svg", true)])
    })?;
    fx.capture_evidence("CGX_LIBRARY_EVIDENCE", "after-library-search-filters")?;
    let bodies = backend.bodies.lock().unwrap();
    ensure!(bodies.iter().any(|(u, b)| {
        u == "POST /global/search"
            && b["query"] == "walking"
            && b["source_requests"][0]["filters"]["file_types"] == json!(["images"])
            && b["source_requests"][0]["filters"]["source"] == "generated"
    }));
    Ok(())
}

#[test]
fn library_suggested_and_images_tabs() -> Result<()> {
    let mut fx = Fx::new()?;
    let backend = seed_backend();
    let page = open_page(&mut fx, backend.clone())?;
    fx.cx
        .update(|cx| page.update(cx, |p, cx| p.open_library(cx)));
    fx.wait("root", |fx| names(fx).is_some())?;

    fx.cx
        .update(|cx| page.update(cx, |p, cx| p.set_tab(Tab::Suggested, cx)));
    fx.wait("Suggested tab", |fx| {
        names(fx) == rows(&[("walking-notes.txt", false)])
    })?;
    fx.capture_evidence("CGX_LIBRARY_EVIDENCE", "after-library-suggested-tab")?;

    fx.cx
        .update(|cx| page.update(cx, |p, cx| p.set_tab(Tab::Images, cx)));
    fx.wait("Images tab", |fx| {
        names(fx) == rows(&[("walking-route.svg", true)])
    })?;
    fx.capture_evidence("CGX_LIBRARY_EVIDENCE", "after-library-images-tab")?;
    let bodies = backend.bodies.lock().unwrap();
    ensure!(
        bodies
            .iter()
            .any(|(u, b)| u == "POST /files/library" && b["ranking"] == "suggested")
    );
    ensure!(
        bodies
            .iter()
            .any(|(u, b)| u == "POST /files/library" && b["categories"] == json!(["image"]))
    );
    Ok(())
}

#[test]
fn library_preview_opens_shared_file() -> Result<()> {
    let mut fx = Fx::new()?;
    let backend = seed_backend();
    backend.files.lock().unwrap().push(File {
        id: "libfile_notes".into(),
        name: "shared-notes.txt".into(),
        parent: None,
        trashed: false,
        favorite: None,
        category: "document",
        source: "uploaded",
        size: 1024,
    });
    let page = open_page(&mut fx, backend.clone())?;
    let link = app::deep_link::parse("https://chatgpt.com/library/share/libfile_notes")
        .context("parses")?;
    let root = fx.root.clone();
    fx.cx.update_window(fx.window, |_, window, cx| {
        root.update(cx, |root, cx| root.open_deep_link(&link, window, cx));
    })?;
    fx.wait("shared file preview loaded", |fx| {
        fx.read(|_, cx| {
            matches!(
                page.read(cx)
                    .library
                    .as_ref()
                    .and_then(|l| l.preview.value.as_ref()),
                Some(Preview::Ready(file)) if file.id == "libfile_notes" && file.name == "shared-notes.txt"
            )
        })
    })?;
    fx.capture_evidence("CGX_LIBRARY_EVIDENCE", "after-library-shared-file-preview")?;
    ensure!(
        backend
            .log
            .lock()
            .unwrap()
            .iter()
            .any(|l| l == "GET /files/library/files/libfile_notes")
    );
    Ok(())
}
