use super::*;
#[tokio::test]
async fn continuous_stream_preserves_frames_across_read_boundaries() {
    let bytes: &[u8] = &[0, 0xff, 0xd8, 1, 2, 0xff, 0xd9, 0xff, 0xd8, 3, 0xff, 0xd9];
    let mut reader = BufReader::with_capacity(1, bytes);
    assert_eq!(
        jpeg(&mut reader, 16).await.unwrap().unwrap(),
        [0xff, 0xd8, 1, 2, 0xff, 0xd9]
    );
    assert_eq!(
        jpeg(&mut reader, 16).await.unwrap().unwrap(),
        [0xff, 0xd8, 3, 0xff, 0xd9]
    );
    assert!(jpeg(&mut reader, 16).await.unwrap().is_none());
}
#[tokio::test]
async fn oversized_and_truncated_frames_fail_explicitly() {
    assert!(jpeg(&mut BufReader::new(&b"\xff\xd8large\xff\xd9"[..]), 5)
        .await
        .is_err());
    assert!(jpeg(&mut BufReader::new(&b"\xff\xd8partial"[..]), 50)
        .await
        .is_err());
    assert!(jpeg(&mut BufReader::new(&b"no jpeg here"[..]), 5)
        .await
        .is_err());
}
#[tokio::test]
async fn a_video_slot_is_released_on_failure_and_revocation_blocks_launch() {
    let host = LocalToolsHost::new().unwrap();
    let grant = host
        .grant(bruhs_models::local_tools::GrantRequest {
            principal: "video-test".into(),
            scope: ToolScope::Devices,
        })
        .unwrap();
    {
        host.video.lock().unwrap().insert(grant.id.clone());
        let _slot = Slot {
            host: Arc::downgrade(&host),
            grant: grant.id.clone(),
        };
        assert!(host
            .start_device_video(DeviceVideoStart {
                grant_id: grant.id.clone(),
                device_id: "unused".into(),
                platform: DevicePlatform::Android
            })
            .await
            .is_err());
    }
    assert!(host.video.lock().unwrap().is_empty());
    host.revoke(&grant.id).await.unwrap();
    assert!(matches!(
        host.start_device_video(DeviceVideoStart {
            grant_id: grant.id,
            device_id: "unused".into(),
            platform: DevicePlatform::Android
        })
        .await,
        Err(ToolError::Revoked)
    ));
}

