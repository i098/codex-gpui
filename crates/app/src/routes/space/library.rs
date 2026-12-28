//! Space ▸ `Files`: the original Library page's `/files/library/*` requests.

use super::{MAX_PAGES, request};
use crate::*;
use std::collections::HashSet;
use ui::screens::space::{
    SpacePage,
    library::{
        Action, Invitation, Items, Library, Node, PreviewFile, Resolved, ShareEntry, ShareTarget,
        Source, Tab,
    },
};
use ui::toast::Toast;

/// The original reads Library lists and favorite status in pages of 50.
const PAGE: usize = 50;

enum Applied {
    Change,
    Dialog,
    EmptyTrash(u64),
}

pub(super) fn on_action(
    root: &mut Root,
    page: Entity<SpacePage>,
    action: &Action,
    cx: &mut Context<Root>,
) {
    let host = root.host.clone();
    match action {
        Action::Load => {
            let Some(view) = page.read(cx).library.clone() else {
                return;
            };
            let page = page.downgrade();
            cx.spawn(async move |_, cx| {
                let query = view.clone();
                let items = cx
                    .background_spawn(async move { list(&*host, &query) })
                    .await;
                let items = items.map_or_else(
                    |error| {
                        eprintln!("codex-gpui: cannot load library files: {error:#}");
                        Items::Failed
                    },
                    Items::Ready,
                );
                page.update(cx, |page, cx| {
                    let current = page.library.as_ref().is_some_and(|l| {
                        (
                            l.tab,
                            l.trash,
                            &l.path,
                            &l.search,
                            &l.categories,
                            &l.sources,
                        ) == (
                            view.tab,
                            view.trash,
                            &view.path,
                            &view.search,
                            &view.categories,
                            &view.sources,
                        )
                    });
                    if current {
                        page.set_items(items, cx);
                    }
                })
                .ok();
            })
            .detach();
        }
        Action::ResolveShare => {
            let Some(library) = page.read(cx).library.clone() else {
                return;
            };
            let (Some(target), accepted) = (library.target, library.accepted) else {
                return;
            };
            let page = page.downgrade();
            cx.spawn(async move |_, cx| {
                let found = target.clone();
                let resolved = cx
                    .background_spawn(async move { resolve(&*host, &found, accepted.as_deref()) })
                    .await
                    .unwrap_or_else(|error| {
                        eprintln!("codex-gpui: cannot open shared library item: {error:#}");
                        Resolved::Unavailable
                    });
                page.update(cx, |page, cx| {
                    let current = page
                        .library
                        .as_ref()
                        .is_some_and(|l| l.target.as_ref() == Some(&target));
                    if current {
                        page.set_share(resolved, cx);
                    }
                })
                .ok();
            })
            .detach();
        }
        Action::Answer {
            invitation,
            accept,
            always,
        } => {
            let (invitation, accept, always) = (invitation.clone(), *accept, *always);
            let page = page.downgrade();
            cx.spawn(async move |root, cx| {
                let id = invitation.clone();
                let result = cx
                    .background_spawn(async move { answer(&*host, &id, accept, always) })
                    .await;
                root.update(cx, |_, cx| {
                    if let Some(page) = page.upgrade() {
                        page.update(cx, |page, cx| {
                            if !page.shows_invitation(&invitation) {
                                return;
                            }
                            if result.is_err() {
                                page.answer_failed(cx);
                            } else if accept {
                                page.invitation_accepted(invitation, cx);
                            } else {
                                page.open_library(cx);
                            }
                        })
                        .ok();
                    }
                })
                .ok();
            })
            .detach();
        }
        Action::LoadPreview { id, name } => {
            let (id, name) = (id.clone(), name.clone());
            let page = page.downgrade();
            cx.spawn(async move |_, cx| {
                let read_id = id.clone();
                let read_name = name.clone();
                let host_for_read = host.clone();
                let result = cx
                    .background_spawn(async move { preview(&*host_for_read, &read_id, &read_name) })
                    .await;
                let host_for_image = host.clone();
                let file_for_image = result.as_ref().ok().cloned();
                let image = cx
                    .background_spawn(async move {
                        let file = file_for_image?;
                        if !file.is_image() {
                            return None;
                        }
                        let url = preview_image_url(&*host_for_image, &file.id, &file);
                        url.and_then(|url| crate::routes::maps::image(&*host_for_image, &url).ok())
                    })
                    .await;
                page.update(cx, |page, cx| {
                    let result = result.map_err(|error| error.to_string());
                    page.set_preview(&id, result, cx);
                    if let Some(image) = image {
                        page.set_preview_image(id.clone(), image, cx);
                    }
                })
                .ok();
            })
            .detach();
        }
        Action::LoadShares(node) => {
            let node = node.clone();
            let page = page.downgrade();
            cx.spawn(async move |_, cx| {
                let read = node.clone();
                let result = cx
                    .background_spawn(async move { read_shares(&*host, &read) })
                    .await
                    .map_err(|error| error.to_string());
                page.update(cx, |page, cx| page.set_shares(&node.id, result, cx))
                    .ok();
            })
            .detach();
        }
        Action::Invite { node, email } => {
            let (node, email) = (node.clone(), email.clone());
            let page = page.downgrade();
            cx.spawn(async move |_, cx| {
                let read = node.clone();
                let target = email.clone();
                let result = cx
                    .background_spawn(async move { invite(&*host, &read, &target) })
                    .await
                    .map_err(|error| error.to_string());
                page.update(cx, |page, cx| {
                    page.share_invite_result(&node.id, result, cx)
                })
                .ok();
            })
            .detach();
        }
        Action::LoadMoveFolders { directory } => {
            let directory = directory.clone();
            let page = page.downgrade();
            cx.spawn(async move |_, cx| {
                let wanted = directory.clone();
                let result = cx
                    .background_spawn(async move { move_folders(&*host, wanted.as_deref()) })
                    .await
                    .map_err(|error| error.to_string());
                page.update(cx, |page, cx| {
                    page.set_move_folders(directory.clone(), result, cx)
                })
                .ok();
            })
            .detach();
        }
        _ => {
            let action = action.clone();
            let page = page.downgrade();
            cx.spawn(async move |root, cx| {
                let change = action.clone();
                let result = cx
                    .background_spawn(async move { apply(&*host, &change) })
                    .await;
                let applied = match &action {
                    Action::Favorite(node) => match &result {
                        Ok(_) => (
                            Some(Toast::success(if node.favorite_id.is_some() {
                                "Removed from Favorites"
                            } else {
                                "Added to Favorites"
                            })),
                            true,
                            None,
                        ),
                        Err(_) => (Some(Toast::danger("Could not update favorite")), true, None),
                    },
                    Action::EmptyTrash => match &result {
                        Ok(Applied::EmptyTrash(0)) => {
                            (Some(Toast::success("Trash emptied")), true, None)
                        }
                        Ok(_) => (
                            Some(Toast::danger("Some items couldn't be deleted. Try again.")),
                            true,
                            None,
                        ),
                        Err(_) => (Some(Toast::danger("Failed to empty trash")), true, None),
                    },
                    Action::Delete(_) | Action::DeletePermanent(_) => match &result {
                        Ok(_) => (None, true, None),
                        Err(_) => (Some(Toast::danger("Could not delete file")), true, None),
                    },
                    Action::DeleteSelection { .. } => match &result {
                        Ok(_) => (None, true, None),
                        Err(_) => (
                            Some(Toast::danger("Some items couldn't be deleted. Try again.")),
                            true,
                            None,
                        ),
                    },
                    Action::Restore(_) => match &result {
                        Ok(_) => (None, true, None),
                        Err(_) => (Some(Toast::danger("Could not restore item")), true, None),
                    },
                    Action::Rename { .. } | Action::CreateFolder { .. } | Action::Move { .. } => {
                        match result {
                            Ok(_) => (None, true, Some(None)),
                            Err(error) => (None, false, Some(Some(dialog_error(error)))),
                        }
                    }
                    _ => (None, false, None),
                };
                let (toast, reload, dialog) = applied;
                root.update(cx, |root, cx| {
                    if let Some(toast) = toast {
                        root.toast(toast, cx);
                    }
                    if let Some(page) = page.upgrade() {
                        page.update(cx, |page, cx| {
                            if let Some(error) = dialog {
                                page.dialog_result(error, cx);
                            }
                            if reload {
                                page.reload_library(cx);
                            }
                        })
                        .ok();
                    }
                })
                .ok();
            })
            .detach();
        }
    }
}

