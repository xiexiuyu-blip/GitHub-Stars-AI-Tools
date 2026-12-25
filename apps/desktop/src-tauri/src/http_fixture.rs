//! 每个夹具独占临时 CA、回环端口和一个工作线程；域名到套接字的映射由受测方决定。

use rcgen::{
    BasicConstraints, CertificateParams, DnType, ExtendedKeyUsagePurpose, IsCa, KeyPair,
    KeyUsagePurpose,
};
use reqwest::blocking::ClientBuilder;
use rustls::{
    crypto::aws_lc_rs, pki_types::PrivatePkcs8KeyDer, ClientConfig, RootCertStore, ServerConfig,
    ServerConnection, StreamOwned,
};
use std::{
    io::{self, BufRead, BufReader, Read, Write},
    net::{Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream},
    sync::{Arc, Mutex},
    thread::{self, JoinHandle},
    time::Duration,
};

const HOSTS: [&str; 5] = [
    "raw.githubusercontent.com",
    "api.github.com",
    "localhost",
    "inbox.test",
    "t.co",
];
const MAX_REQUEST_HEAD: u64 = 64 * 1024;
const MAX_REQUESTS: usize = 128;
const IO_TIMEOUT: Duration = Duration::from_secs(3);

fn certificate_params(name: &str, hosts: Vec<String>) -> CertificateParams {
    let mut params = CertificateParams::new(hosts).expect("测试证书 SAN");
    params.distinguished_name.push(DnType::CommonName, name);
    let now = time::OffsetDateTime::now_utc();
    params.not_before = now - time::Duration::minutes(5);
    params.not_after = now + time::Duration::hours(1);
    params
}

fn tls_configs() -> (ClientConfig, ServerConfig) {
    let mut ca = certificate_params("Transport fixture CA", vec![]);
    ca.is_ca = IsCa::Ca(BasicConstraints::Constrained(0));
    ca.key_usages.push(KeyUsagePurpose::KeyCertSign);
    let ca_key = KeyPair::generate().expect("生成临时 CA 密钥");
    let ca = ca.self_signed(&ca_key).expect("自签临时 CA");

    let mut leaf = certificate_params("Transport fixture", HOSTS.map(str::to_owned).to_vec());
    leaf.key_usages.push(KeyUsagePurpose::DigitalSignature);
    leaf.extended_key_usages
        .push(ExtendedKeyUsagePurpose::ServerAuth);
    let key = KeyPair::generate().expect("生成临时服务端密钥");
    let cert = leaf.signed_by(&key, &ca, &ca_key).expect("签发测试证书");

    let provider = Arc::new(aws_lc_rs::default_provider());
    let mut roots = RootCertStore::empty();
    roots.add(ca.der().clone()).expect("载入夹具 CA");
    let client = ClientConfig::builder_with_provider(Arc::clone(&provider))
        .with_safe_default_protocol_versions()
        .expect("客户端 TLS 版本")
        .with_root_certificates(roots)
        .with_no_client_auth();
    let server = ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .expect("服务端 TLS 版本")
        .with_no_client_auth()
        .with_single_cert(
            vec![cert.der().clone()],
            PrivatePkcs8KeyDer::from(key.serialize_der()).into(),
        )
        .expect("配置测试服务端证书");
    (client, server)
}

#[derive(Default)]
struct State {
    stopped: bool,
    active: Option<TcpStream>,
    requests: Vec<String>,
}

pub(crate) struct TlsFixture {
    addr: SocketAddr,
    client_tls: ClientConfig,
    state: Arc<Mutex<State>>,
    worker: Option<JoinHandle<()>>,
}

