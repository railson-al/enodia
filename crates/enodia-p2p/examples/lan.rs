//! Two devices on two machines, for `scripts/p2p-networks.sh`. Pairs, then
//! syncs a record each way. Throwaway data only.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::time::{Duration, Instant};

use enodia_core::{
    domain::RecordKind,
    ports::{Change, Record, RecordRepository},
};
use enodia_p2p::{Address, Node, PairingHost, Relay, pairing_connect};
use enodia_storage::Store;
use enodia_sync::{
    DeviceIdentity, SyncEngine, SyncedLibrary,
    pairing::{PairingCode, invite, join},
};
use enodia_vault::Vault;
use uuid::Uuid;
use zeroize::Zeroizing;

const PORT: u16 = 41_000;

async fn put(library: &SyncedLibrary, text: &str) {
    let record = Record {
        kind: RecordKind::Snippet,
        id: Uuid::new_v4(),
        payload: Zeroizing::new(text.as_bytes().to_vec()),
    };
    library.commit(vec![Change::Put(record)]).await.unwrap();
}

async fn wait_for(library: &SyncedLibrary, count: usize) {
    let found = async {
        while library.list(RecordKind::Snippet).await.unwrap().len() < count {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    tokio::time::timeout(Duration::from_secs(60), found)
        .await
        .unwrap();
}

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path()).await.unwrap();
    let vault = Vault::default();
    vault.create(Some("throwaway"), None).unwrap();
    let engine = SyncEngine::new(store.clone(), vault.clone());
    let library = SyncedLibrary::new(store, vault);
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["host", ref relay @ ..] => {
            let relay: Option<Relay> = relay.first().map(|url| url.parse().unwrap());
            engine.enable("Host").await.unwrap();
            put(&library, "from the host").await;
            let code = PairingCode::generate().unwrap();
            let host = PairingHost::open(&code, PORT, relay.clone()).await.unwrap();
            // Gives the relay a moment, then tells the script what to type.
            tokio::time::sleep(Duration::from_secs(2)).await;
            println!("CODE {}", code.reveal().as_str());
            println!("ADDRESS {}", host.address());
            let channel = host.accept().await.unwrap();
            let end = channel.connection();
            let request = invite(&code, channel).await.unwrap();
            let device = request.device.clone();
            let welcome = engine.add_device(device, &request.name).await.unwrap();
            request.accept(&welcome).await.unwrap();
            end.delivered().await;
            host.close().await;
            let (node, mut events) = Node::start(engine, PORT, relay.as_ref()).await.unwrap();
            tokio::spawn(async move { while events.recv().await.is_some() {} });
            wait_for(&library, 2).await;
            tokio::time::sleep(Duration::from_secs(1)).await;
            node.stop().await;
            println!("HOST OK");
        }
        ["join", code, ref address @ ..] => {
            let address: Address = address.join(" ").parse().unwrap();
            let code = PairingCode::parse(code).unwrap();
            let identity = DeviceIdentity::generate("Guest").unwrap();
            let started = Instant::now();
            let channel = pairing_connect(&code, &address).await.unwrap();
            println!("reached in {:?}", started.elapsed());
            let welcome = join(&code, &identity, channel)
                .await
                .unwrap()
                .finish()
                .await
                .unwrap();
            engine.join(identity, welcome).await.unwrap();
            put(&library, "from the guest").await;
            let members = engine.status().await.unwrap().unwrap().members;
            let host = members.into_iter().find(|m| m.name == "Host").unwrap();
            let (node, mut events) = Node::start(engine, PORT, address.relay.as_ref())
                .await
                .unwrap();
            tokio::spawn(async move { while events.recv().await.is_some() {} });
            for attempt in 0.. {
                let started = Instant::now();
                match node.sync(&host.device, &address).await {
                    Ok(report) => {
                        println!("synced in {:?}: {report:?}", started.elapsed());
                        break;
                    }
                    Err(error) if attempt == 10 => panic!("{error}"),
                    Err(_) => tokio::time::sleep(Duration::from_millis(500)).await,
                }
            }
            wait_for(&library, 2).await;
            node.stop().await;
            println!("GUEST OK");
        }
        _ => panic!("usage: lan host [relay] | lan join CODE ADDRESS..."),
    }
}
