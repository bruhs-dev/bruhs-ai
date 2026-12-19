use super::*;

fn turn(thread: Option<ThreadId>, runtime: &tokio::runtime::Runtime) -> ProviderTurn {
    let app = AppState::builder()
        .secret_store(bruhs_core::secrets::SecretStore::in_memory())
        .connections(bruhs_core::connections::Connections::in_memory())
        .build();
    let (_tx, rx) = mpsc::unbounded_channel();
    let task = runtime.spawn(std::future::pending::<()>());
    ProviderTurn {
        thread,
        runtime: runtime.handle().clone(),
        app: Arc::new(app),
        run: restart::Run::new(0),
        abort: task.abort_handle(),
        rx,
        pending: None,
    }
}

#[test]
fn a_steer_reaches_the_app_and_reports_a_thread_with_no_live_turn() {
    let runtime = Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let mut live = turn(Some(ThreadId::new_v4()), &runtime);
    let delivery = live
        .steer("also run the tests".into())
        .expect("a thread can steer");
    let outcome = std::thread::spawn(delivery).join().unwrap();
    assert_eq!(
        outcome,
        Err(bruhs_core::SteerError::NoTurn.to_string()),
        "the app answers for the thread it was given"
    );
    let mut unsaved = turn(None, &runtime);
    assert!(unsaved.steer("lost".into()).is_none());
}