/// `POST /sharing/invitations/{id}/accept` or `/decline`.
fn answer(host: &dyn host::Host, id: &str, accept: bool, always: bool) -> Result<()> {
    let verb = if accept { "accept" } else { "decline" };
    get(
        host,
        "POST",
        format!("/sharing/invitations/{}/{verb}", path(id)),
        (accept && always).then(|| json!({"always_accept_from_inviter": true})),
    )
    .map(drop)
}

/// Resolves a share link as the original's `Ae` does: the named invitation, else the folder,
/// else a pending invitation for the item, else the file.
fn resolve(
    host: &dyn host::Host,
    target: &ShareTarget,
    accepted: Option<&str>,
) -> Result<Resolved> {
    let folder = target.file_id.is_none();
    let Some(item) = target.file_id.as_deref().or(target.folder_id.as_deref()) else {
        anyhow::bail!("Invalid Library share link");
    };
    let kind = if folder {
        "library_folder"
    } else {
        "library_file"
    };
    let matches = |value: &Value| {
        value["resource"]["resource_type"] == kind && value["resource"]["resource_id"] == item
    };
    if let Some(id) = target
        .invitation_id
        .as_deref()
        .filter(|id| Some(*id) != accepted)
    {
        let value = get(
            host,
            "GET",
            format!("/sharing/invitations/{}", path(id)),
            None,
        )?;
        return Ok(if matches(&value) {
            invitation(&value, folder).map_or(Resolved::Unavailable, Resolved::Invitation)
        } else {
            Resolved::Unavailable
        });
    }
    if folder {
        let url = format!(
            "/files/library/directories/path?directory_id={}",
            path(item)
        );
        if let Ok(body) = get(host, "GET", url, None) {
            let name = body["items"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|entry| entry["id"] == item)
                .and_then(|entry| entry["name"].as_str())
                .unwrap_or_default();
            return Ok(Resolved::Folder(item.to_owned(), name.to_owned()));
        }
    }
    let mut cursor: Option<String> = None;
    for _ in 0..10 {
        let mut query = form();
        query.append_pair("resource_type", kind);
        query.append_pair("limit", "100");
        if let Some(cursor) = &cursor {
            query.append_pair("cursor", cursor);
        }
        let body = get(
            host,
            "GET",
            format!("/sharing/invitations?{}", query.finish()),
            None,
        )?;
        let pending = body["invitations"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|value| {
                value["status"] == "pending"
                    && Some(value["invitation_id"].as_str().unwrap_or_default()) != accepted
                    && matches(*value)
            });
        if let Some(found) = pending.and_then(|value| invitation(value, folder)) {
            return Ok(Resolved::Invitation(found));
        }
        cursor = body["next_cursor"].as_str().map(str::to_owned);
        if cursor.is_none() {
            break;
        }
    }
    if folder {
        return Ok(Resolved::Unavailable);
    }
    let file = get(
        host,
        "GET",
        format!("/files/library/files/{}", path(item)),
        None,
    )?;
    ensure!(
        file["id"] == item,
        "Library file response does not match the link"
    );
    let name = node(&file, None)
        .map(|node| node.name)
        .filter(|name| !name.is_empty())
        .or_else(|| file["file_name"].as_str().map(str::to_owned))
        .or_else(|| file["name"].as_str().map(str::to_owned))
        .unwrap_or_else(|| "File".to_owned());
    Ok(Resolved::File {
        id: item.to_owned(),
        name,
    })
}

