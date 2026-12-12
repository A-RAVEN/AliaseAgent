use super::*;
use crate::pipe::{WorkerFrame, read_frame};
use std::{
    future::{Future, poll_fn},
    pin::Pin,
    task::Poll,
    time::Duration,
};
use tokio::{io::BufReader, time::timeout};

const GENERATION: &str = "current-launch";
const LIMIT: Duration = Duration::from_secs(2);

fn service(bytes: usize, capacity: usize) -> (Executions, mpsc::Receiver<HostFrame>) {
    let (frames, receive) = mpsc::channel(capacity);
    let mut service = Executions::new(Some(Context::for_test(GENERATION)), frames);
    service.outbound_bytes = Arc::new(Semaphore::new(bytes));
    (service, receive)
}

// Install the same per-run state used by Executions without touching a provider
// or child process. Real command dispatch still handles ACK, action and cancel.
fn attach(service: &mut Executions, run: &str) -> (ExecInput, ExecSink) {
    let (tx, requests) = mpsc::channel(16);
    let (cancel, observer) = watch::channel(false);
    let sequence = Arc::new(AtomicU64::new(1));
    let credits = Arc::new(Semaphore::new(STREAM_WINDOW));
    let outstanding = Arc::new(Mutex::new(VecDeque::new()));
    service.active.insert(
        run.into(),
        Sender {
            requests: tx,
            cancel,
            credits: credits.clone(),
            sequence: sequence.clone(),
            acknowledged: 0,
            outstanding: outstanding.clone(),
        },
    );
    (
        ExecInput {
            requests,
            cancel: observer.clone(),
        },
        ExecSink {
            frames: service.frames.clone(),
            generation: GENERATION.into(),
            run: run.into(),
            sequence,
            credits,
            cancelled: observer,
            bytes: service.outbound_bytes.clone(),
            outstanding,
        },
    )
}

async fn pending<F: Future>(mut future: Pin<&mut F>) {
    poll_fn(|cx| {
        assert!(future.as_mut().poll(cx).is_pending());
        Poll::Ready(())
    })
    .await;
}

async fn receive_event(
    receive: &mut mpsc::Receiver<HostFrame>,
    expected_run: &str,
    expected_sequence: u64,
    expected: &Value,
) {
    let frame = timeout(LIMIT, receive.recv()).await.unwrap().unwrap();
    let HostFrame::ExecutionEvent {
        generation,
        run,
        sequence,
        event,
        ..
    } = frame
    else {
        panic!("expected execution event");
    };
    assert_eq!(generation, GENERATION);
    assert_eq!(run, expected_run);
    assert_eq!(sequence, expected_sequence);
    assert_eq!(&event, expected);
}

fn command(service: &mut Executions, run: &str, action: &str, payload: Value) {
    service
        .command(GENERATION.into(), run.into(), action.into(), payload)
        .unwrap();
}

#[tokio::test]
async fn exhausted_run_does_not_block_another_and_ack_releases_credit_and_bytes() {
    assert_eq!(STREAM_WINDOW, 8);
    let large = json!({"kind":"chunk","text":"data from the first run"});
    let small = json!({"kind":"chunk","text":"second"});
    let bytes = encoded_size(&large) * 8 + encoded_size(&small);
    let (mut service, mut receive) = service(bytes, 2);
    let (_first_input, first) = attach(&mut service, "1");
    let (mut second_input, second) = attach(&mut service, "2");
    let (_control_input, control) = attach(&mut service, "3");
    for sequence in 1..=8 {
        first.emit(large.clone()).await.unwrap();
        receive_event(&mut receive, "1", sequence, &large).await;
    }
    assert_eq!(first.credits.available_permits(), 0);
    assert_eq!(
        service.outbound_bytes.available_permits(),
        encoded_size(&small)
    );
    let mut ninth = Box::pin(first.emit(large.clone()));
    pending(ninth.as_mut()).await;

    timeout(LIMIT, second.emit(small.clone()))
        .await
        .unwrap()
        .unwrap();
    receive_event(&mut receive, "2", 1, &small).await;
    assert_eq!(service.outbound_bytes.available_permits(), 0);
    // Control frames do not consume the full stream budget.
    let terminal = json!({"kind":"error","code":"synthetic"});
    timeout(LIMIT, control.emit(terminal.clone()))
        .await
        .unwrap()
        .unwrap();
    receive_event(&mut receive, "3", 1, &terminal).await;
    pending(ninth.as_mut()).await;

    command(&mut service, "1", "ack", json!({"sequence":1}));
    timeout(LIMIT, ninth).await.unwrap().unwrap();
    receive_event(&mut receive, "1", 9, &large).await;
    assert_eq!(service.outbound_bytes.available_permits(), 0);
    command(&mut service, "1", "ack", json!({"sequence":9}));
    command(&mut service, "2", "ack", json!({"sequence":1}));
    assert_eq!(service.outbound_bytes.available_permits(), bytes);
    assert_eq!(first.credits.available_permits(), 8);
    assert_eq!(second.credits.available_permits(), 8);

    command(&mut service, "2", "continue", json!({"marker":2}));
    assert!(
        matches!(second_input.recv().await, Some(ExecCommand::Action { action, payload })
      if action == "continue" && payload["marker"] == 2)
    );
    first.emit(large.clone()).await.unwrap();
    receive_event(&mut receive, "1", 10, &large).await;
}

