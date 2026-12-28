use crate::{
    Root,
    host::{Host, Identity, Request, json_body},
};
use anyhow::{Context as _, Result, ensure};
use bridge::Bridge;
use gpui::{AppContext as _, Context, SharedString, Window};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use ui::{SidebarEdit, SidebarLayout};

const CUSTOMIZATION: &str = "inline-sidebar-customization-state-by-account-id-v2";
const SNAPSHOTS: &str = "sidebar-customization-snapshots-v2";
const SEEN: &str = "sidebar-more-menu-seen-mcp-destination-ids-by-account-id-v1";
const CACHE: &str = "mcp-global-entrypoints-v2";

#[derive(Clone, Debug, PartialEq, Deserialize, serde::Serialize)]
pub(crate) struct Scope {
    account: String,
    user: String,
}

fn scope(identity: Option<Identity>) -> Result<Option<Scope>> {
    identity
        .map(|identity| {
            ensure!(
                !identity.account_id.is_empty() && !identity.user_id.is_empty(),
                "navigation identity is empty"
            );
            Ok(Scope {
                account: identity.account_id,
                user: identity.user_id,
            })
        })
        .transpose()
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Customization {
    version: u8,
    #[serde(default)]
    order_by_account_id: HashMap<String, Vec<String>>,
    #[serde(default)]
    visibility_by_account_id: HashMap<String, HashMap<String, bool>>,
}

fn snapshot_key(scope: &Scope) -> String {
    serde_json::to_string(&[&scope.account, &scope.user]).expect("navigation identity serializes")
}

fn customization(atoms: &Value, scope: Option<&Scope>) -> SidebarLayout {
    if let Some(scope) = scope
        && let Some(snapshot) = atoms[SNAPSHOTS].get(snapshot_key(scope))
        && !snapshot.is_null()
    {
        return serde_json::from_value(snapshot.clone()).unwrap_or_default();
    }
    let Ok(mut inline) = serde_json::from_value::<Customization>(atoms[CUSTOMIZATION].clone())
    else {
        return SidebarLayout::default();
    };
    if inline.version != 2 {
        return SidebarLayout::default();
    }
    let account = scope.map_or("anonymous", |scope| scope.account.as_str());
    SidebarLayout {
        order: inline
            .order_by_account_id
            .remove(account)
            .unwrap_or_default(),
        pin_overrides: inline
            .visibility_by_account_id
            .remove(account)
            .unwrap_or_default(),
    }
}

pub(crate) fn edit_customization(atoms: &mut Value, params: &Value) -> Result<Value> {
    let scope: Option<Scope> = serde_json::from_value(params["scope"].clone())?;
    let edit: SidebarEdit = serde_json::from_value(params["edit"].clone())?;
    let mut layout = customization(atoms, scope.as_ref());
    layout.edit(edit);
    if atoms.is_null() {
        *atoms = json!({});
    }
    ensure!(
        atoms.is_object(),
        "persisted navigation state is not an object"
    );
    if let Some(scope) = scope {
        let snapshots = &mut atoms[SNAPSHOTS];
        if snapshots.is_null() {
            *snapshots = json!({});
        }
        ensure!(snapshots.is_object(), "sidebar snapshots are not an object");
        snapshots[snapshot_key(&scope)] = serde_json::to_value(&layout)?;
    } else {
        let inline = &mut atoms[CUSTOMIZATION];
        if inline.is_null() {
            *inline = json!({"version": 2});
        }
        ensure!(
            inline["version"] == 2,
            "invalid inline sidebar customization version"
        );
        for (key, value) in [
            ("orderByAccountId", json!(layout.order)),
            ("visibilityByAccountId", json!(layout.pin_overrides)),
        ] {
            let entries = &mut inline[key];
            if entries.is_null() {
                *entries = json!({});
            }
            ensure!(entries.is_object(), "invalid inline sidebar customization");
            entries["anonymous"] = value;
        }
    }
    Ok(serde_json::to_value(layout)?)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CachedEntrypoint {
    tool_name: String,
    #[serde(default)]
    title: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CachedServer {
    server: String,
    plugin_id: Option<String>,
    tools: Vec<Value>,
    entrypoints: Vec<CachedEntrypoint>,
}

struct Persisted {
    scope: Option<Scope>,
    layout: Arc<SidebarLayout>,
    seen: HashSet<String>,
    cached: Option<Vec<CachedServer>>,
}

fn persisted(host: &dyn Host, authenticated: bool) -> Result<Persisted> {
    let scope = scope(host.identity())?;
    ensure!(
        !authenticated || scope.is_some(),
        "authenticated navigation identity is unavailable"
    );
    let request = Request::post(
        "get-global-state",
        Some(json!({"key": "electron-persisted-atom-state"})),
    );
    let mut body = json_body(&host.fetch(&request)?)?;
    let mut atoms = body
        .get_mut("value")
        .context("missing persisted navigation state")?
        .take();
    ensure!(
        atoms.is_null() || atoms.is_object(),
        "persisted navigation state is not an object"
    );
    let account = scope
        .as_ref()
        .map_or("anonymous", |scope| scope.account.as_str());
    let layout = customization(&atoms, scope.as_ref());
    let seen = match atoms
        .get_mut(SEEN)
        .map(Value::take)
        .filter(|value| !value.is_null())
    {
        Some(value) => {
            let mut accounts: HashMap<String, HashSet<String>> =
                serde_json::from_value(value).context("invalid seen-destination state")?;
            accounts.remove(account).unwrap_or_default()
        }
        None => HashSet::new(),
    };
    let cached = scope.as_ref().and_then(|scope| {
        let key = serde_json::to_string(&[scope.user.as_str(), scope.account.as_str(), "local"])
            .expect("navigation identity serializes");
        atoms
            .get_mut(CACHE)?
            .get_mut(&key)
            .map(Value::take)
            .and_then(|value| serde_json::from_value(value).ok())
    });
    Ok(Persisted {
        scope,
        layout: Arc::new(layout),
        seen,
        cached,
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Server {
    name: String,
    plugin_id: Option<String>,
    tools: serde_json::Map<String, Value>,
    tools_error: Option<Value>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Catalog {
    data: Vec<Server>,
    next_cursor: Option<String>,
    coverage: Option<HashSet<String>>,
}

async fn catalog(bridge: &Bridge) -> Result<Catalog> {
    let request = |cursor: Option<&str>| json!({"cursor": cursor, "detail": "toolsAndAuthOnly", "limit": 100});
    let mut catalog: Catalog = bridge
        .request("mcpServerStatus/list", request(None))
        .await?;
    let mut cursors = HashSet::new();
    while let Some(cursor) = catalog.next_cursor.take() {
        let params = request(Some(&cursor));
        ensure!(cursors.insert(cursor), "MCP catalog repeated its cursor");
        let page: Catalog = bridge.request("mcpServerStatus/list", params).await?;
        catalog.data.extend(page.data);
        catalog.next_cursor = page.next_cursor;
        catalog.coverage = None;
    }
    Ok(catalog)
}

struct Destination {
    id: SharedString,
    legacy_id: Option<SharedString>,
    visible_by_default: bool,
    label: SharedString,
    server: SharedString,
    tool: SharedString,
    resource_uri: SharedString,
    connector_id: Option<SharedString>,
    is_mcp: bool,
}

fn resource_uri(meta: &Value) -> Option<&str> {
    if meta.get("ui").is_some_and(|value| !value.is_object()) {
        return None;
    }
    let resources = [
        meta.get("ui").and_then(|ui| ui.get("resourceUri")),
        meta.get("ui/resourceUri"),
    ];
    if resources.iter().flatten().any(|value| !value.is_string()) {
        return None;
    }
    let template = meta.get("openai/outputTemplate");
    if template.is_some_and(|value| !value.is_null() && !value.is_string()) {
        return None;
    }
    resources
        .into_iter()
        .flatten()
        .find_map(Value::as_str)
        .or_else(|| template.and_then(Value::as_str))
}

fn connector_action(meta: &Value) -> Option<(&str, &str)> {
    let uri = meta["_codex_apps"]["resource_uri"].as_str()?;
    let mut parts = uri.split('/');
    let empty = parts.next()?;
    let connector = parts.next()?;
    let target = parts.next()?;
    let action = parts.next()?;
    (empty.is_empty()
        && !connector.is_empty()
        && !target.is_empty()
        && !action.is_empty()
        && parts.next().is_none())
    .then_some((connector, action))
}

fn destination_label(
    server: &str,
    name: &str,
    tool: &Value,
    cached_title: Option<&str>,
) -> SharedString {
    cached_title
        .or_else(|| tool["title"].as_str())
        .or_else(|| tool["_meta"]["connector_name"].as_str())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(if name.is_empty() { server } else { name })
        .to_owned()
        .into()
}

fn destination(server: &str, tool: &Value, cached_title: Option<&str>) -> Option<Destination> {
    let name = tool["name"].as_str()?;
    let meta = &tool["_meta"];
    let uri = resource_uri(meta)?;
    if !uri.starts_with("ui://")
        || !meta["openai/ui"]["entrypoints"]
            .as_array()?
            .iter()
            .any(|entry| entry["type"] == "global")
    {
        return None;
    }
    let connector_id = meta
        .get("connectorId")
        .or_else(|| meta.get("connector_id"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .map(|id| SharedString::from(id.to_owned()));
    let connector = if server == "codex_apps" {
        connector_id.as_deref().unwrap_or(server)
    } else {
        server
    };
    let (canonical_connector, action) = if server == "codex_apps" {
        connector_action(meta).unwrap_or((connector, name))
    } else {
        (connector, name)
    };
    if ui::RAIL_DESTINATIONS.iter().any(|entry| {
        entry.mcp_entrypoints.contains(&(server, name))
            || entry
                .mcp_entrypoints
                .contains(&(canonical_connector, action))
    }) {
        return None;
    }
    Some(Destination {
        legacy_id: ((canonical_connector, action) != (connector, name))
            .then(|| destination_id(connector, name)),
        id: destination_id(canonical_connector, action),
        visible_by_default: server == "code-review",
        label: destination_label(server, name, tool, cached_title),
        server: server.to_owned().into(),
        tool: name.to_owned().into(),
        resource_uri: uri.to_owned().into(),
        connector_id,
        is_mcp: true,
    })
}

fn destination_id(connector: &str, action: &str) -> SharedString {
    let mut bytes = Vec::with_capacity(
        connector.len() + action.len() + b"mcp:[\"mcp-global\",\"\",\"\",\"global\"]".len(),
    );
    bytes.extend_from_slice(b"mcp:");
    serde_json::to_writer(&mut bytes, &["mcp-global", connector, action, "global"])
        .expect("destination identity serializes");
    String::from_utf8(bytes).expect("JSON is UTF-8").into()
}

fn append_cached(destinations: &mut Vec<Destination>, server: &CachedServer) {
    for tool in &server.tools {
        if let Some(entry) = server
            .entrypoints
            .iter()
            .find(|entry| tool["name"] == entry.tool_name)
            && let Some(destination) = destination(&server.server, tool, entry.title.as_deref())
        {
            destinations.push(destination);
        }
    }
}

fn append_server(
    destinations: &mut Vec<Destination>,
    server: &Server,
    cached: Option<&[CachedServer]>,
) {
    if server.tools_error.is_some()
        && let Some(cached) = cached
    {
        for saved in cached
            .iter()
            .filter(|saved| saved.server == server.name && saved.plugin_id == server.plugin_id)
        {
            append_cached(destinations, saved);
        }
        return;
    }
    destinations.extend(
        server
            .tools
            .values()
            .filter_map(|tool| destination(&server.name, tool, None)),
    );
}

fn eligible(catalog: Option<&Catalog>, cached: Option<&[CachedServer]>) -> Vec<Destination> {
    let mut destinations: Vec<_> = ui::RAIL_DESTINATIONS
        .iter()
        .filter(|entry| entry.id != ui::SECURITY_CLOUD_DESTINATION)
        .map(|entry| Destination {
            id: entry.id.into(),
            legacy_id: None,
            visible_by_default: entry.pinned_by_default,
            label: entry.label.into(),
            server: SharedString::default(),
            tool: SharedString::default(),
            resource_uri: SharedString::default(),
            connector_id: None,
            is_mcp: false,
        })
        .collect();
    if let Some(catalog) = catalog {
        for server in &catalog.data {
            append_server(&mut destinations, server, cached);
        }
    }
    if let Some(cached) = cached {
        for server in cached.iter().filter(|server| {
            catalog.is_none_or(|catalog| {
                catalog
                    .coverage
                    .as_ref()
                    .is_some_and(|coverage| !coverage.contains(&server.server))
            })
        }) {
            append_cached(&mut destinations, server);
        }
    }
    let mut ids = HashSet::new();
    destinations.retain(|destination| ids.insert(destination.id.clone()));
    destinations
}

fn pinned(
    destinations: &[Destination],
    overrides: &HashMap<String, bool>,
) -> HashSet<SharedString> {
    let mut pins = HashSet::new();
    for destination in destinations {
        let value = overrides.get(destination.id.as_ref()).or_else(|| {
            destination
                .legacy_id
                .as_ref()
                .and_then(|id| overrides.get(id.as_ref()))
        });
        if value == Some(&true) {
            pins.insert(destination.id.clone());
        }
    }
    for destination in destinations {
        if pins.len() >= 8 {
            break;
        }
        let overridden = overrides.contains_key(destination.id.as_ref())
            || destination
                .legacy_id
                .as_ref()
                .is_some_and(|id| overrides.contains_key(id.as_ref()));
        if destination.visible_by_default && !overridden {
            pins.insert(destination.id.clone());
        }
    }
    pins
}

fn mcp_destinations(
    destinations: &[Destination],
    persisted: &Persisted,
) -> Arc<[ui::McpDestination]> {
    let pins = pinned(destinations, &persisted.layout.pin_overrides);
    destinations
        .iter()
        .filter(|destination| {
            destination.is_mcp
                && !pins.contains(&destination.id)
                && destination.id != ui::SECURITY_CLOUD_DESTINATION
        })
        .map(|destination| ui::McpDestination {
            id: destination.id.clone(),
            label: destination.label.clone(),
            server: destination.server.clone(),
            tool: destination.tool.clone(),
            resource_uri: destination.resource_uri.clone(),
            connector_id: destination.connector_id.clone(),
            unread: !persisted.seen.contains(destination.id.as_ref()),
        })
        .collect()
}

pub(crate) fn mark_destination_seen(atoms: &mut Value, params: &Value) -> Result<()> {
    let scope: Option<Scope> = serde_json::from_value(params["scope"].clone())?;
    let id = params["id"]
        .as_str()
        .context("missing destination id")?
        .to_owned();
    let account = scope
        .as_ref()
        .map_or("anonymous", |scope| scope.account.as_str());
    if atoms.is_null() {
        *atoms = json!({});
    }
    ensure!(
        atoms.is_object(),
        "persisted navigation state is not an object"
    );
    let seen = &mut atoms[SEEN];
    if seen.is_null() {
        *seen = json!({});
    }
    ensure!(seen.is_object(), "seen-destination state is not an object");
    let entries = &mut seen[account];
    if entries.is_null() {
        *entries = json!([]);
    }
    let list = entries
        .as_array_mut()
        .context("account seen-destination state is not an array")?;
    if !list.iter().any(|entry| entry.as_str() == Some(&id)) {
        list.push(Value::String(id));
    }
    Ok(())
}

fn unread(destinations: Vec<Destination>, persisted: &Persisted) -> Arc<[SharedString]> {
    let pins = pinned(&destinations, &persisted.layout.pin_overrides);
    destinations
        .into_iter()
        .filter(|destination| {
            !pins.contains(&destination.id)
                && destination.id.starts_with("mcp:")
                && !persisted.seen.contains(destination.id.as_ref())
        })
        .map(|destination| destination.id)
        .collect()
}

#[cfg(test)]
fn security_cloud_id() -> SharedString {
    ui::SECURITY_CLOUD_DESTINATION.into()
}

impl Root {
    /// Whether a navigation destinations read is in flight; `pub` for the parity tests.
    pub fn destinations_loading(&self) -> bool {
        self.destination_load.is_some()
    }

    /// Sets the Explore dot's unseen destinations; `pub` for the parity tests.
    pub fn set_unread_destinations(
        &mut self,
        unread: Option<Arc<[SharedString]>>,
        cx: &mut Context<Self>,
    ) {
        self.unread_destinations = unread.clone();
        for shell in std::iter::once(&self.shell).chain(self.page.iter()) {
            shell.update(cx, |shell, cx| {
                shell.unread_destinations = unread.clone();
                cx.notify();
            });
        }
    }

    pub fn set_mcp_destinations(
        &mut self,
        destinations: Arc<[ui::McpDestination]>,
        cx: &mut Context<Self>,
    ) {
        self.mcp_destinations = destinations.clone();
        for shell in std::iter::once(&self.shell).chain(self.page.iter()) {
            shell.update(cx, |shell, cx| {
                shell.mcp_destinations = destinations.clone();
                cx.notify();
            });
        }
    }

    pub(crate) fn open_mcp_destination(
        &mut self,
        destination: ui::McpDestination,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let updated: Arc<[ui::McpDestination]> = self
            .mcp_destinations
            .iter()
            .map(|entry| {
                if entry.id == destination.id {
                    ui::McpDestination {
                        unread: false,
                        ..entry.clone()
                    }
                } else {
                    entry.clone()
                }
            })
            .collect();
        self.set_mcp_destinations(updated, cx);
        if let Some(unread) = self.unread_destinations.clone() {
            let remaining: Arc<[SharedString]> = unread
                .iter()
                .filter(|id| id.as_ref() != destination.id.as_ref())
                .cloned()
                .collect();
            self.set_unread_destinations(Some(remaining), cx);
        }
        if let Some(expected_scope) = self.sidebar_scope.clone() {
            let host = self.host.clone();
            let id = destination.id.to_string();
            cx.background_spawn(async move {
                if scope(host.identity()).ok() != Some(expected_scope.clone()) {
                    return;
                }
                let request = Request::post(
                    "sidebar-more-menu-mark-seen",
                    Some(json!({"scope": expected_scope, "id": id})),
                );
                let _ = host.fetch(&request);
            })
            .detach();
        }
        #[cfg(target_os = "macos")]
        {
            let Some(thread) = crate::native_menus::active_thread(self, cx).cloned() else {
                self.toast(
                    ui::toast::Toast::info("Open a thread to launch connected apps"),
                    cx,
                );
                return;
            };
            let Some(key) =
                thread.update(cx, |view, cx| view.open_mcp_destination(&destination, cx))
            else {
                self.toast(
                    ui::toast::Toast::danger(format!("Could not open {}", destination.label)),
                    cx,
                );
                return;
            };
            self.set_side(crate::SidePanel::McpApp(key), window, cx);
            return;
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = window;
            self.toast(
                ui::toast::Toast::info(format!("Opened {}", destination.label)),
                cx,
            );
        }
    }

    fn set_sidebar_layout(&mut self, layout: Arc<SidebarLayout>, cx: &mut Context<Self>) {
        self.sidebar_layout = layout.clone();
        for shell in std::iter::once(&self.shell).chain(self.page.iter()) {
            shell.update(cx, |shell, cx| {
                shell.sidebar_layout = layout.clone();
                cx.notify();
            });
        }
    }

    pub(crate) fn reset_sidebar_layout(&mut self, cx: &mut Context<Self>) {
        self.sidebar_scope = None;
        self.sidebar_save = None;
        self.set_sidebar_layout(Arc::default(), cx);
        self.set_mcp_destinations(Arc::from([]), cx);
        self.set_security_cloud(false, cx);
    }

    pub(crate) fn edit_sidebar(&mut self, edit: SidebarEdit, cx: &mut Context<Self>) {
        let Some(expected_scope) = self.sidebar_scope.clone() else {
            return;
        };
        if self.sidebar_save.is_some() {
            return;
        }
        self.destination_load = None;
        let host = self.host.clone();
        let write = cx.background_spawn(async move {
            ensure!(
                scope(host.identity())? == expected_scope,
                "navigation account changed before saving"
            );
            let request = Request::post(
                "sidebar-customization-save",
                Some(json!({"scope": expected_scope, "edit": edit})),
            );
            let value = json_body(&host.fetch(&request)?)?;
            Ok::<SidebarLayout, anyhow::Error>(serde_json::from_value(value)?)
        });
        self.sidebar_save = Some(cx.spawn(async move |this, cx| {
            let result = write.await;
            this.update(cx, |this, cx| {
                this.sidebar_save = None;
                match result {
                    Ok(layout) => {
                        this.set_sidebar_layout(Arc::new(layout), cx);
                        this.load_destinations(cx);
                    }
                    Err(error) => {
                        eprintln!("codex-gpui: cannot save sidebar customization: {error:#}");
                        this.toast(
                            ui::toast::Toast::danger("Could not save sidebar customization"),
                            cx,
                        );
                    }
                }
            })
            .ok();
        }));
    }
    pub(crate) fn set_security_cloud(&mut self, available: bool, cx: &mut Context<Self>) {
        self.security_cloud = available;
        for shell in std::iter::once(&self.shell).chain(self.page.iter()) {
            shell.update(cx, |shell, cx| {
                shell.security_cloud_available = available;
                cx.notify();
            });
        }
    }

    pub(crate) fn load_destinations(&mut self, cx: &mut Context<Self>) {
        if self.sidebar_save.is_some() {
            return;
        }
        self.destination_load = None;
        self.set_unread_destinations(None, cx);
        let host = self.host.clone();
        let authenticated = self.chatgpt_account;
        let read = cx.background_spawn(async move { persisted(host.as_ref(), authenticated) });
        let host = self.host.clone();
        let bridge = self.bridge.clone();
        self.destination_load = Some(cx.spawn(async move |this, cx| {
            let result: Result<_> = async {
                let persisted = read.await?;
                let current = {
                    let host = host.clone();
                    cx.background_spawn(async move { scope(host.identity()) })
                        .await?
                };
                ensure!(
                    current == persisted.scope,
                    "navigation account changed during the read"
                );
                this.update(cx, |this, cx| {
                    this.sidebar_scope = Some(current);
                    this.set_sidebar_layout(persisted.layout.clone(), cx);
                })?;
                let catalog = match catalog(&bridge).await {
                    Ok(catalog) => Some(catalog),
                    Err(error) => {
                        eprintln!("codex-gpui: cannot read the MCP catalog: {error:#}");
                        None
                    }
                };
                let current = cx
                    .background_spawn(async move { scope(host.identity()) })
                    .await?;
                ensure!(
                    current == persisted.scope,
                    "navigation account changed during the read"
                );
                let destinations = eligible(catalog.as_ref(), persisted.cached.as_deref());
                let security_cloud = destinations
                    .iter()
                    .any(|destination| destination.id == ui::SECURITY_CLOUD_DESTINATION);
                let mcp = if catalog.is_some() || persisted.cached.is_some() {
                    mcp_destinations(&destinations, &persisted)
                } else {
                    Arc::from([])
                };
                let unread = (catalog.is_some() || persisted.cached.is_some())
                    .then(|| unread(destinations, &persisted));
                Ok((unread, mcp, security_cloud))
            }
            .await;
            this.update(cx, |this, cx| {
                this.destination_load = None;
                match result {
                    Ok((unread, mcp, security_cloud)) => {
                        this.set_unread_destinations(unread, cx);
                        this.set_mcp_destinations(mcp, cx);
                        this.set_security_cloud(security_cloud, cx);
                    }
                    Err(error) => {
                        eprintln!("codex-gpui: cannot read navigation destinations: {error:#}")
                    }
                }
            })
            .ok();
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::LocalHost;

    fn tool(name: &str) -> Value {
        json!({
            "name": name,
            "_meta": {
                "ui": {"resourceUri": "ui://notes/app"},
                "openai/ui": {"entrypoints": [{"type": "global"}]}
            }
        })
    }

    fn empty_state() -> Persisted {
        Persisted {
            scope: None,
            layout: Arc::default(),
            seen: HashSet::new(),
            cached: None,
        }
    }

    #[test]
    fn sidebar_edits_change_only_the_matching_account_and_user() -> Result<()> {
        let scope = Scope {
            account: "account".into(),
            user: "current".into(),
        };
        let other = Scope {
            account: "account".into(),
            user: "other".into(),
        };
        let other_key = snapshot_key(&other);
        let mut atoms = json!({
            SNAPSHOTS: { (other_key): { "order": ["builtin:sites"], "pinOverrides": {} } },
            "untouched": true,
        });
        edit_customization(
            &mut atoms,
            &json!({
                "scope": scope,
                "edit": SidebarEdit::Pin("builtin:sites".into(), false),
            }),
        )?;
        let current = customization(&atoms, Some(&scope));
        assert_eq!(current.pin_overrides.get("builtin:sites"), Some(&false));
        assert_eq!(customization(&atoms, Some(&other)).order, ["builtin:sites"]);
        assert_eq!(atoms["untouched"], true);
        Ok(())
    }

    #[test]
    fn pinned_and_unpinned_destinations_follow_canonical_overrides() {
        let mut tool = tool("notes.open");
        tool["_meta"]["connector_id"] = json!("connector_notes");
        tool["_meta"]["_codex_apps"] = json!({"resource_uri": "/connector_notes/link_a/open"});
        let destination = destination("codex_apps", &tool, None).unwrap();
        let canonical = "mcp:[\"mcp-global\",\"connector_notes\",\"open\",\"global\"]";
        let legacy = "mcp:[\"mcp-global\",\"connector_notes\",\"notes.open\",\"global\"]";
        assert_eq!(destination.id.as_ref(), canonical);
        assert_eq!(destination.legacy_id.as_deref(), Some(legacy));
        let destinations = vec![destination];
        let mut overrides = HashMap::new();
        overrides.insert(legacy.into(), true);
        assert!(pinned(&destinations, &overrides).contains(canonical));
        overrides.insert(canonical.into(), false);
        assert!(!pinned(&destinations, &overrides).contains(canonical));
        let state = Persisted {
            layout: Arc::new(SidebarLayout {
                pin_overrides: overrides,
                ..SidebarLayout::default()
            }),
            ..empty_state()
        };
        assert_eq!(
            unread(destinations, &state).as_ref(),
            &[SharedString::from(canonical)]
        );
    }

    /// The recorded `codex_security_cloud.open_defense_factory` tool is the Explore entry.
    #[test]
    fn recorded_security_cloud_tool_is_the_explore_entry() {
        let readback = include_str!("../../../fixtures/readback.jsonl");
        let catalog: Value = serde_json::from_str(readback.lines().nth(42).unwrap()).unwrap();
        let tool = &catalog["msg"]["result"]["data"]
            .as_array()
            .unwrap()
            .iter()
            .find(|server| server["name"] == "codex_apps")
            .unwrap()["tools"]["codex_security_cloud.open_defense_factory"];
        let destination = destination("codex_apps", tool, None).unwrap();
        assert_eq!(destination.id, security_cloud_id());
    }

    #[test]
    fn seen_destinations_do_not_light_explore() {
        let mut state = empty_state();
        let entry = destination("notes", &tool("open"), None).unwrap();
        let id = entry.id.clone();
        assert_eq!(
            unread(vec![entry], &state).as_ref(),
            std::slice::from_ref(&id)
        );
        state.seen.insert(id.to_string());
        assert!(
            unread(
                vec![destination("notes", &tool("open"), None).unwrap()],
                &state
            )
            .is_empty()
        );
    }

    struct ScopedHost {
        local: LocalHost,
        account: String,
        user: String,
    }

    impl Host for ScopedHost {
        fn fetch(&self, request: &Request) -> Result<Value> {
            self.local.fetch(request)
        }
        fn identity(&self) -> Option<Identity> {
            Some(Identity {
                account_id: self.account.clone(),
                user_id: self.user.clone(),
                device_id: "test".into(),
            })
        }
    }

    #[test]
    fn cached_destinations_and_seen_state_remain_account_separated() -> Result<()> {
        let home = tempfile::tempdir()?;
        let cache = |name: &str| {
            json!([{
                "server": "notes", "pluginId": null, "pluginVersion": null, "httpOrigin": null,
                "tools": [tool(name)],
                "entrypoints": [{"toolName": name, "title": "Notes", "icon": null}]
            }])
        };
        let a = "mcp:[\"mcp-global\",\"notes\",\"a\",\"global\"]";
        let b = "mcp:[\"mcp-global\",\"notes\",\"b\",\"global\"]";
        let atoms = json!({
            (CUSTOMIZATION): {"version": 2, "orderByAccountId": {}, "visibilityByAccountId": {
                "account-a": {(b): true}, "account-b": {(a): true}
            }},
            (SEEN): {"account-a": [a]},
            (CACHE): {
                "[\"user-a\",\"account-a\",\"local\"]": cache("a"),
                "[\"user-b\",\"account-b\",\"local\"]": cache("b")
            }
        });
        std::fs::write(
            home.path().join(".codex-global-state.json"),
            json!({"electron-persisted-atom-state": atoms}).to_string(),
        )?;
        let read = |account: &str, user: &str| {
            persisted(
                &ScopedHost {
                    local: LocalHost::new(home.path()),
                    account: account.into(),
                    user: user.into(),
                },
                true,
            )
        };
        let state_a = read("account-a", "user-a")?;
        assert!(unread(eligible(None, state_a.cached.as_deref()), &state_a).is_empty());
        let state_b = read("account-b", "user-b")?;
        assert_eq!(
            unread(eligible(None, state_b.cached.as_deref()), &state_b).as_ref(),
            &[SharedString::from(b)]
        );
        let wrong_user = read("account-a", "user-b")?;
        assert!(unread(eligible(None, wrong_user.cached.as_deref()), &wrong_user).is_empty());
        Ok(())
    }

    #[test]
    fn a_complete_catalog_drops_removed_cached_destinations() {
        let cached: Vec<CachedServer> = serde_json::from_value(json!([{
            "server": "notes", "pluginId": null, "tools": [tool("old")],
            "entrypoints": [{"toolName": "old", "title": "Notes", "icon": null}]
        }]))
        .unwrap();
        let state = empty_state();
        assert_eq!(
            unread(eligible(None, Some(&cached)), &state).as_ref(),
            &[SharedString::from(
                "mcp:[\"mcp-global\",\"notes\",\"old\",\"global\"]"
            )]
        );
        let catalog = Catalog {
            data: Vec::new(),
            next_cursor: None,
            coverage: None,
        };
        assert!(unread(eligible(Some(&catalog), Some(&cached)), &state).is_empty());
    }

    #[test]
    fn only_valid_global_ui_tools_become_destinations() {
        let mut candidate = tool("open");
        candidate["_meta"]["openai/ui"]["entrypoints"] = json!([{"type": "thread"}]);
        assert!(destination("notes", &candidate, None).is_none());
        candidate["_meta"]["openai/ui"]["entrypoints"] = json!([{"type": "global"}]);
        candidate["_meta"]["ui"]["resourceUri"] = json!("https://example.com/app");
        assert!(destination("notes", &candidate, None).is_none());
        candidate["_meta"]["ui"]["resourceUri"] = Value::Null;
        candidate["_meta"]["openai/outputTemplate"] = json!("ui://notes/app");
        assert!(destination("notes", &candidate, None).is_none());
        candidate["_meta"]["ui"]
            .as_object_mut()
            .unwrap()
            .remove("resourceUri");
        assert_eq!(
            destination("notes", &candidate, None).unwrap().id.as_ref(),
            "mcp:[\"mcp-global\",\"notes\",\"open\",\"global\"]"
        );
        candidate["_meta"]["ui"] = json!(42);
        assert!(destination("notes", &candidate, None).is_none());
    }

    #[test]
    fn partial_catalog_does_not_reuse_a_different_plugin_or_removed_server() {
        let saved = |server: &str, plugin: Option<&str>| {
            json!({
                "server": server, "pluginId": plugin, "tools": [tool("open")],
                "entrypoints": [{"toolName": "open", "title": server, "icon": null}]
            })
        };
        let cached: Vec<CachedServer> = serde_json::from_value(json!([
            saved("notes", Some("old-plugin")),
            saved("calendar", None),
            saved("removed", None)
        ]))
        .unwrap();
        let mut catalog: Catalog = serde_json::from_value(json!({
            "data": [
                {"name": "notes", "pluginId": "new-plugin", "tools": {}, "toolsError": "unavailable"},
                {"name": "removed", "pluginId": null, "tools": {}, "toolsError": null}
            ],
            "coverage": ["notes", "removed"], "nextCursor": null
        })).unwrap();
        assert_eq!(
            unread(eligible(Some(&catalog), Some(&cached)), &empty_state()).as_ref(),
            &[SharedString::from(
                "mcp:[\"mcp-global\",\"calendar\",\"open\",\"global\"]"
            )]
        );
        catalog.data[0].plugin_id = Some("old-plugin".into());
        assert_eq!(
            unread(eligible(Some(&catalog), Some(&cached)), &empty_state()).as_ref(),
            &[
                SharedString::from("mcp:[\"mcp-global\",\"notes\",\"open\",\"global\"]"),
                SharedString::from("mcp:[\"mcp-global\",\"calendar\",\"open\",\"global\"]"),
            ]
        );
    }

    #[test]
    fn default_pins_fill_eight_slots_without_overriding_explicit_choices() {
        let destinations: Vec<_> = (0..10)
            .map(|index| Destination {
                id: format!("destination-{index}").into(),
                legacy_id: None,
                visible_by_default: true,
                label: format!("Destination {index}").into(),
                server: SharedString::default(),
                tool: SharedString::default(),
                resource_uri: SharedString::default(),
                connector_id: None,
                is_mcp: false,
            })
            .collect();
        let overrides = HashMap::from([
            ("destination-0".into(), false),
            ("destination-9".into(), true),
        ]);
        let expected: HashSet<SharedString> = (1..8)
            .chain(std::iter::once(9))
            .map(|index| format!("destination-{index}").into())
            .collect();
        assert_eq!(pinned(&destinations, &overrides), expected);
    }

    #[test]
    fn native_routes_do_not_create_duplicate_unseen_mcp_destinations() {
        assert!(destination("code-review", &tool("pull_requests.open"), None).is_none());
        let mut connector = tool("review.pull_requests.open");
        connector["_meta"]["connector_id"] = json!("connector_openai_code_review");
        connector["_meta"]["_codex_apps"] = json!({
            "resource_uri": "/connector_openai_code_review/link/pull_requests.open"
        });
        assert!(destination("codex_apps", &connector, None).is_none());
        assert!(destination("notes", &tool("open"), None).is_some());
    }

    #[test]
    fn signed_in_snapshot_pins_are_scoped_and_precede_legacy_state() -> Result<()> {
        let home = tempfile::tempdir()?;
        let id = "mcp:[\"mcp-global\",\"notes\",\"open\",\"global\"]";
        let key = "[\"account-a\",\"user-a\"]";
        let mut atoms = json!({
            (SNAPSHOTS): {
                (key): {"order": [], "pinOverrides": {(id): true}}
            }
        });
        let save = |atoms: &Value| {
            std::fs::write(
                home.path().join(".codex-global-state.json"),
                json!({"electron-persisted-atom-state": atoms}).to_string(),
            )
        };
        let read = |account: &str, user: &str| -> Result<Arc<[SharedString]>> {
            let state = persisted(
                &ScopedHost {
                    local: LocalHost::new(home.path()),
                    account: account.into(),
                    user: user.into(),
                },
                true,
            )?;
            Ok(unread(
                vec![destination("notes", &tool("open"), None).unwrap()],
                &state,
            ))
        };
        save(&atoms)?;
        assert!(read("account-a", "user-a")?.is_empty());
        assert_eq!(
            read("account-b", "user-a")?.as_ref(),
            &[SharedString::from(id)]
        );
        atoms[SNAPSHOTS][key]["pinOverrides"][id] = json!(false);
        atoms[CUSTOMIZATION] = json!({
            "version": 2, "orderByAccountId": {},
            "visibilityByAccountId": {"account-a": {(id): true}}
        });
        save(&atoms)?;
        assert_eq!(
            read("account-a", "user-a")?.as_ref(),
            &[SharedString::from(id)]
        );
        assert!(read("account-a", "user-b")?.is_empty());
        atoms[SNAPSHOTS][key]["pinOverrides"] = json!({});
        save(&atoms)?;
        assert_eq!(
            read("account-a", "user-a")?.as_ref(),
            &[SharedString::from(id)]
        );
        Ok(())
    }

    #[test]
    fn mcp_destinations_list_unpinned_items_with_labels_and_unread_state() {
        let mut linear = tool("open");
        linear["title"] = json!("Linear");
        let mut notion = tool("open");
        notion["_meta"]["connector_id"] = json!("notion");
        notion["_meta"]["connector_name"] = json!("Notion");
        let mut pinned_tool = tool("open");
        pinned_tool["title"] = json!("GitHub");

        let destinations = vec![
            destination("linear", &linear, None).unwrap(),
            destination("codex_apps", &notion, None).unwrap(),
            destination("github", &pinned_tool, None).unwrap(),
        ];
        let mut seen = HashSet::new();
        seen.insert("mcp:[\"mcp-global\",\"notion\",\"open\",\"global\"]".into());
        let mut pin_overrides = HashMap::new();
        pin_overrides.insert(
            "mcp:[\"mcp-global\",\"github\",\"open\",\"global\"]".into(),
            true,
        );
        let state = Persisted {
            scope: None,
            layout: Arc::new(SidebarLayout {
                pin_overrides,
                ..SidebarLayout::default()
            }),
            seen,
            cached: None,
        };

        let listed = mcp_destinations(&destinations, &state);
        assert_eq!(listed.len(), 2);
        assert_eq!(listed[0].label.as_ref(), "Linear");
        assert!(listed[0].unread);
        assert_eq!(listed[0].connector_id, None);
        assert_eq!(listed[1].label.as_ref(), "Notion");
        assert!(!listed[1].unread);
        assert_eq!(listed[1].connector_id.as_deref(), Some("notion"));
    }

    #[test]
    fn connector_id_propagates_from_camel_or_snake_case_metadata() {
        let mut camel = tool("open");
        camel["_meta"]["connectorId"] = json!("  connector_camel  ");
        assert_eq!(
            destination("codex_apps", &camel, None)
                .unwrap()
                .connector_id
                .as_deref(),
            Some("connector_camel")
        );
        let mut snake = tool("open");
        snake["_meta"]["connector_id"] = json!("connector_snake");
        assert_eq!(
            destination("codex_apps", &snake, None)
                .unwrap()
                .connector_id
                .as_deref(),
            Some("connector_snake")
        );
        let mut blank = tool("open");
        blank["_meta"]["connector_id"] = json!("   ");
        assert_eq!(
            destination("codex_apps", &blank, None)
                .unwrap()
                .connector_id,
            None
        );
    }

    #[test]
    fn mark_destination_seen_persists_once_per_account() -> Result<()> {
        let scope = Scope {
            account: "account-a".into(),
            user: "user-a".into(),
        };
        let id = "mcp:[\"mcp-global\",\"linear\",\"open\",\"global\"]";
        let mut atoms = json!({});
        let params = json!({"scope": scope, "id": id});
        mark_destination_seen(&mut atoms, &params)?;
        mark_destination_seen(&mut atoms, &params)?;
        assert_eq!(atoms[SEEN]["account-a"], json!([id]));
        assert!(atoms[SEEN]["account-b"].is_null());
        Ok(())
    }

    #[test]
    fn destination_label_follows_title_priority() {
        let mut item = tool("open");
        assert_eq!(
            destination_label("linear", "open", &item, None).as_ref(),
            "open"
        );
        item["_meta"]["connector_name"] = json!("Linear Connector");
        assert_eq!(
            destination_label("linear", "open", &item, None).as_ref(),
            "Linear Connector"
        );
        item["title"] = json!("Linear");
        assert_eq!(
            destination_label("linear", "open", &item, None).as_ref(),
            "Linear"
        );
        assert_eq!(
            destination_label("linear", "open", &item, Some("Linear Cached")).as_ref(),
            "Linear Cached"
        );
    }
}
