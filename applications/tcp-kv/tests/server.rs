//! Real server on an ephemeral port.
use std::time::Duration;
use tcp_kv::protocol::{Request, Response, read_frame, write_frame};
use tcp_kv::{Client, ClientError, Config, run};
use tokio::io::AsyncWriteExt;
use tokio::net::{TcpListener, TcpStream};
use tokio_util::sync::CancellationToken;

async fn start(
    cfg: Config,
) -> (
    std::net::SocketAddr,
    CancellationToken,
    tokio::task::JoinHandle<std::io::Result<()>>,
) {
    let l = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = l.local_addr().expect("addr");
    let stop = CancellationToken::new();
    let h = tokio::spawn(run(l, cfg, stop.clone()));
    (addr, stop, h)
}

const T: Duration = Duration::from_secs(5);

#[tokio::test]
async fn set_get_del_and_concurrent_clients() {
    let (addr, stop, h) = start(Config::default()).await;
    let mut c = Client::connect(addr, T).await.unwrap();
    assert_eq!(
        c.call(&Request::Ping).await.unwrap(),
        Response::Ok(Some(b"PONG".to_vec()))
    );
    assert_eq!(
        c.call(&Request::Set(b"k".to_vec(), b"v".to_vec()))
            .await
            .unwrap(),
        Response::Ok(None)
    );
    assert_eq!(
        c.call(&Request::Get(b"k".to_vec())).await.unwrap(),
        Response::Ok(Some(b"v".to_vec()))
    );
    assert_eq!(
        c.call(&Request::Del(b"k".to_vec())).await.unwrap(),
        Response::Ok(None)
    );
    assert_eq!(
        c.call(&Request::Get(b"k".to_vec())).await.unwrap(),
        Response::NotFound
    );

    let mut tasks = tokio::task::JoinSet::new();
    for i in 0..50u32 {
        tasks.spawn(async move {
            let mut c = Client::connect(addr, T).await.unwrap();
            let k = i.to_be_bytes().to_vec();
            c.call(&Request::Set(k.clone(), k.clone())).await.unwrap();
            assert_eq!(
                c.call(&Request::Get(k.clone())).await.unwrap(),
                Response::Ok(Some(k))
            );
        });
    }
    while let Some(r) = tasks.join_next().await {
        r.unwrap();
    }
    stop.cancel();
    h.await.unwrap().unwrap();
}

#[tokio::test]
async fn limits_are_enforced() {
    let (addr, stop, h) = start(Config {
        max_connections: 1,
        max_keys: 1,
        ..Config::default()
    })
    .await;
    let mut first = Client::connect(addr, T).await.unwrap();
    first
        .call(&Request::Set(b"a".to_vec(), b"1".to_vec()))
        .await
        .unwrap();
    assert!(
        matches!(first.call(&Request::Set(b"b".to_vec(), b"2".to_vec())).await, Err(ClientError::Server(m)) if m == "key limit reached")
    );
    first
        .call(&Request::Set(b"a".to_vec(), b"3".to_vec()))
        .await
        .unwrap(); // overwrite allowed

    let mut second = TcpStream::connect(addr).await.unwrap();
    let busy = read_frame(&mut second).await.unwrap().unwrap();
    assert_eq!(
        Response::decode(&busy).unwrap(),
        Response::Error("server busy".into())
    );

    stop.cancel();
    h.await.unwrap().unwrap();
}

#[tokio::test]
async fn bad_input_affects_only_that_connection() {
    let (addr, stop, h) = start(Config::default()).await;
    // Oversized frame announcement: server closes that connection without allocating, keeps running.
    let mut raw = TcpStream::connect(addr).await.unwrap();
    raw.write_all(&u32::MAX.to_be_bytes()).await.unwrap();
    assert!(
        read_frame(&mut raw).await.unwrap().is_none(),
        "closed without a response"
    );
    let mut ok = Client::connect(addr, T).await.unwrap();
    assert!(ok.call(&Request::Ping).await.is_ok());

    // Malformed payload gets an error response, and the connection stays usable.
    let mut raw = TcpStream::connect(addr).await.unwrap();
    write_frame(&mut raw, b"Zjunk").await.unwrap();
    let r = Response::decode(&read_frame(&mut raw).await.unwrap().unwrap()).unwrap();
    assert_eq!(r, Response::Error("malformed request".into()));
    write_frame(&mut raw, &Request::Ping.encode().unwrap())
        .await
        .unwrap();
    assert!(read_frame(&mut raw).await.unwrap().is_some());
    stop.cancel();
    h.await.unwrap().unwrap();
}

#[tokio::test]
async fn idle_connections_are_closed_and_shutdown_is_prompt() {
    let (addr, stop, h) = start(Config {
        idle_timeout: Duration::from_millis(100),
        ..Config::default()
    })
    .await;
    let mut idle = TcpStream::connect(addr).await.unwrap();
    let closed = tokio::time::timeout(T, read_frame(&mut idle))
        .await
        .unwrap()
        .unwrap();
    assert!(closed.is_none(), "server closed the idle connection");

    let _open = Client::connect(addr, T).await.unwrap(); // idle client must not delay shutdown
    stop.cancel();
    tokio::time::timeout(Duration::from_secs(2), h)
        .await
        .expect("prompt shutdown")
        .unwrap()
        .unwrap();
    assert!(TcpStream::connect(addr).await.is_err(), "listener closed");
}