#[tokio::test]
async fn terminal_releases_unacknowledged_bytes_for_an_already_waiting_run() {
    let event = json!({"kind":"chunk","text":"unacknowledged"});
    let bytes = encoded_size(&event);
    let (mut service, mut receive) = service(bytes, 2);
    let (_first_input, first) = attach(&mut service, "1");
    let (_second_input, second) = attach(&mut service, "2");
    first.emit(event.clone()).await.unwrap();
    assert_eq!(service.outbound_bytes.available_permits(), 0);
    let mut waiting = Box::pin(second.emit(event.clone()));
    pending(waiting.as_mut()).await;
    let terminal = json!({"kind":"complete"});
    first.emit(terminal.clone()).await.unwrap();

    // The serialized copy still owns its bytes after clearing the awaiting-ACK
    // copy. After it is written, no further command should be necessary.
    assert_eq!(service.outbound_bytes.available_permits(), 0);
    pending(waiting.as_mut()).await;
    receive_event(&mut receive, "1", 1, &event).await;
    receive_event(&mut receive, "1", 2, &terminal).await;
    timeout(LIMIT, waiting).await.unwrap().unwrap();
    receive_event(&mut receive, "2", 1, &event).await;
    assert!(first.outstanding.lock().unwrap().is_empty());
}

#[tokio::test]
async fn directed_cancel_wins_over_queued_action_and_full_frame_queue() {
    let event = json!({"kind":"chunk","text":"x"});
    let bytes = encoded_size(&event);
    let (mut service, mut receive) = service(bytes * 2, 1);
    let (mut first_input, first) = attach(&mut service, "1");
    let (mut second_input, second) = attach(&mut service, "2");
    first.emit(event.clone()).await.unwrap();
    let mut waiting = Box::pin(first.emit(event.clone()));
    pending(waiting.as_mut()).await;
    assert_eq!(service.outbound_bytes.available_permits(), 0);
    command(&mut service, "1", "continue", json!({}));
    command(&mut service, "2", "continue", json!({"marker":2}));
    command(&mut service, "1", "cancel", Value::Null);

    assert_eq!(timeout(LIMIT, waiting).await.unwrap(), Err("cancelled"));
    assert_eq!(first.credits.available_permits(), 7);
    assert_eq!(service.outbound_bytes.available_permits(), bytes);
    assert!(matches!(
        first_input.recv().await,
        Some(ExecCommand::Cancel)
    ));
    assert!(
        matches!(second_input.recv().await, Some(ExecCommand::Action { payload, .. })
      if payload["marker"] == 2)
    );
    receive_event(&mut receive, "1", 1, &event).await;
    second.emit(event.clone()).await.unwrap();
    receive_event(&mut receive, "2", 1, &event).await;
    assert!(receive.try_recv().is_err());
}

#[tokio::test]
async fn pipe_disconnect_wakes_producers_waiting_for_credit_and_memory() {
    let event = json!({"kind":"chunk","text":"retained until an ACK"});
    let bytes = encoded_size(&event) * 8;
    let (mut service, mut receive) = service(bytes, 1);
    let (_first_input, first) = attach(&mut service, "1");
    let (_second_input, second) = attach(&mut service, "2");
    for sequence in 1..=8 {
        first.emit(event.clone()).await.unwrap();
        receive_event(&mut receive, "1", sequence, &event).await;
    }
    let mut without_credit = Box::pin(first.emit(event.clone()));
    let mut without_bytes = Box::pin(second.emit(event));
    pending(without_credit.as_mut()).await;
    pending(without_bytes.as_mut()).await;
    assert_eq!(second.credits.available_permits(), 7);
    assert_eq!(service.outbound_bytes.available_permits(), 0);

    // Keep the active run senders alive. Pipe EOF alone must wake both writers.
    drop(receive);
    assert_eq!(
        timeout(LIMIT, without_credit).await.unwrap(),
        Err("worker_disconnected")
    );
    assert_eq!(
        timeout(LIMIT, without_bytes).await.unwrap(),
        Err("worker_disconnected")
    );
    assert_eq!(second.credits.available_permits(), 8);
    assert_eq!(service.active.len(), 2);
    assert!(!*service.active["1"].cancel.borrow());
    assert!(!*service.active["2"].cancel.borrow());
}

#[tokio::test]
async fn capability_v1_requires_exact_profile_generation_and_frame_identity() {
    let context = Context::for_test(GENERATION);
    for (bytes, expected) in [
        (&b"{\"kind\":\"ready\",\"execution\":{\"version\":1,\"generation\":\"current-launch\",\"profile\":\"test\"}}\n"[..], true),
        (&b"{\"kind\":\"ready\",\"execution\":{\"version\":2,\"generation\":\"current-launch\",\"profile\":\"test\"}}\n"[..], false),
        (&b"{\"kind\":\"ready\",\"execution\":{\"version\":1,\"generation\":\"expired\",\"profile\":\"test\"}}\n"[..], false),
        (&b"{\"kind\":\"ready\",\"execution\":{\"version\":1,\"generation\":\"current-launch\",\"profile\":\"daily\"}}\n"[..], false),
    ] {
        let mut reader = BufReader::new(bytes);
        let Some(WorkerFrame::Ready { execution: Some(hello) }) = read_frame(&mut reader).await.unwrap() else {
            panic!("expected an execution capability handshake");
        };
        assert_eq!(context.accepts(&hello, "test"), expected);
    }
    let mut reader = BufReader::new(&b"{\"kind\":\"ready\"}\n"[..]);
    assert!(matches!(
        read_frame(&mut reader).await.unwrap(),
        Some(WorkerFrame::Ready { execution: None })
    ));
    let mut extra = BufReader::new(&b"{\"kind\":\"ready\",\"execution\":{\"version\":1,\"generation\":\"current-launch\",\"profile\":\"test\",\"run\":\"1\"}}\n"[..]);
    assert_eq!(
        read_frame(&mut extra).await.unwrap_err().kind(),
        io::ErrorKind::InvalidData
    );
}
