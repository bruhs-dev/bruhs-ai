use super::*;
use bruhs_models::Uuid;
use std::sync::atomic::{AtomicUsize, Ordering};
async fn lease() -> (bruhs_os::temp::TempDir, MobileLease) {
    let root = bruhs_os::temp::tempdir().unwrap();
    let authority = MobileAuthority::open(
        root.path().join("private/devices.json"),
        MobileLaunch::isolated(),
    )
    .await
    .unwrap();
    let offer = authority
        .begin_pairing(
            &"https://localhost/".parse().unwrap(),
            [MobileScope::Read, MobileScope::Prompt].into(),
            std::time::Duration::from_secs(60),
        )
        .unwrap();
    let secret = url::Url::parse(&offer.url)
        .unwrap()
        .fragment()
        .unwrap()
        .strip_prefix("pair=")
        .unwrap()
        .to_owned();
    let result = authority
        .pair(MobilePairInput {
            secret,
            name: "Broker fixture".into(),
        })
        .await
        .unwrap();
    (root, authority.authenticate(&result.token).unwrap())
}
fn command() -> MobileCommand {
    MobileCommand {
        id: Uuid::new_v4(),
        sequence: 1,
        action: MobileAction::Prompt {
            thread_id: "native-fixture".into(),
            text: "One desktop action".into(),
        },
    }
}
#[tokio::test]
async fn mobile_broker_exact_retries_dispatch_once_and_revocation_rejects_queued_work() {
    let (_root, lease) = lease().await;
    let (broker, mut receiver) = MobileBroker::new();
    let request = command();
    let task_broker = broker.clone();
    let task_lease = lease.clone();
    let task_request = request.clone();
    let task = tokio::spawn(async move { task_broker.command(task_lease, task_request).await });
    let MobilePending::Command {
        lease: queued,
        ticket,
        respond,
    } = receiver.recv().await.unwrap()
    else {
        panic!()
    };
    let calls = AtomicUsize::new(0);
    let receipt = queued.authority().commit(&queued, &ticket, |_| {
        calls.fetch_add(1, Ordering::AcqRel);
        Ok(MobileDispatch::Applied)
    });
    assert!(respond.send(receipt).is_ok());
    drop(ticket);
    let first = task.await.unwrap().unwrap();
    assert_eq!(broker.command(lease.clone(), request).await.unwrap(), first);
    assert_eq!(calls.load(Ordering::Acquire), 1);
    assert!(receiver.try_recv().is_err());
    let mut next = command();
    next.sequence = 2;
    let next_broker = broker.clone();
    let next_lease = lease.clone();
    let task = tokio::spawn(async move { next_broker.command(next_lease, next).await });
    let MobilePending::Command {
        lease: queued,
        ticket,
        respond,
    } = receiver.recv().await.unwrap()
    else {
        panic!()
    };
    queued.authority().revoke_now(queued.id()).unwrap();
    queued.authority().persist_revocation().await.unwrap();
    let receipt = queued.authority().commit(&queued, &ticket, |_| {
        calls.fetch_add(1, Ordering::AcqRel);
        Ok(MobileDispatch::Applied)
    });
    assert!(matches!(receipt, Err(MobileError::Unauthorized)));
    let _ = respond.send(receipt);
    drop(ticket);
    assert!(task.await.unwrap().is_err());
    assert_eq!(calls.load(Ordering::Acquire), 1);
}
#[tokio::test]
async fn mobile_broker_cancelled_callers_do_not_release_native_work_admission_early() {
    let (_root, lease) = lease().await;
    let (broker, mut receiver) = MobileBroker::new();
    let mut tasks = Vec::new();
    let mut native = Vec::new();
    for _ in 0..BROKER_CAPACITY {
        let broker = broker.clone();
        let lease = lease.clone();
        tasks.push(tokio::spawn(async move {
            broker.read(lease, MobileRead::Threads { offset: 0 }).await
        }));
        native.push(receiver.recv().await.unwrap());
    }
    for task in &tasks {
        task.abort();
    }
    for task in tasks {
        let _ = task.await;
    }
    assert!(native.iter().all(MobilePending::is_closed));
    assert!(matches!(
        broker
            .read(lease.clone(), MobileRead::Threads { offset: 0 })
            .await,
        Err(MobileError::Unavailable)
    ));
    drop(native);
    let task_broker = broker.clone();
    let task_lease = lease.clone();
    let task = tokio::spawn(async move {
        task_broker
            .read(task_lease, MobileRead::Threads { offset: 0 })
            .await
    });
    let MobilePending::Read { respond, .. } = receiver.recv().await.unwrap() else {
        panic!()
    };
    respond
        .send(Ok(MobileReadReply::Threads(MobileThreadPage {
            threads: vec![],
            next_offset: None,
        })))
        .unwrap();
    assert!(task.await.unwrap().is_ok());
}
#[tokio::test]
async fn mobile_broker_rechecks_revocation_after_native_read_before_release() {
    let (_root, lease) = lease().await;
    let (broker, mut receiver) = MobileBroker::new();
    let queued_lease = lease.clone();
    let task = tokio::spawn(async move {
        broker
            .read(queued_lease, MobileRead::Threads { offset: 0 })
            .await
    });
    let MobilePending::Read { respond, .. } = receiver.recv().await.unwrap() else {
        panic!()
    };
    lease.authority().revoke_now(lease.id()).unwrap();
    lease.authority().persist_revocation().await.unwrap();
    respond
        .send(Ok(MobileReadReply::Threads(MobileThreadPage {
            threads: vec![],
            next_offset: None,
        })))
        .unwrap();
    assert!(matches!(
        task.await.unwrap(),
        Err(MobileError::Unauthorized)
    ));
}

#[tokio::test]
async fn mobile_broker_cancels_native_reads_on_disconnect_or_revocation() {
    for revoke in [false, true] {
        let (_root, lease) = lease().await;
        let (broker, mut receiver) = MobileBroker::new();
        let queued = lease.clone();
        let caller =
            tokio::spawn(
                async move { broker.read(queued, MobileRead::Threads { offset: 0 }).await },
            );
        let MobilePending::Read { mut respond, .. } = receiver.recv().await.unwrap() else {
            panic!("missing read")
        };
        let (started, running) = oneshot::channel();
        let worker_lease = lease.clone();
        let job = tokio::spawn(async move {
            let result = respond
                .run_read(&worker_lease, MobileScope::Read, async move {
                    started.send(()).unwrap();
                    std::future::pending::<MobileResult<MobileReadReply>>().await
                })
                .await;
            let cancelled = if revoke {
                matches!(result, Err(MobileError::Unauthorized))
            } else {
                matches!(result, Err(MobileError::Unavailable))
            };
            let _ = respond.send(result);
            cancelled
        });
        running.await.unwrap();
        if revoke {
            lease.authority().revoke_now(lease.id()).unwrap();
        } else {
            caller.abort();
        }
        assert!(tokio::time::timeout(std::time::Duration::from_secs(2), job)
            .await
            .expect("abandoned read stayed active")
            .unwrap());
        if revoke {
            assert!(matches!(
                caller.await.unwrap(),
                Err(MobileError::Unauthorized)
            ));
        } else {
            assert!(caller.await.unwrap_err().is_cancelled());
        }
    }
}
