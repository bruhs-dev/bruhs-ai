use bruhs_device::DeviceStore;
use bruhs_mobile_client::{
    client::HostClient,
    host::{Authority, Host},
    transport::{HttpsTransport, Transport},
    vault::{Appearance, Vault},
    FailureKind,
};
use bruhs_models::mobile::{MobileDevice, MobileScope};
use bruhs_peel::companion::pages::{Connection, Data, Request};
use bruhs_peel::companion::paired::{Catalog, Computer, Failure};
use std::sync::Arc;
use std::{
    collections::BTreeSet,
    time::{SystemTime, UNIX_EPOCH},
};

#[cfg(test)]
mod command_tests;
#[cfg(any(feature = "peel-actions", test))]
mod commands;
#[cfg(any(feature = "peel-actions", test))]
mod console;
#[cfg(any(all(feature = "peel-actions", target_os = "ios"), test))]
mod files;
#[cfg(any(feature = "peel-actions", test))]
mod outbox;
#[cfg(feature = "peel-actions")]
mod removal;
#[cfg(feature = "peel-actions")]
pub(super) mod tasks;
mod terminal;
mod thread;

pub(super) const DEVELOPMENT: bool = cfg!(debug_assertions);

pub(super) fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|t| i64::try_from(t.as_millis()).ok())
        .unwrap_or(i64::MAX)
}

fn classify(error: bruhs_mobile_client::Failure) -> Failure {
    match error.kind {
        FailureKind::Unauthorized | FailureKind::Forbidden | FailureKind::Conflict => {
            Failure::Access
        }
        FailureKind::Storage => Failure::Storage,
        _ => Failure::Unavailable,
    }
}

#[cfg(any(target_os = "ios", test))]
use bruhs_peel::companion::paired::Launch;

fn supported(host: &Host) -> bool {
    host.authority == Authority::Desktop || cfg!(feature = "peel-actions")
}

#[cfg(target_os = "ios")]
pub(super) fn restore() -> Result<Launch, Failure> {
    launch(&Vault::new(DeviceStore, DEVELOPMENT))
}

#[cfg(any(target_os = "ios", test))]
pub(super) fn launch(
    vault: &Vault<impl bruhs_mobile_client::vault::SecretStore>,
) -> Result<Launch, Failure> {
    let (hosts, last) = vault.launch_hosts().map_err(classify)?;
    let mut saved = Vec::new();
    for host in hosts.into_iter().filter(supported) {
        if Some(host.id) == last {
            return Ok(Launch::Resume(computer(host)));
        }
        saved.push(computer(host));
    }
    if saved.is_empty() {
        Ok(Launch::Setup)
    } else {
        Ok(Launch::Choose(saved))
    }
}

pub(super) fn computers() -> Result<Vec<Computer>, Failure> {
    let hosts = Vault::new(DeviceStore, DEVELOPMENT)
        .hosts()
        .map_err(|_| Failure::Storage)?;
    Ok(hosts.into_iter().filter(supported).map(computer).collect())
}

pub(super) fn computer(host: Host) -> Computer {
    #[cfg(target_os = "ios")]
    let selected = host.clone();
    #[cfg(feature = "peel-actions")]
    let managed = host.clone();
    let name = bruhs_mobile_client::host::host_title(&host).to_owned();
    let origin = host.origin.clone();
    let remote = host.peer.as_ref().is_some_and(|route| route.remote());
    let computer = match host.authority {
        #[cfg(feature = "peel-actions")]
        Authority::Tasks => Computer::task_host(name, move || tasks::connect(&host)),
        _ => Computer::new(name, move || connect(&host)),
    }
    .with_origin(&origin)
    .with_remote_route(remote);
    #[cfg(target_os = "ios")]
    let computer = computer.on_select(move || {
        Vault::new(DeviceStore, DEVELOPMENT)
            .remember_host(&selected)
            .map_err(classify)
    });
    #[cfg(feature = "peel-actions")]
    let computer = removal::attach(computer, managed);
    computer
}

pub(super) fn transport(vault: &Vault<DeviceStore>) -> Result<HttpsTransport, Failure> {
    match vault.relay().map_err(classify)? {
        Some(profile) => HttpsTransport::with_relay(&profile),
        None => HttpsTransport::new(),
    }
    .map_err(classify)
}

