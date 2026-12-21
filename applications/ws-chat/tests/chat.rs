//! Real server + real WebSocket clients (tokio-tungstenite).
use futures_util::{SinkExt, StreamExt};
use std::time::Duration;
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async};
use tokio_util::sync::CancellationToken;
use ws_chat::{AppState, Event, Limits, app};

type Ws = WebSocketStream<MaybeTlsStream<TcpStream>>;

async fn start(limits: Limits) -> (String, CancellationToken, AppState) {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let addr = l.local_addr().expect("addr");
    let stop = CancellationToken::new();
    let state = AppState::new(limits, stop.clone());
    let router = app(state.clone());
    let s = stop.clone();
    tokio::spawn(async move {
        axum::serve(l, router)
            .with_graceful_shutdown(async move { s.cancelled().await })
            .await
    });
    (format!("ws://{addr}"), stop, state)
}

async fn connect(base: &str, room: &str, name: &str) -> Ws {
    connect_async(format!("{base}/ws/{room}?name={name}"))
        .await
        .expect("connect")
        .0
}

/// Next JSON event, skipping pings; panics after 5 s.
async fn next(ws: &mut Ws) -> Event {
    loop {
        let msg = tokio::time::timeout(Duration::from_secs(5), ws.next())
            .await
            .expect("event in time")
            .expect("open")
            .expect("ok");
        if let Message::Text(t) = msg {
            return serde_json::from_str(t.as_str()).expect("json event");
        }
    }
}

#[tokio::test]
async fn messages_reach_only_the_same_room() {
    let (base, stop, state) = start(Limits::default()).await;
    let mut alice = connect(&base, "rust", "alice").await;
    assert_eq!(
        next(&mut alice).await,
        Event::Join {
            name: "alice".into()
        }
    );
    let mut bob = connect(&base, "rust", "bob").await;
    assert_eq!(next(&mut alice).await, Event::Join { name: "bob".into() });
    assert_eq!(next(&mut bob).await, Event::Join { name: "bob".into() });
    let mut carol = connect(&base, "other", "carol").await;
    assert_eq!(
        next(&mut carol).await,
        Event::Join {
            name: "carol".into()
        }
    );
    assert_eq!(state.room_count(), 2);

    alice.send(Message::text("  hello  ")).await.unwrap();
    let expected = Event::Message {
        from: "alice".into(),
        text: "hello".into(),
    };
    assert_eq!(next(&mut alice).await, expected);
    assert_eq!(next(&mut bob).await, expected);
    carol.send(Message::text("only here")).await.unwrap();
    assert_eq!(
        next(&mut carol).await,
        Event::Message {
            from: "carol".into(),
            text: "only here".into()
        }
    );

    bob.close(None).await.unwrap();
    assert_eq!(next(&mut alice).await, Event::Leave { name: "bob".into() });
    carol.close(None).await.unwrap();
    // Wait (bounded) for the server to drop the empty room.
    for _ in 0..100 {
        if state.room_count() == 1 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(state.room_count(), 1, "empty room removed");
    stop.cancel();
}

#[tokio::test]
async fn validation_rate_limit_and_size_limit() {
    let (base, stop, _) = start(Limits {
        rate_burst: 3,
        rate_per_sec: 1,
        max_message_bytes: 256,
        max_text_chars: 10,
        ..Limits::default()
    })
    .await;
    assert!(
        connect_async(format!("{base}/ws/bad%20room?name=x"))
            .await
            .is_err(),
        "HTTP 400 before upgrade"
    );
    let mut c = connect(&base, "r", "dana").await;
    next(&mut c).await; // own join
    c.send(Message::text("   ")).await.unwrap();
    assert_eq!(
        next(&mut c).await,
        Event::Rejected {
            reason: "message must be 1-10 characters".into()
        }
    );
    c.send(Message::binary(vec![1, 2, 3])).await.unwrap();
    assert!(matches!(next(&mut c).await, Event::Rejected { .. }));
    for i in 0..5 {
        c.send(Message::text(format!("m{i}"))).await.unwrap();
    }
    let mut delivered = 0;
    let mut limited = 0;
    for _ in 0..5 {
        match next(&mut c).await {
            Event::Message { .. } => delivered += 1,
            Event::Rejected { reason } if reason == "rate limited" => limited += 1,
            other => panic!("{other:?}"),
        }
    }
    assert_eq!((delivered, limited), (3, 2), "burst of 3, refill 1/s");
    // Oversized frame: the server closes the connection.
    c.send(Message::text("x".repeat(1000))).await.unwrap();
    let end = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            match c.next().await {
                None | Some(Err(_)) | Some(Ok(Message::Close(_))) => return,
                Some(Ok(_)) => {}
            }
        }
    })
    .await;
    assert!(end.is_ok(), "connection closed after oversized message");
    stop.cancel();
}

#[tokio::test]
async fn connection_cap_and_shutdown_close_frames() {
    let (base, stop, _) = start(Limits {
        max_connections: 1,
        ..Limits::default()
    })
    .await;
    let mut only = connect(&base, "r", "eve").await;
    next(&mut only).await;
    let err = connect_async(format!("{base}/ws/r?name=frank"))
        .await
        .unwrap_err();
    assert!(err.to_string().contains("503"), "{err}");
    stop.cancel();
    let frame = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            match only.next().await {
                Some(Ok(Message::Close(f))) => return f,
                None | Some(Err(_)) => return None,
                Some(Ok(_)) => {}
            }
        }
    })
    .await
    .expect("closed in time");
    assert_eq!(frame.map(|f| u16::from(f.code)), Some(1001), "going away");
}