impl TlsFixture {
    pub(crate) fn new(reply: impl Fn(&str) -> Vec<u8> + Send + 'static) -> Self {
        let (client_tls, server_tls) = tls_configs();
        let server_tls = Arc::new(server_tls);
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("绑定回环随机端口");
        let addr = listener.local_addr().expect("夹具地址");
        listener.set_nonblocking(true).expect("非阻塞监听");
        let state = Arc::new(Mutex::new(State::default()));
        let shared = Arc::clone(&state);
        let worker = thread::spawn(move || loop {
            let mut state = shared.lock().unwrap();
            state.active = None;
            if state.stopped {
                break;
            }
            match listener.accept() {
                Ok((socket, _)) => {
                    state.active = Some(socket.try_clone().expect("保留关闭连接的句柄"));
                    drop(state);
                    // 验错证书、超时或提前停止读正文都只结束本连接。
                    let _ = serve(socket, Arc::clone(&server_tls), &shared, &reply);
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                    drop(state);
                    thread::park_timeout(Duration::from_millis(5));
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => panic!("回环夹具监听失败：{e}"),
            }
        });
        Self {
            addr,
            client_tls,
            state,
            worker: Some(worker),
        }
    }

    pub(crate) fn addr(&self) -> SocketAddr {
        self.addr
    }

    pub(crate) fn trust(&self, builder: ClientBuilder) -> ClientBuilder {
        // reqwest 0.13 的 tls_certs_only 会追加已配置的根；独立的配置只信当前夹具。
        builder
            .no_proxy()
            .tls_backend_preconfigured(self.client_tls.clone())
    }

    pub(crate) fn requests(&self) -> Vec<String> {
        self.state.lock().unwrap().requests.clone()
    }
}

impl Drop for TlsFixture {
    fn drop(&mut self) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        state.stopped = true;
        if let Some(socket) = state.active.take() {
            let _ = socket.shutdown(Shutdown::Both);
        }
        drop(state);
        if let Some(worker) = self.worker.take() {
            worker.thread().unpark();
            if let Err(panic) = worker.join() {
                if !thread::panicking() {
                    std::panic::resume_unwind(panic);
                }
            }
        }
    }
}

fn serve(
    socket: TcpStream,
    config: Arc<ServerConfig>,
    state: &Mutex<State>,
    reply: &impl Fn(&str) -> Vec<u8>,
) -> io::Result<()> {
    socket.set_nonblocking(false)?;
    socket.set_read_timeout(Some(IO_TIMEOUT))?;
    socket.set_write_timeout(Some(IO_TIMEOUT))?;
    let conn = ServerConnection::new(config).expect("建立测试 TLS 会话");
    let mut tls = StreamOwned::new(conn, socket);
    let mut head = Vec::new();
    let mut reader = BufReader::new((&mut tls).take(MAX_REQUEST_HEAD));
    while !head.ends_with(b"\r\n\r\n") {
        if reader.read_until(b'\n', &mut head)? == 0 {
            return Ok(()); // 不记录不完整或超长的请求头。
        }
    }
    let request = String::from_utf8_lossy(&head);
    {
        let mut state = state.lock().unwrap();
        assert!(state.requests.len() < MAX_REQUESTS, "请求数超过夹具上限");
        state.requests.push(request.to_string());
    }
    // 回调可以延迟响应，但测试线程已经能看到请求行和所有原始头字段。
    let response = reply(&request);
    write_reply(&mut tls, &response)?;
    tls.conn.send_close_notify();
    tls.flush()
}

fn write_reply(out: &mut impl Write, response: &[u8]) -> io::Result<()> {
    // 每条连接只处理一次请求。对完整 HTTP/1.1 头声明关闭，以免客户端抢先复用。
    // 不修正 Content-Length、分块或正文，短读由客户端的 HTTP 层判定。
    if response.starts_with(b"HTTP/1.1 ") {
        if let Some(end) = response.windows(4).position(|s| s == b"\r\n\r\n") {
            let has_connection = response[..end].split(|&b| b == b'\n').skip(1).any(|line| {
                line.get(..11)
                    .is_some_and(|name| name.eq_ignore_ascii_case(b"connection:"))
            });
            if !has_connection {
                out.write_all(&response[..end + 2])?;
                out.write_all(b"Connection: close\r\n")?;
                return out.write_all(&response[end + 2..]);
            }
        }
    }
    out.write_all(response)
}