/// An invitation body; `editor` is the original's `role-library-*-editor` role.
fn invitation(value: &Value, folder: bool) -> Option<Invitation> {
    let text = |key: &str| {
        value[key]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .map(str::to_owned)
    };
    let editor = format!(
        "role-library-{}-editor",
        if folder { "folder" } else { "file" }
    );
    Some(Invitation {
        id: text("invitation_id")?,
        status: text("status")?,
        folder,
        name: text("resource_name"),
        editor: value["role_id"] == editor.as_str(),
        inviter: text("inviter_name").zip(text("inviter_email")),
    })
}

/// The rows [`Library`] describes, every page of them.
fn list(host: &dyn host::Host, library: &Library) -> Result<Vec<Node>> {
    if library.trash {
        let mut nodes: Vec<Node> = paged(|cursor| {
            let body = browse_body(library, cursor);
            get(host, "POST", "/files/library".into(), Some(body))
        })?
        .iter()
        .filter_map(|item| node(item, None))
        .collect();
        return Ok(nodes.drain(..).collect());
    }
    if library.tab == Tab::Favorites && library.path.is_empty() {
        let entries = paged(|cursor| {
            let mut query = form();
            query.append_pair("limit", &PAGE.to_string());
            if let Some(cursor) = cursor {
                query.append_pair("cursor", cursor);
            }
            query.append_pair("include_sites", "false");
            get(
                host,
                "GET",
                format!("/files/library/favorites?{}", query.finish()),
                None,
            )
        })?;
        return Ok(entries
            .iter()
            .filter(|entry| entry["availability"] == "available")
            .filter_map(|entry| {
                let mut item = entry["item"].clone();
                if item["saved_entity"]["display_data"]["name"].is_string() {
                    item["name"] = item["saved_entity"]["display_data"]["name"].clone();
                }
                let favorite_id = entry["favorite_id"]
                    .as_str()
                    .or_else(|| entry["favorite"]["favorite_id"].as_str());
                node(&item, favorite_id)
            })
            .filter(|node| node_matches(node, library))
            .collect());
    }
    if !library.search.trim().is_empty() {
        let nodes = search(host, library)?;
        return Ok(nodes
            .into_iter()
            .filter(|node| node_matches(node, library))
            .collect());
    }
    if library.path.is_empty() && library.tab == Tab::Suggested {
        let mut nodes: Vec<Node> = paged(|cursor| {
            let body = suggested_body(library, cursor);
            get(host, "POST", "/files/library".into(), Some(body))
        })?
        .iter()
        .filter_map(|item| node(item, None))
        .collect();
        favorite_status(host, &mut nodes).ok();
        return Ok(nodes.drain(..).collect());
    }
    if library.path.is_empty() && library.tab == Tab::Images {
        let mut nodes: Vec<Node> = paged(|cursor| {
            let body = images_body(library, cursor);
            get(host, "POST", "/files/library".into(), Some(body))
        })?
        .iter()
        .filter_map(|item| node(item, None))
        .collect();
        favorite_status(host, &mut nodes).ok();
        return Ok(nodes.drain(..).collect());
    }
    let folder = library.folder();
    let mut nodes: Vec<Node> = paged(|cursor| nodes_page(host, library, cursor))?
        .iter()
        .filter_map(|item| node(item, None))
        .collect();
    if let Err(error) = favorite_status(host, &mut nodes) {
        eprintln!("codex-gpui: cannot read library favorites: {error:#}");
    }
    Ok(nodes)
}

fn browse_body(library: &Library, cursor: Option<&str>) -> Value {
    let categories = api_categories(library);
    let source = library.sources.first().map(|source| source.key());
    let mut body = json!({
        "cursor": cursor,
        "limit": PAGE,
        "include_hidden_files": false,
        "include_saved_entities": true,
        "include_sites": false,
        "trashed_only": true,
    });
    if !library.search.trim().is_empty() {
        body["q"] = json!(library.search.trim());
    }
    if !categories.is_empty() {
        body["categories"] = json!(categories);
    }
    if let Some(source) = source {
        body["source"] = json!(source);
    }
    body
}

fn suggested_body(library: &Library, cursor: Option<&str>) -> Value {
    let mut body = json!({
        "allowlist_ids": null,
        "cursor": cursor,
        "limit": PAGE,
        "exclude_space_roots": true,
        "include_hidden_files": false,
        "include_pages": true,
        "include_uploaded_files": false,
        "include_imagegen_files": false,
        "include_saved_entities": true,
        "include_sites": false,
        "trashed_only": false,
        "ranking": "suggested",
        "providers": ["google_drive", "box", "dropbox", "sharepoint", "onedrive"],
    });
    if !library.search.trim().is_empty() {
        body["q"] = json!(library.search.trim());
    }
    body
}