#[cfg(any(target_os = "ios", test))]
pub(super) fn validate_selection(
    vault: &Vault<impl bruhs_mobile_client::vault::SecretStore>,
    host: &Host,
) -> Result<(), Failure> {
    let (saved, last) = vault.launch_hosts().map_err(classify)?;
    if last == Some(host.id)
        && host.authority == Authority::Desktop
        && host.expires_at_ms.is_none_or(|end| end > now_ms())
        && saved.iter().any(|current| {
            current.same_scope(host)
                && current.peer == host.peer
                && current.expires_at_ms == host.expires_at_ms
        })
    {
        Ok(())
    } else {
        Err(Failure::Access)
    }
}

fn connect(host: &Host) -> Result<Catalog, Failure> {
    let vault = Vault::new(DeviceStore, DEVELOPMENT);
    #[cfg(target_os = "ios")]
    validate_selection(&vault, host)?;
    let result = open_catalog(&vault, host);
    #[cfg(target_os = "ios")]
    validate_selection(&vault, host)?;
    result
}

static DRAFTS: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(any(target_os = "ios", test))]
pub(super) fn save_link(
    vault: &mut Vault<impl bruhs_mobile_client::vault::SecretStore>,
    host: &Host,
    thread: &str,
    expected: &str,
    value: &str,
) -> Result<(), Failure> {
    let _guard = DRAFTS.lock().map_err(|_| Failure::Storage)?;
    validate_selection(vault, host)?;
    let mut drafts = vault.drafts(host).map_err(classify)?;
    if drafts.get(thread).map_or("", String::as_str) != expected {
        return Err(Failure::Storage);
    }
    drafts.insert(thread.to_owned(), value.to_owned());
    vault.save_drafts(host, &drafts).map_err(classify)
}

fn open_catalog(vault: &Vault<DeviceStore>, host: &Host) -> Result<Catalog, Failure> {
    let workspace = vault.workspace(host).map_err(classify)?;
    let transport = transport(vault)?;
    let client = HostClient::new(host.clone(), transport, DEVELOPMENT).map_err(classify)?;
    #[cfg(target_os = "ios")]
    let validate = |host: &Host| validate_selection(&Vault::new(DeviceStore, DEVELOPMENT), host);
    #[cfg(not(target_os = "ios"))]
    let validate = validate_saved;
    let mut result = catalog_with_feeds(
        client,
        |runtime, client, device| {
            (
                terminal::watch(runtime.clone(), client.clone(), device),
                Some(thread::watch(runtime, client, device)),
            )
        },
        workspace.pinned,
        validate,
        #[cfg(any(feature = "peel-actions", test))]
        Some(|| Vault::new(DeviceStore, DEVELOPMENT)),
    )?;
    let drafts = vault.drafts(host).map_err(classify)?;
    #[cfg(target_os = "ios")]
    {
        result.set_device_inputs(super::inputs::device());
        result.set_web_opener(Arc::new(bruhs_device::open_web_link));
        let host = host.clone();
        result.set_link_writer(Arc::new(move |thread, expected, value| {
            save_link(
                &mut Vault::new(DeviceStore, DEVELOPMENT),
                &host,
                thread,
                expected,
                value,
            )
        }));
    }
    let pin_host = host.clone();
    result.set_pin_writer(Arc::new(move |id, pinned| {
        validate_saved(&pin_host)?;
        let mut vault = Vault::new(DeviceStore, DEVELOPMENT);
        let mut workspace = vault.workspace(&pin_host).map_err(classify)?;
        if pinned {
            workspace.pinned.insert(id.to_owned());
        } else {
            workspace.pinned.remove(id);
        }
        vault
            .save_workspace(&pin_host, &workspace)
            .map_err(classify)
    }));
    let prompt_host = host.clone();
    result.set_prompts(bruhs_peel::companion::prompts::Saved::new(
        workspace.saved_prompts,
        Arc::new(move |expected, prompts| {
            validate_saved(&prompt_host)?;
            let mut vault = Vault::new(DeviceStore, DEVELOPMENT);
            let mut current = vault.workspace(&prompt_host).map_err(classify)?;
            if current.saved_prompts != expected {
                return Err(Failure::Storage);
            }
            current.saved_prompts = prompts.to_vec();
            vault
                .save_workspace(&prompt_host, &current)
                .map_err(classify)
        }),
    ));
    let draft_host = host.clone();
    let host = host.clone();
    result.set_preferences(
        workspace.default_model,
        Arc::new(move |model| {
            validate_saved(&host)?;
            let mut vault = Vault::new(DeviceStore, DEVELOPMENT);
            let mut current = vault.workspace(&host).map_err(classify)?;
            current.default_model = model;
            vault.save_workspace(&host, &current).map_err(classify)
        }),
        match vault.appearance().map_err(classify)? {
            Appearance::System => None,
            Appearance::Light => Some(false),
            Appearance::Dark => Some(true),
        },
        |mode| {
            Vault::new(DeviceStore, DEVELOPMENT)
                .save_appearance(match mode {
                    None => Appearance::System,
                    Some(false) => Appearance::Light,
                    Some(true) => Appearance::Dark,
                })
                .map_err(classify)
        },
        bruhs_peel::companion::pages::Drafts {
            values: drafts,
            save: Arc::new(move |thread, value| {
                let _guard = DRAFTS.lock().map_err(|_| Failure::Storage)?;
                validate_saved(&draft_host)?;
                let mut vault = Vault::new(DeviceStore, DEVELOPMENT);
                let mut drafts = vault.drafts(&draft_host).map_err(classify)?;
                if value.is_empty() {
                    drafts.remove(thread);
                } else {
                    drafts.insert(thread.to_owned(), value.to_owned());
                }
                vault.save_drafts(&draft_host, &drafts).map_err(classify)
            }),
        },
    );
    Ok(result)
}