#[cfg(unix)]
#[tokio::test]
async fn revocation_and_dropped_connection_stop_and_reap_owned_recorders() {
    for revoke in [false, true] {
        let host = LocalToolsHost::new().unwrap();
        let grant = host
            .grant(bruhs_models::local_tools::GrantRequest {
                principal: format!("video-{revoke}"),
                scope: ToolScope::Devices,
            })
            .unwrap();
        host.video.lock().unwrap().insert(grant.id.clone());
        let mut pipeline = Pipeline::default();
        let output = pipeline.spawn("/usr/bin/python3", &["-u".into(), "-c".into(), "import sys,time;sys.stdout.buffer.write(bytes([255,216,1,255,217,255,216,2,255,217]));sys.stdout.buffer.flush();time.sleep(3600)".into()], false, host.policy).unwrap();
        let pid = pipeline.children[0].child.as_ref().unwrap().id().unwrap();
        let mut video = DeviceVideo {
            reader: BufReader::new(output),
            pipeline,
            revoked: host.require(&grant.id, ToolScope::Devices).unwrap(),
            policy: host.policy,
            first: None,
            _slot: Slot {
                host: Arc::downgrade(&host),
                grant: grant.id.clone(),
            },
        };
        assert!(video.next_frame().await.unwrap().is_some());
        assert!(video.next_frame().await.unwrap().is_some());
        if revoke {
            host.revoke(&grant.id).await.unwrap();
            assert!(matches!(video.next_frame().await, Err(ToolError::Revoked)));
        }
        drop(video);
        tokio::time::timeout(host.policy.timeout, async {
            loop {
                // SAFETY: signal zero only observes this test-owned process.
                if unsafe { libc::kill(i32::try_from(pid).unwrap(), 0) } != 0 {
                    break;
                }
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("dropping video must kill and reap the recorder");
        assert!(host.video.lock().unwrap().is_empty());
    }
}

#[cfg(unix)]
#[tokio::test]
async fn failed_transcoder_reports_its_bounded_diagnostic_while_the_recorder_is_alive() {
    let host = LocalToolsHost::new().unwrap();
    let grant = host
        .grant(bruhs_models::local_tools::GrantRequest {
            principal: "transcoder-failure".into(),
            scope: ToolScope::Devices,
        })
        .unwrap();
    host.video.lock().unwrap().insert(grant.id.clone());
    let mut pipeline = Pipeline::default();
    let source = pipeline
        .spawn(
            "/usr/bin/python3",
            &[
                "-u".into(),
                "-c".into(),
                "import time;time.sleep(3600)".into(),
            ],
            false,
            host.policy,
        )
        .unwrap();
    let recorder = pipeline.children[0].child.as_ref().unwrap().id().unwrap();
    let diagnostic_budget = bruhs_models::mobile::TEXT_BYTES;
    let policy = ProcessPolicy {
        max_output_bytes: diagnostic_budget,
        ..host.policy
    };
    let output = pipeline.spawn("/usr/bin/python3", &["-u".into(), "-c".into(), "import sys;sys.stderr.write('fixture decoder rejected codec: '+('x'*int(sys.argv[1])));sys.stderr.flush();sys.exit(7)".into(), diagnostic_budget.saturating_mul(2).to_string()], true, policy).unwrap();
    pipeline.children[1].name = "fixture ffmpeg".into();
    pipeline.pipe_to_last(source).unwrap();
    let mut video = DeviceVideo {
        reader: BufReader::new(output),
        pipeline,
        revoked: host.require(&grant.id, ToolScope::Devices).unwrap(),
        policy: host.policy,
        first: None,
        _slot: Slot {
            host: Arc::downgrade(&host),
            grant: grant.id.clone(),
        },
    };
    let error = tokio::time::timeout(STDERR_SETTLE * 2, video.next_frame())
        .await
        .expect("A failed transcoder must not wait for its live upstream recorder")
        .unwrap_err()
        .to_string();
    assert!(error.contains("fixture ffmpeg"));
    assert!(error.contains("fixture decoder rejected codec"));
    assert!(!error.contains("no complete frame"));
    assert!(video.pipeline.children[1].diagnostic.lock().unwrap().len() <= diagnostic_budget);
    assert_eq!(
        // SAFETY: signal zero only observes this test-owned recorder.
        unsafe { libc::kill(i32::try_from(recorder).unwrap(), 0) },
        0
    );
    drop(video);
    wait_reaped(recorder, host.policy.timeout).await;
    assert!(host.video.lock().unwrap().is_empty());
}

#[cfg(unix)]
async fn wait_reaped(pid: u32, timeout: Duration) {
    tokio::time::timeout(timeout, async {
        loop {
            // SAFETY: signal zero only observes a PID captured from our fixture.
            if unsafe { libc::kill(i32::try_from(pid).unwrap(), 0) } != 0 {
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("Owned recorder must be killed and reaped");
}

#[cfg(unix)]
#[tokio::test]
async fn a_setup_error_stops_the_owned_recorder_group_and_drainers() {
    let policy = ProcessPolicy::default();
    let mut pipeline = Pipeline::default();
    let output = pipeline.spawn("/usr/bin/python3", &["-u".into(), "-c".into(), "import subprocess,time;child=subprocess.Popen(['sleep','3600']);print(child.pid,flush=True);time.sleep(3600)".into()], false, policy).unwrap();
    let recorder = pipeline.children[0].child.as_ref().unwrap().id().unwrap();
    let mut reader = BufReader::new(output);
    let mut proxy = String::new();
    tokio::time::timeout(policy.timeout, reader.read_line(&mut proxy))
        .await
        .unwrap()
        .unwrap();
    let result = (move || -> Result<(), ToolError> {
        let _output = pipeline.spawn("/bruhs-fixture-missing-transcoder", &[], true, policy)?;
        Ok(())
    })();
    assert!(result.is_err());
    wait_reaped(recorder, policy.timeout).await;
    tokio::time::timeout(policy.timeout, async {
        loop {
            let state = Command::new("ps")
                .args(["-o", "stat=", "-p", proxy.trim()])
                .output()
                .await
                .unwrap();
            let state = String::from_utf8_lossy(&state.stdout);
            if state.trim().is_empty() || state.trim_start().starts_with('Z') {
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("Only the fixture-owned descendant group must stop");
}