fn images_body(library: &Library, cursor: Option<&str>) -> Value {
    let mut body = json!({
        "allowlist_ids": null,
        "cursor": cursor,
        "limit": PAGE,
        "categories": ["image"],
        "include_hidden_files": false,
        "include_saved_entities": true,
        "include_sites": false,
        "trashed_only": false,
    });
    if let Some(source) = library.sources.first().map(|source| source.key()) {
        body["source"] = json!(source);
    }
    if !library.search.trim().is_empty() {
        body["q"] = json!(library.search.trim());
    }
    body
}

fn api_categories(library: &Library) -> Vec<&'static str> {
    if !library.search.trim().is_empty() {
        return library.categories.iter().map(|c| c.key()).collect();
    }
    if library.tab == Tab::Images {
        return vec!["image"];
    }
    library.categories.iter().map(|c| c.key()).collect()
}

fn nodes_page(host: &dyn host::Host, library: &Library, cursor: Option<&str>) -> Result<Value> {
    let folder = library.folder();
    let mut query = form();
    query.append_pair("entry_surface", "library");
    if let Some(folder) = folder {
        query.append_pair("parent_directory_id", folder);
    }
    if let Some(cursor) = cursor {
        query.append_pair("cursor", cursor);
    }
    if !library.search.trim().is_empty() {
        query.append_pair("q", library.search.trim());
    }
    for category in api_categories(library) {
        query.append_pair("categories", category);
    }
    if let Some(source) = library.sources.first() {
        query.append_pair("source", source.key());
    }
    let files = library.tab != Tab::Folders || folder.is_some();
    query.append_pair("include_files", if files { "true" } else { "false" });
    query.append_pair("include_saved_entities", "true");
    get(
        host,
        "GET",
        format!("/files/library/nodes?{}", query.finish()),
        None,
    )
}

fn search(host: &dyn host::Host, library: &Library) -> Result<Vec<Node>> {
    let body = search_body(library, false);
    let response = host.fetch(&request("POST", "/global/search", Some(body)))?;
    let status = host::response_wire(&response)["status"].as_u64();
    let body = if status == Some(422) {
        let retry = search_body(library, true);
        get(host, "POST", "/global/search".into(), Some(retry))?
    } else {
        host::json_body(&response)?
    };
    let items = body["items"]
        .as_array()
        .or_else(|| body["results"].as_array())
        .cloned()
        .unwrap_or_default();
    Ok(items.iter().filter_map(search_node).collect())
}

fn search_body(library: &Library, retry: bool) -> Value {
    let categories: Vec<&str> = library.categories.iter().map(|c| c.key()).collect();
    let source = library.sources.first().map(|s| s.key());
    let mut filters = json!({
        "lanes": ["image", "document", "folder"],
        "library_providers": ["native", "native_shared", "onedrive"],
        "include_sites": false,
    });
    if retry {
        if let Some(object) = filters.as_object_mut() {
            object.remove("include_sites");
            object.remove("file_types");
            object.remove("source");
        }
    }
    if let Some(folder) = library.folder() {
        filters["directory_id"] = json!(folder);
    }
    if !categories.is_empty() && !retry {
        filters["file_types"] = json!(categories);
    }
    if let Some(source) = source {
        filters["source"] = json!(source);
    }
    let mut body = json!({
        "query": library.search.trim(),
        "cursor": null,
        "limit": 20,
        "entrypoint": "library_page",
        "source_requests": [{"type": "library", "filters": filters}],
    });
    if library.path.is_empty() && library.tab == Tab::All {
        body["scope"] = json!({"ownership": "owned"});
    }
    body
}

fn search_node(item: &Value) -> Option<Node> {
    if item["node"].is_object() {
        return node(&item["node"], None);
    }
    let payload = &item["payload"];
    let file = if payload["library_file"].is_object() {
        &payload["library_file"]
    } else {
        payload
    };
    if let Some(kind) = file["library_artifact_type"].as_str()
        && kind != "page"
        && kind != "app_block"
        && kind != "site_preview"
    {
        let id = file["id"]
            .as_str()
            .or_else(|| item["result_id"].as_str())?
            .to_owned();
        let name = item["title"]
            .as_str()
            .or_else(|| file["file_name"].as_str())
            .or_else(|| file["name"].as_str())
            .unwrap_or_default()
            .to_owned();
        let mut mapped = file.clone();
        mapped["id"] = json!(id);
        mapped["name"] = json!(name);
        mapped["kind"] = json!("file");
        if mapped["parent_directory_id"].is_null() {
            if let Some(parent) = file["directory_id"].as_str() {
                mapped["parent_directory_id"] = json!(parent);
            }
        }
        return node(&mapped, None);
    }
    if let Some(directory_id) = file["directory_id"].as_str() {
        let mut mapped = file.clone();
        mapped["id"] = json!(directory_id);
        mapped["kind"] = json!("directory");
        mapped["name"] = item["title"].clone();
        return node(&mapped, None);
    }
    if let Some(library_item_id) = file["library_item_id"].as_str() {
        let mut mapped = file.clone();
        mapped["id"] = json!(library_item_id);
        mapped["kind"] = json!("file");
        mapped["name"] = item["title"].clone();
        return node(&mapped, None);
    }
    node(item, None)
}

fn list_nodes_for_move(host: &dyn host::Host, directory: Option<&str>) -> Result<Vec<Node>> {
    let items = paged(|cursor| {
        let mut query = form();
        query.append_pair("entry_surface", "library");
        if let Some(directory) = directory {
            query.append_pair("parent_directory_id", directory);
        }
        if let Some(cursor) = cursor {
            query.append_pair("cursor", cursor);
        }
        query.append_pair("include_files", "false");
        query.append_pair("include_saved_entities", "true");
        get(
            host,
            "GET",
            format!("/files/library/nodes?{}", query.finish()),
            None,
        )
    })?;
    Ok(items
        .iter()
        .filter_map(|item| node(item, None))
        .filter(|node| node.folder)
        .collect())
}