fn validate_saved(host: &Host) -> Result<(), Failure> {
    let hosts = Vault::new(DeviceStore, DEVELOPMENT)
        .hosts()
        .map_err(|_| Failure::Storage)?;
    if hosts.iter().any(|saved| {
        saved.same_scope(host)
            && saved.peer == host.peer
            && saved.expires_at_ms.is_none_or(|expiry| expiry > now_ms())
    }) {
        Ok(())
    } else {
        Err(Failure::Access)
    }
}

async fn authorize<T: Transport>(client: &HostClient<T>) -> Result<MobileDevice, Failure> {
    let host = client.host();
    if host.authority != Authority::Desktop || host.expires_at_ms.is_some_and(|end| end <= now_ms())
    {
        return Err(Failure::Access);
    }
    let device = client.session().await.map_err(classify)?.device;
    if device.revoked
        || device.expires_at_ms <= now_ms()
        || !device.scopes.contains(&MobileScope::Read)
    {
        return Err(Failure::Access);
    }
    Ok(device)
}

#[cfg(test)]
fn catalog<T: Transport + 'static, S: bruhs_mobile_client::vault::SecretStore>(
    client: HostClient<T>,
    pins: BTreeSet<String>,
    validate: impl Fn(&Host) -> Result<(), Failure> + Send + Sync + 'static,
    storage: Option<impl Fn() -> Vault<S> + Send + Sync + 'static>,
) -> Result<Catalog, Failure> {
    catalog_with_feeds(client, |_, _, _| (None, None), pins, validate, storage)
}

fn catalog_with_feeds<
    T: Transport + 'static,
    #[cfg(any(feature = "peel-actions", test))] S: bruhs_mobile_client::vault::SecretStore,
