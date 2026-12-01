use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};

use postio_account::discovery::{CancelToken, DiscoveryTransport, PimalayaTransport};
use postio_model::egress::{EgressEvent, EgressSink, EgressSubsystem};

#[derive(Default)]
struct Recorded(Mutex<Vec<EgressEvent>>);

impl EgressSink for Recorded {
    fn record(&self, event: EgressEvent) {
        self.0.lock().expect("never poisoned").push(event);
    }
}

const SRV: u16 = 33;

fn resolver_with_one_srv(srv_name: &'static str, target_port: u16) -> u16 {
    let socket = TcpListener::bind("127.0.0.1:0").expect("a loopback port");
    let port = socket.local_addr().expect("its address").port();
    std::thread::spawn(move || {
        for stream in socket.incoming().flatten() {
            std::thread::spawn(move || answer_queries(stream, srv_name, target_port));
        }
    });
    port
}

fn answer_queries(mut stream: TcpStream, srv_name: &str, target_port: u16) {
    loop {
        let mut length = [0u8; 2];
        if stream.read_exact(&mut length).is_err() {
            return;
        }
        let mut query = vec![0u8; u16::from_be_bytes(length) as usize];
        if stream.read_exact(&mut query).is_err() {
            return;
        }
        let response = respond(&query, srv_name, target_port);
        let framed = [&(response.len() as u16).to_be_bytes()[..], &response].concat();
        if stream.write_all(&framed).is_err() {
            return;
        }
    }
}

fn respond(query: &[u8], srv_name: &str, target_port: u16) -> Vec<u8> {
    let mut labels = Vec::new();
    let mut at = 12;
    while query[at] != 0 {
        let length = query[at] as usize;
        labels.push(String::from_utf8_lossy(&query[at + 1..at + 1 + length]).into_owned());
        at += 1 + length;
    }
    let question_end = at + 5;
    let qtype = u16::from_be_bytes([query[at + 1], query[at + 2]]);
    let asked_for_ours = qtype == SRV && labels.join(".").eq_ignore_ascii_case(srv_name);

    let mut response = query[..question_end].to_vec();
    response[2] = 0x81;
    response[3] = 0x80;
    response[6..8].copy_from_slice(&u16::from(asked_for_ours).to_be_bytes());
    response[8..12].fill(0);
    if asked_for_ours {
        let mut rdata = Vec::new();
        rdata.extend_from_slice(&0u16.to_be_bytes());
        rdata.extend_from_slice(&0u16.to_be_bytes());
        rdata.extend_from_slice(&target_port.to_be_bytes());
        rdata.extend_from_slice(b"\x09localhost\x00");
        response.extend_from_slice(&[0xc0, 0x0c]);
        response.extend_from_slice(&SRV.to_be_bytes());
        response.extend_from_slice(&1u16.to_be_bytes());
        response.extend_from_slice(&60u32.to_be_bytes());
        response.extend_from_slice(&(rdata.len() as u16).to_be_bytes());
        response.extend_from_slice(&rdata);
    }
    response
}

#[tokio::test]
async fn caldav_discovery_logs_the_resolver_and_the_server_it_named() {
    let server = TcpListener::bind("127.0.0.1:0").expect("a loopback port");
    let server_port = server.local_addr().expect("its address").port();
    std::thread::spawn(move || {
        for stream in server.incoming().flatten() {
            drop(stream);
        }
    });
    let dns_port = resolver_with_one_srv("_caldavs._tcp.example.org", server_port);
    let sink = Arc::new(Recorded::default());
    let transport = PimalayaTransport::with_resolver(
        format!("tcp://127.0.0.1:{dns_port}")
            .parse()
            .expect("a resolver URL"),
    )
    .with_egress(sink.clone());

    let found = transport.caldav("example.org", &CancelToken::new()).await;

    assert!(
        found.is_err(),
        "the named server never finishes a TLS handshake: {found:?}"
    );
    let events = sink.0.lock().expect("never poisoned").clone();
    let reached: Vec<(String, u16)> = events
        .iter()
        .map(|event| (event.host.clone(), event.port))
        .collect();
    assert!(
        reached.contains(&("127.0.0.1".to_owned(), dns_port)),
        "the SRV and TXT lookups: {reached:?}"
    );
    assert!(
        reached.contains(&("localhost".to_owned(), server_port)),
        "the server the SRV record named: {reached:?}"
    );
    assert!(
        events
            .iter()
            .all(|event| event.subsystem == EgressSubsystem::Discovery
                && event.account.is_none()
                && ["127.0.0.1", "localhost"].contains(&event.host.as_str())),
        "nothing else left the machine: {reached:?}"
    );
}