fn move_folders(host: &dyn host::Host, directory: Option<&str>) -> Result<Vec<Node>> {
    list_nodes_for_move(host, directory)
}

fn preview(host: &dyn host::Host, id: &str, fallback_name: &str) -> Result<PreviewFile> {
    let mut found: Option<Node> = None;
    if let Ok(body) = get(
        host,
        "GET",
        format!("/files/library/files/{}", path(id)),
        None,
    ) {
        found = node(&body, None);
    }
    if found.is_none() {
        if let Ok(body) = get(
            host,
            "GET",
            format!("/files/library/files/{}/node", path(id)),
            None,
        ) {
            found = node(&body, None);
        }
    }
    if found.is_none() {
        if let Ok(body) = get(
            host,
            "GET",
            format!("/files/library/files/{}/versions?limit=1", path(id)),
            None,
        ) {
            found = body["items"]
                .as_array()
                .into_iter()
                .flatten()
                .find_map(|item| node(item, None));
        }
    }
    if found.is_none() {
        found = scan_library_file(host, id)?;
    }
    let found = found.ok_or_else(|| anyhow::anyhow!("Library file not found"))?;
    let name = if found.name.trim().is_empty() {
        fallback_name.to_owned()
    } else {
        found.name
    };
    Ok(PreviewFile {
        id: id.to_owned(),
        name,
        size: found.size,
        mime_type: found.mime_type,
        extension: found.extension,
        category: found.category,
        source: found.source,
        download_url: found.download_url,
        thumbnail_url: found.thumbnail_url,
        updated_at: found.updated_at,
    })
}

fn scan_library_file(host: &dyn host::Host, id: &str) -> Result<Option<Node>> {
    let mut cursor: Option<String> = None;
    for _ in 0..10 {
        let body = json!({
            "cursor": cursor,
            "limit": 100,
            "include_hidden_files": true,
            "include_saved_entities": true,
        });
        let page = get(host, "POST", "/files/library".into(), Some(body))?;
        if let Some(node) = page["items"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|item| {
                item["id"].as_str() == Some(id)
                    || item["library_file_id"].as_str() == Some(id)
                    || item["file"]["id"].as_str() == Some(id)
            })
            .and_then(|item| node(item, None))
        {
            return Ok(Some(node));
        }
        cursor = page["cursor"].as_str().map(str::to_owned);
        if cursor.is_none() {
            break;
        }
    }
    Ok(None)
}

fn preview_image_url(host: &dyn host::Host, id: &str, file: &PreviewFile) -> Option<String> {
    for endpoint in ["content_url", "thumbnail_url", "download_url"] {
        let url = format!("/files/library/files/{}/{endpoint}", path(id));
        if let Ok(body) = get(host, "GET", url, None) {
            for key in ["content_url", "download_url", "thumbnail_url", "url"] {
                if let Some(value) = body[key].as_str().filter(|value| !value.is_empty()) {
                    return Some(value.to_owned());
                }
            }
        }
    }
    file.download_url
        .clone()
        .or_else(|| file.thumbnail_url.clone())
}

fn read_shares(host: &dyn host::Host, node: &Node) -> Result<Vec<ShareEntry>> {
    let base = share_base(node);
    let shares_body = get(
        host,
        "GET",
        format!("{base}/shares?include_profile_photos=true"),
        None,
    )?;
    let collaborators_body = get(
        host,
        "GET",
        format!("{base}/collaborators?include_profile_photos=true"),
        None,
    )
    .unwrap_or(Value::Null);
    collect_share_entries(&shares_body, &collaborators_body)
}

fn collect_share_entries(
    shares_body: &Value,
    collaborators_body: &Value,
) -> Result<Vec<ShareEntry>> {
    let owner = principal_key(&shares_body["owner"])
        .or_else(|| principal_key(&collaborators_body["owner"]));
    let mut entries = Vec::new();
    let mut seen = HashSet::new();
    let mut collaborators_by_key = std::collections::HashMap::new();
    for collaborator in collaborators_body["collaborators"]
        .as_array()
        .into_iter()
        .flatten()
    {
        let key = principal_key(&collaborator["principal"]);
        if let Some(key) = &key {
            collaborators_by_key.insert(key.clone(), collaborator.clone());
        }
        if key.is_some() && key == owner {
            continue;
        }
        let name = collaborator_name(collaborator);
        if name.is_empty() {
            continue;
        }
        let role = role_label(
            collaborator["role_id"]
                .as_str()
                .or_else(|| collaborator["role"]["name"].as_str())
                .or_else(|| collaborator["role"]["id"].as_str()),
        );
        if key.as_ref().is_some_and(|key| !seen.insert(key.clone())) {
            continue;
        }
        entries.push(ShareEntry { name, role });
    }
    for share in shares_body["shares"].as_array().into_iter().flatten() {
        let recipient = &share["recipient"];
        let key = principal_key(recipient);
        if key.is_some() && key == owner {
            continue;
        }
        if key.as_ref().is_some_and(|key| seen.contains(key)) {
            continue;
        }
        let collaborator = key.as_ref().and_then(|key| collaborators_by_key.get(key));
        let name = share_recipient_name(share, collaborator);
        if name.is_empty() {
            continue;
        }
        if let Some(key) = &key
            && !seen.insert(key.clone())
        {
            continue;
        }
        let role = role_label(
            share["role_id"]
                .as_str()
                .or_else(|| share["role"]["name"].as_str())
                .or_else(|| collaborator.and_then(|c| c["role_id"].as_str())),
        );
        entries.push(ShareEntry { name, role });
    }
    Ok(entries)
}