>(
    client: HostClient<T>,
    watch: impl FnOnce(
        tokio::runtime::Handle,
        Arc<HostClient<T>>,
        &MobileDevice,
    ) -> (
        Option<bruhs_peel::companion::pages::terminal::Watch>,
        Option<bruhs_peel::companion::live::Watch>,
    ),
    pins: BTreeSet<String>,
    validate: impl Fn(&Host) -> Result<(), Failure> + Send + Sync + 'static,
    #[cfg(any(feature = "peel-actions", test))] storage: Option<
        impl Fn() -> Vault<S> + Send + Sync + 'static,
    >,
) -> Result<Catalog, Failure> {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .map_err(|_| Failure::Unavailable)?;
    validate(client.host())?;
    let result = runtime.block_on(async {
        let device = authorize(&client).await?;
        let threads = client.thread_catalog().await.map_err(classify)?;
        Ok::<_, Failure>((device, threads))
    });
    validate(client.host())?;
    let (device, threads) = result?;
    #[cfg(any(feature = "peel-actions", test))]
    let terminal_device = device.id;
    let host = bruhs_mobile_client::host::host_title(client.host()).to_owned();
    let client = Arc::new(client);
    let (terminal, thread) = watch(runtime.handle().clone(), client.clone(), &device);
    let service = Arc::new((runtime, client, validate));
    let reads = service.clone();
    let grant = device.clone();
    let mut catalog = Catalog::new(threads, pins, move |id, before| {
        let (runtime, client, validate) = &*reads;
        validate(client.host())?;
        let result = runtime.block_on(async {
            let fresh = authorize(client).await?;
            let deadline = thread::expiry(&grant, &fresh, client.host().expires_at_ms)?;
            let page = client.thread(id, before).await.map_err(classify)?;
            if deadline <= now_ms() {
                return Err(Failure::Access);
            }
            Ok(page)
        });
        validate(client.host())?;
        result
    });
    let directory = service.clone();
    let grant = device.clone();
    let serial = tokio::sync::Mutex::new(());
    catalog.set_directory_reader(move |active| {
        let (runtime, client, validate) = &*directory;
        let host = client.host();
        validate(host)?;
        thread::expiry(&grant, &grant, host.expires_at_ms)?;
        let result = runtime.block_on(async {
            tokio::select! {
                biased;
                _ = async {
                    while active.strong_count() != 0 {
                        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                    }
                } => Err(Failure::Unavailable),
                result = async {
                    let _guard = serial.lock().await;
                    validate(host)?;
                    let fresh = authorize(client).await?;
                    let deadline = thread::expiry(&grant, &fresh, host.expires_at_ms)?;
                    validate(host)?;
                    let threads = client.thread_catalog().await.map_err(classify);
                    if deadline <= now_ms() {
                        return Err(Failure::Access);
                    }
                    threads
                } => result,
            }
        });
        validate(host)?;
        thread::expiry(&grant, &grant, host.expires_at_ms)?;
        result
    });
    #[cfg(any(feature = "peel-actions", test))]
    let actions = service.clone();
    if let Some(watch) = thread {
        catalog.set_thread_watch(watch);
    }
    #[cfg(any(feature = "peel-actions", test))]
    let queue_scopes = device.scopes.clone();
    #[cfg(any(feature = "peel-actions", test))]
    let allow_queue = service.1.host().authority == Authority::Desktop
        && (queue_scopes.contains(&MobileScope::Prompt)
            || queue_scopes.contains(&MobileScope::Approve));
    #[cfg(all(feature = "peel-actions", target_os = "ios", not(test)))]
    let uploads = service.clone();
    let initial = device.clone();
    let catalog = catalog.with_connection(Connection {
        terminal,
        host,
        device,
        answer_files: None,
        device_inputs: None,
        open_web: None,
        model: None,
        save_model: None,
        save_pin: None,
        appearance: None,
        save_appearance: None,
        drafts: None,
        saved: None,
        submit: None,
        read: Arc::new(move |request| {
            let (runtime, client, validate) = &*service;
            validate(client.host())?;
            let result = runtime.block_on(async {
                let scope = request.scope();
                let before = authorize(client).await?;
                if !before.scopes.contains(&scope) {
                    return Err(Failure::Access);
                }
                let data = match request {
                    Request::CheckConnection => {
                        thread::expiry(&initial, &before, client.host().expires_at_ms)?;
                        return Ok(Data::Connected);
                    }
                    Request::CheckCreation => {
                        thread::expiry(&initial, &before, client.host().expires_at_ms)?;
                        return Ok(Data::CreationAllowed);
                    }
                    Request::CheckPreview => {
                        thread::expiry(&initial, &before, client.host().expires_at_ms)?;
                        return Ok(Data::PreviewAllowed);
                    }
                    Request::Text {
                        source,
                        thread,
                        offset,
                        revision,
                    } => client
                        .text(
                            &thread,
                            offset,
                            revision.as_deref(),
                            match &source {
                                bruhs_peel::companion::pages::TextSource::Diff => {
                                    bruhs_mobile_client::client::TextSource::Diff
                                }
                                bruhs_peel::companion::pages::TextSource::QuestionLink {
                                    link,
                                    review,
                                } => bruhs_mobile_client::client::TextSource::QuestionLink {
                                    link,
                                    review,
                                },
                                bruhs_peel::companion::pages::TextSource::Message {
                                    index,
                                    reference,
                                } => bruhs_mobile_client::client::TextSource::Message {
                                    index: *index,
                                    reference,
                                },
                            },
                        )
                        .await
                        .map(Data::Text),
                    Request::Limits(env) => client.limits(env.as_deref()).await.map(Data::Limits),
                    Request::History(query) => client.history(&query).await.map(Data::History),
                    Request::Projects => client.projects().await.map(Data::Projects),
                    Request::Link(id) => client.linked_draft(id).await.map(Data::Linked),
                    Request::ThreadModels(thread) => {
                        client.models(Some(&thread), None).await.map(Data::Models)
                    }
                    Request::Models(project) => {
                        client.models(None, project).await.map(Data::Models)
                    }
                }
                .map_err(classify)?;
                let after = authorize(client).await?;
                if before.id != after.id || !after.scopes.contains(&scope) {
                    return Err(Failure::Access);
                }
                Ok(data)
            });
            validate(client.host())?;
            result
        }),
    });
    #[cfg(any(feature = "peel-actions", test))]
    let catalog = if let Some(storage) = storage {
        let storage = Arc::new(storage);
        let store = storage.clone();
        let writes = actions.clone();
        let mut configured = catalog;
        if allow_queue {
            let saved = actions.clone();
            let probe = actions.clone();
            let queue = actions;
            let local = storage.clone();
            configured.set_outbox(bruhs_peel::companion::outbox::Outbox::new(
                Arc::new(move |change| {
                    let (_, client, validate) = &*saved;
                    validate(client.host())?;
                    let mut state = outbox::edit(&mut local(), client.host(), change)?;
                    if !queue_scopes.contains(&MobileScope::Prompt) {
                        state.items.clear();
                    }
                    state.pending = state.pending.filter(|cmd| {
                        queue_scopes.contains(&cmd.action.scope())
                            && (cmd.action.scope() != MobileScope::LinkedDrafts
                                || queue_scopes.contains(&MobileScope::Prompt))
                    });
                    Ok(state)
                }),
                Arc::new(move || {
                    let (runtime, client, validate) = &*probe;
                    validate(client.host())?;
                    let device = runtime.block_on(authorize(client))?;
                    validate(client.host())?;
                    if !device.scopes.contains(&MobileScope::Prompt) {
                        return Err(Failure::Access);
                    }
                    Ok(())
                }),
                Arc::new(move |attempt, active| {
                    let (runtime, client, validate) = &*queue;
                    runtime.block_on(outbox::attempt(
                        client,
                        &mut storage(),
                        validate,
                        attempt,
                        active,
                    ))
                }),
            )?);
        }
        configured.with_commands(Arc::new(move |action| {
            let (runtime, client, validate) = &*writes;
            if let bruhs_models::mobile::MobileAction::TerminalInput { session, input } = action {
                runtime.block_on(console::send(
                    client,
                    &store(),
                    validate,
                    terminal_device,
                    session,
                    input,
                ))
            } else {
                runtime.block_on(commands::submit(client, &mut store(), validate, action))
            }
        }))
    } else {
        catalog
    };
    #[cfg(all(feature = "peel-actions", target_os = "ios", not(test)))]
    let catalog = {
        let mut configured = catalog;
        configured.set_answer_files(bruhs_peel::companion::question::files::Files {
            pick: super::inputs::answer_file,
            transfer: Arc::new(move |request| {
                let (runtime, client, validate) = &*uploads;
                runtime.block_on(files::transfer(client, validate, request))
            }),
        });
        configured
    };
    Ok(catalog)
}

#[cfg(test)]
mod tests;
