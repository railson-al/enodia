//! Thousands of damaged inputs for everything that reads bytes from outside.
//! The generator is seeded, so a failure repeats. It complements coverage
//! guided fuzzing and does not replace it.
#![allow(clippy::unwrap_used)]

use enodia_core::{ErrorCode, domain::Credential};
use enodia_p2p::Address;
use enodia_protocol::{
    Envelope, Epoch, Header, SCHEMA, VersionVector,
    api::{ManagedControl, Page, Push, audience},
    from_bytes, to_bytes,
};
use enodia_sync::{DeviceIdentity, pairing::PairingCode};
use uuid::Uuid;

/// SplitMix64.
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn below(&mut self, limit: usize) -> usize {
        usize::try_from(self.next() % limit.max(1) as u64).unwrap()
    }

    /// Flips, cuts, repeats and splices, as a fuzzer would.
    fn damage(&mut self, sample: &[u8]) -> Vec<u8> {
        let mut out = sample.to_vec();
        for _ in 0..=self.below(4) {
            let at = self.below(out.len());
            match self.below(6) {
                0 if !out.is_empty() => out[at] ^= 1 << self.below(8),
                1 if !out.is_empty() => out[at] = [0, 0x7f, 0x80, 0xff][self.below(4)],
                2 => out.truncate(at),
                3 => out.insert(at, self.next().to_le_bytes()[0]),
                4 => {
                    let end = (at + self.below(40)).min(out.len());
                    let part = out[at..end].to_vec();
                    out.splice(at..at, part);
                }
                _ => {
                    let end = (at + self.below(8)).min(out.len());
                    out.drain(at..end);
                }
            }
        }
        out
    }
}

fn each(seed: u64, count: usize, sample: &[u8], check: impl Fn(&[u8])) {
    let mut random = Random(seed);
    for _ in 0..count {
        check(&random.damage(sample));
    }
}

#[test]
fn damaged_messages_are_refused_and_never_verify() {
    let author = DeviceIdentity::generate("Author").unwrap();
    let device = author.device();
    let mut version = VersionVector::default();
    version.set(device.id, 3);
    let header = Header {
        op_id: Uuid::new_v4(),
        entity_id: Uuid::new_v4(),
        control: false,
        device_id: device.id,
        sequence: 3,
        version,
        epoch: Epoch {
            number: 1,
            id: Uuid::new_v4(),
        },
        schema: SCHEMA,
    };
    let envelope = Envelope::sign(header, vec![7; 90], &author.signing_key()).unwrap();
    each(1, 20_000, &to_bytes(&envelope).unwrap(), |bytes| {
        if let Ok(read) = from_bytes::<Envelope>(bytes)
            && read != envelope
        {
            assert!(read.verify(&device.signing).is_err());
        }
    });
    let page = Page {
        log_id: Uuid::new_v4(),
        envelopes: vec![envelope.clone(), envelope.clone()],
        next: 2,
        head: 2,
    };
    each(2, 20_000, &to_bytes(&page).unwrap(), |bytes| {
        let _ = from_bytes::<Page>(bytes);
        let _ = from_bytes::<Push>(bytes);
    });
    // A length of 2^60 must not be believed before the data is there.
    assert!(from_bytes::<Push>(&[0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x10]).is_err());
}

#[test]
fn damaged_text_never_panics() {
    let control = br#"{"type":"attach","cursor":12,"cols":80,"rows":24}"#;
    each(3, 10_000, control, |bytes| {
        let _ = serde_json::from_slice::<ManagedControl>(bytes);
    });
    let address = "192.168.0.10:41000 [fd00::1]:41000 relay=https://relay.example.com";
    each(4, 10_000, address.as_bytes(), |bytes| {
        let text = String::from_utf8_lossy(bytes);
        if let Ok(read) = text.parse::<Address>() {
            assert_eq!(read.to_string().parse::<Address>().unwrap(), read);
        }
        let _ = audience(&text);
    });
    let code = PairingCode::generate().unwrap().reveal();
    each(5, 10_000, code.as_bytes(), |bytes| {
        let _ = PairingCode::parse(&String::from_utf8_lossy(bytes));
    });
    let metrics = b"@os\nLinux\n@stat\ncpu  1 2 3 4 5 6 7 8\n@memory\nMemTotal: 10 kB\n\
        MemAvailable: 5 kB\n@load\n0.1 0.2 0.3\n@uptime\n12.5 1\n@disk\n/dev/sda1 10 5 5 50% /\n";
    each(6, 20_000, metrics, |bytes| {
        if let Ok((read, _)) = enodia_monitor::parse(bytes, None) {
            for usage in read
                .memory
                .iter()
                .chain(read.disks.iter().map(|d| &d.usage))
            {
                assert!((0.0..=100.0).contains(&usage.percent));
            }
        }
    });
}

#[test]
fn damaged_openssh_files_never_panic() {
    let home = tempfile::tempdir().unwrap();
    let file = home.path().join("config");
    let config =
        b"Include other\nHost web db*\n  HostName %h.example.com\n  User root\n  Port 2222\n\
        IdentityFile ~/.ssh/id_ed25519\nMatch exec \"true\"\n  ProxyCommand nc %h %p\n";
    each(7, 1_500, config, |bytes| {
        std::fs::write(&file, bytes).unwrap();
        let _ = enodia_ssh::config::parse(&file, home.path(), true);
    });
    let known = b"[web.example]:2222 ssh-ed25519 \
        AAAAC3NzaC1lZDI1NTE5AAAAIJdD7y3aLq454yWBdwLWbieU1ebz9/cu7/QEXn9OIeZJ\n\
        |1|abc=|def= ssh-rsa AAAA\n";
    each(8, 1_500, known, |bytes| {
        std::fs::write(&file, bytes).unwrap();
        let _ = enodia_ssh::config::known_host(&file, "web.example", 2222);
    });
    let generated = enodia_ssh::keys::generate("test").unwrap();
    let Credential::Key { private_key, .. } = &generated else {
        unreachable!()
    };
    each(9, 3_000, private_key.as_bytes(), |bytes| {
        let _ = enodia_ssh::keys::import(&String::from_utf8_lossy(bytes), None);
    });
}

/// Few rounds, because each one may derive a key on purpose slowly.
#[test]
fn a_damaged_backup_never_opens() {
    let plain = b"{\"records\":[]}";
    let file = enodia_vault::backup::encrypt("a long passphrase", plain).unwrap();
    each(10, 60, &file, |bytes| {
        match enodia_vault::backup::decrypt("a long passphrase", bytes) {
            // Only damage to spaces between fields has no effect.
            Ok(read) => assert_eq!(read.as_slice(), plain),
            Err(error) => assert!(
                matches!(
                    error.code,
                    ErrorCode::InvalidInput | ErrorCode::WrongPassword | ErrorCode::Unsupported
                ),
                "{error:?}"
            ),
        }
    });
}