fn share_base(node: &Node) -> String {
    if node.folder {
        format!("/files/library/directories/{}", path(&node.id))
    } else {
        format!("/files/library/files/{}", path(&node.id))
    }
}

fn invite(host: &dyn host::Host, node: &Node, email: &str) -> Result<Vec<ShareEntry>> {
    let resolved = get(
        host,
        "POST",
        "/sharing/recipients/resolve".into(),
        Some(json!({"email": email})),
    )?;
    if resolved["eligible"].as_bool() != Some(true) {
        anyhow::bail!("No matching recipients");
    }
    let role_id = if node.folder {
        "role-library-folder-viewer"
    } else {
        "role-library-file-viewer"
    };
    let base = share_base(node);
    get(
        host,
        "POST",
        format!("{base}/shares"),
        Some(json!({
            "expected_invitation_id": null,
            "recipient": {"recipient_type": "email", "email": email},
            "role_id": role_id,
        })),
    )?;
    read_shares(host, node)
}

fn principal_key(principal: &Value) -> Option<String> {
    let id = principal["principal_id"].as_str()?;
    let kind = principal["principal_type"].as_str().unwrap_or("user");
    Some(format!("{kind}:{id}"))
}

fn collaborator_name(collaborator: &Value) -> String {
    for key in ["email", "display_name"] {
        if let Some(name) = collaborator[key].as_str().filter(|s| !s.is_empty()) {
            return name.to_owned();
        }
    }
    if let Some(name) = collaborator["principal"]["email"]
        .as_str()
        .filter(|s| !s.is_empty())
    {
        return name.to_owned();
    }
    if let Some(name) = collaborator["principal"]["display_name"]
        .as_str()
        .filter(|s| !s.is_empty())
    {
        return name.to_owned();
    }
    collaborator["principal"]["principal_id"]
        .as_str()
        .unwrap_or_default()
        .to_owned()
}

fn share_recipient_name(share: &Value, collaborator: Option<&Value>) -> String {
    for value in [
        share["recipient_email"].as_str(),
        share["recipient_display_name"].as_str(),
        share["recipient"]["email"].as_str(),
        share["recipient"]["display_name"].as_str(),
        share["recipient"]["name"].as_str(),
    ]
    .into_iter()
    .flatten()
    {
        if !value.is_empty() {
            return value.to_owned();
        }
    }
    if let Some(collaborator) = collaborator {
        let name = collaborator_name(collaborator);
        if !name.is_empty() {
            return name;
        }
    }
    share["recipient"]["principal_id"]
        .as_str()
        .unwrap_or_default()
        .to_owned()
}

fn role_label(role_id: Option<&str>) -> String {
    let role = role_id.unwrap_or_default();
    let short = role
        .strip_prefix("role-library-file-")
        .or_else(|| role.strip_prefix("role-library-folder-"))
        .or_else(|| role.rsplit("role-library-").next())
        .unwrap_or(role);
    let short = short.strip_prefix("role-library-").unwrap_or(short);
    let mut chars = short.chars();
    match chars.next() {
        Some(first) => format!("{}{}", first.to_ascii_uppercase(), chars.as_str()),
        None => "Viewer".to_owned(),
    }
}

fn favorite_status(host: &dyn host::Host, nodes: &mut [Node]) -> Result<()> {
    let files: Vec<String> = nodes
        .iter()
        .filter(|node| !node.folder)
        .map(|node| node.id.clone())
        .collect();
    for chunk in files.chunks(PAGE) {
        let refs: Vec<Value> = chunk
            .iter()
            .map(|id| json!({"type": "library_file", "library_file_id": id}))
            .collect();
        let body = json!({"target_refs": refs});
        let status = get(
            host,
            "POST",
            "/files/library/favorites/status".into(),
            Some(body),
        )?;
        for item in status["items"].as_array().into_iter().flatten() {
            let Some(id) = item["target_ref"]["library_file_id"].as_str() else {
                continue;
            };
            let favorite_id = (item["availability"] == "available")
                .then(|| item["favorite"]["favorite_id"].as_str())
                .flatten();
            if let Some(node) = nodes.iter_mut().find(|node| node.id == id) {
                node.favorite_id = favorite_id.map(str::to_owned);
            }
        }
    }
    Ok(())
}

fn apply(host: &dyn host::Host, action: &Action) -> Result<Applied> {
    match action {
        Action::Load
        | Action::ResolveShare
        | Action::Answer { .. }
        | Action::LoadPreview { .. }
        | Action::LoadShares(_)
        | Action::Invite { .. }
        | Action::LoadMoveFolders { .. } => return Ok(Applied::Change),
        Action::Favorite(node) => {
            match &node.favorite_id {
                Some(favorite) => get(
                    host,
                    "DELETE",
                    format!("/files/library/favorites/{}", path(favorite)),
                    None,
                )?,
                None => get(
                    host,
                    "POST",
                    "/files/library/favorites".into(),
                    Some(
                        json!({"target_ref": {"type": "library_file", "library_file_id": node.id}}),
                    ),
                )?,
            };
            return Ok(Applied::Change);
        }
        Action::Delete(node) => {
            delete_file(host, node, true)?;
            return Ok(Applied::Change);
        }
        Action::DeletePermanent(node) => {
            if node.folder {
                get(
                    host,
                    "DELETE",
                    format!("/files/library/directories/{}", path(&node.id)),
                    None,
                )?;
            } else {
                delete_file(host, node, false)?;
            }
            return Ok(Applied::Change);
        }
        Action::DeleteSelection { nodes, permanently } => {
            for node in nodes.iter().filter(|node| node.folder) {
                get(
                    host,
                    "DELETE",
                    format!("/files/library/directories/{}", path(&node.id)),
                    None,
                )?;
            }
            let files: Vec<&Node> = nodes.iter().filter(|node| !node.folder).collect();
            if *permanently {
                for node in files {
                    delete_file(host, node, false)?;
                }
            } else {
                for chunk in files.chunks(25) {
                    let files: Vec<Value> = chunk
                        .iter()
                        .map(|node| {
                            json!({
                                "library_file_id": node.id,
                                "file_id": node.file_id,
                                "parent_directory_id": node.parent,
                                "file_name": node.name,
                            })
                        })
                        .collect();
                    let body = get(
                        host,
                        "POST",
                        "/files/library/files/delete-batch".into(),
                        Some(json!({ "files": files })),
                    )?;
                    if let Some(failed) = body["files"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .find(|entry| entry["success"] != true)
                    {
                        anyhow::bail!(
                            "Library deletion was not completed for {}",
                            failed["library_file_id"].as_str().unwrap_or("an item")
                        );
                    }
                }
            }
            return Ok(Applied::Change);
        }
        Action::Rename { node, name } => {
            if node.folder {
                get(
                    host,
                    "PATCH",
                    format!("/files/library/directories/{}", path(&node.id)),
                    Some(json!({"name": name})),
                )
            } else {
                get(
                    host,
                    "PATCH",
                    format!("/files/library/files/{}", path(&node.id)),
                    Some(json!({"file_name": name})),
                )
            }?;
            return Ok(Applied::Dialog);
        }
        Action::CreateFolder { parent, name } => {
            get(
                host,
                "POST",
                "/files/library/directories".into(),
                Some(json!({"name": name, "parent_directory_id": parent})),
            )?;
            return Ok(Applied::Dialog);
        }
        Action::Move { nodes, directory } => {
            for node in nodes {
                if node.folder {
                    get(
                        host,
                        "PATCH",
                        format!("/files/library/directories/{}", path(&node.id)),
                        Some(json!({"parent_directory_id": directory})),
                    )?;
                } else {
                    get(
                        host,
                        "PATCH",
                        format!("/files/library/files/{}/move", path(&node.id)),
                        Some(json!({"directory_id": directory})),
                    )?;
                }
            }
            return Ok(Applied::Dialog);
        }
        Action::Restore(node) => {
            get(
                host,
                "POST",
                format!("/files/library/files/{}/restore", path(&node.id)),
                None,
            )?;
            return Ok(Applied::Change);
        }
        Action::EmptyTrash => {
            let body = get(host, "DELETE", "/files/library/trash".into(), None)?;
            Ok(Applied::EmptyTrash(
                body["failed_count"].as_u64().unwrap_or(0),
            ))
        }
    }
}

fn delete_file(host: &dyn host::Host, node: &Node, soft_delete: bool) -> Result<()> {
    let mut query = form();
    if let Some(file_id) = &node.file_id {
        query.append_pair("file_id", file_id);
    }
    if let Some(parent) = &node.parent {
        query.append_pair("parent_directory_id", parent);
    }
    query.append_pair("file_name", &node.name);
    query.append_pair("soft_delete", if soft_delete { "true" } else { "false" });
    let url = format!("/files/library/files/{}?{}", path(&node.id), query.finish());
    let body = get(host, "DELETE", url, None)?;
    ensure!(
        body["success"] == true,
        "Library deletion was not completed"
    );
    Ok(())
}

fn dialog_error(error: anyhow::Error) -> String {
    let text = error.to_string();
    if text.contains("409") {
        "A folder with that name already exists".to_owned()
    } else {
        "Something went wrong. Try again.".to_owned()
    }
}

fn node(item: &Value, favorite_id: Option<&str>) -> Option<Node> {
    let text = |value: &Value, keys: &[&str]| -> Option<String> {
        keys.iter()
            .find_map(|key| value[*key].as_str())
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
    };
    let kind = item["kind"].as_str().or_else(|| item["type"].as_str());
    let folder = kind == Some("directory");
    let nested = item["file"].is_object() || item["directory"].is_object();
    let file = if item["file"].is_object() {
        &item["file"]
    } else if item["directory"].is_object() {
        &item["directory"]
    } else {
        item
    };
    let id = text(
        item,
        &["id", "library_file_id", "directory_id", "library_item_id"],
    )
    .or_else(|| {
        text(
            file,
            &["id", "library_file_id", "directory_id", "library_item_id"],
        )
    })?;
    let name = if folder {
        text(item, &["name"])
            .or_else(|| text(file, &["name", "file_name", "title"]))
            .unwrap_or_default()
    } else {
        text(item, &["name"])
            .or_else(|| text(file, &["name", "file_name", "title"]))
            .or_else(|| text(item, &["file_name"]))
            .unwrap_or_default()
    };
    let parent = text(item, &["parent_directory_id", "directory_id"])
        .or_else(|| text(file, &["parent_directory_id", "directory_id"]));
    let file_id = text(item, &["file_id"])
        .or_else(|| text(file, &["file_id"]))
        .or_else(|| nested.then(|| text(file, &["id"])).flatten());
    let size = item["size"]
        .as_u64()
        .or_else(|| file["size"].as_u64())
        .or_else(|| item["file_size_bytes"].as_u64())
        .or_else(|| file["file_size_bytes"].as_u64());
    let mime_type = text(item, &["mime_type"]).or_else(|| text(file, &["mime_type"]));
    let mut extension = text(item, &["file_extension", "extension"])
        .or_else(|| text(file, &["file_extension", "extension"]));
    if extension.is_none() {
        extension = name
            .rsplit_once('.')
            .map(|(_, ext)| ext)
            .filter(|ext| !ext.is_empty())
            .map(str::to_owned);
    }
    let category = text(item, &["library_file_category", "category"])
        .or_else(|| text(file, &["library_file_category", "category"]))
        .or_else(|| derive_category(mime_type.as_deref(), &name).map(str::to_owned));
    let source = text(item, &["source"])
        .or_else(|| text(file, &["source"]))
        .or_else(|| {
            item["library_artifact_type"]
                .as_str()
                .or_else(|| file["library_artifact_type"].as_str())
                .map(|_| "generated".to_owned())
        });
    let favorites = favorite_id
        .map(str::to_owned)
        .or_else(|| text(item, &["favorite_id"]))
        .or_else(|| text(file, &["favorite_id"]));
    Some(Node {
        id,
        name,
        folder,
        parent,
        file_id,
        favorite_id: favorites,
        size,
        mime_type,
        extension,
        category,
        source,
        download_url: text(item, &["download_url"]).or_else(|| text(file, &["download_url"])),
        thumbnail_url: text(item, &["thumbnail_url"]).or_else(|| text(file, &["thumbnail_url"])),
        updated_at: text(item, &["updated_at"]).or_else(|| text(file, &["updated_at"])),
    })
}

fn derive_category(mime_type: Option<&str>, name: &str) -> Option<&'static str> {
    let mime = mime_type.unwrap_or_default().to_ascii_lowercase();
    let ext = name
        .rsplit_once('.')
        .map(|(_, ext)| ext.to_ascii_lowercase())
        .unwrap_or_default();
    if mime.starts_with("image/")
        || matches!(
            ext.as_str(),
            "png"
                | "jpg"
                | "jpeg"
                | "gif"
                | "webp"
                | "svg"
                | "bmp"
                | "ico"
                | "avif"
                | "heic"
                | "tif"
                | "tiff"
        )
    {
        Some("image")
    } else if mime == "application/pdf" || ext == "pdf" {
        Some("pdf")
    } else if mime.contains("spreadsheet")
        || mime == "text/csv"
        || matches!(
            ext.as_str(),
            "xls" | "xlsx" | "csv" | "tsv" | "numbers" | "ods"
        )
    {
        Some("spreadsheet")
    } else if mime.contains("presentation")
        || matches!(ext.as_str(), "ppt" | "pptx" | "key" | "odp")
    {
        Some("presentation")
    } else if mime.starts_with("text/")
        || matches!(
            ext.as_str(),
            "doc"
                | "docx"
                | "txt"
                | "md"
                | "rtf"
                | "odt"
                | "pages"
                | "tex"
                | "json"
                | "yaml"
                | "yml"
                | "html"
                | "htm"
                | "xml"
        )
    {
        Some("document")
    } else {
        None
    }
}

fn node_matches(node: &Node, library: &Library) -> bool {
    let search = library.search.trim().to_lowercase();
    if !search.is_empty() && !node.name.to_lowercase().contains(&search) {
        return false;
    }
    if let Some(source) = library.sources.first() {
        let generated = node
            .source
            .as_deref()
            .is_some_and(|source| source == "imagegen" || source == "generated");
        let matches = match source {
            Source::Generated => generated,
            Source::Uploaded => !generated,
        };
        if !matches {
            return false;
        }
    }
    if library.categories.is_empty() {
        return true;
    }
    let kind = node
        .category
        .as_deref()
        .map(|category| match category {
            "image" | "images" | "imagegen" => "images",
            "pdf" | "pdfs" => "pdfs",
            "spreadsheet" | "spreadsheets" => "spreadsheets",
            "presentation" | "presentations" => "presentations",
            "document" | "documents" => "documents",
            _ => category,
        })
        .map(str::to_owned)
        .or_else(|| {
            derive_category(node.mime_type.as_deref(), &node.name).map(|category| match category {
                "image" => "images".to_owned(),
                "pdf" => "pdfs".to_owned(),
                "spreadsheet" => "spreadsheets".to_owned(),
                "presentation" => "presentations".to_owned(),
                "document" => "documents".to_owned(),
                other => other.to_owned(),
            })
        });
    let Some(kind) = kind else {
        return false;
    };
    library
        .categories
        .iter()
        .any(|category| category.key() == kind.as_str())
}

/// Reads `items` from each page until `cursor` is null.
fn paged(mut read: impl FnMut(Option<&str>) -> Result<Value>) -> Result<Vec<Value>> {
    let mut items = Vec::new();
    let mut cursor: Option<String> = None;
    for _ in 0..MAX_PAGES {
        let body = read(cursor.as_deref())?;
        items.extend(body["items"].as_array().cloned().unwrap_or_default());
        cursor = body["cursor"].as_str().map(str::to_owned);
        if cursor.is_none() {
            break;
        }
    }
    Ok(items)
}

fn get(host: &dyn host::Host, method: &str, url: String, body: Option<Value>) -> Result<Value> {
    host::json_body(&host.fetch(&request(method, &url, body))?)
}

fn form() -> url::form_urlencoded::Serializer<'static, String> {
    url::form_urlencoded::Serializer::new(String::new())
}

/// `id` percent-encoded as one URL path segment.
fn path(id: &str) -> String {
    let mut url = url::Url::parse("http://h/").expect("a valid base URL");
    url.path_segments_mut().expect("a base URL").push(id);
    url.path()[1..].to_owned()
}
