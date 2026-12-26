// send_tests.rs - the counted sending of `exec_counted` over a real SSH connection on this PC: a small server takes a command's input slowly, as a radio writing its flash does, and answers with its md5
use super::*;
use russh::server::{self, Auth, ChannelOpenHandle, Msg};
use russh::{Channel, ChannelId};
use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicUsize, Ordering};

struct Slow {
    taken: Arc<AtomicUsize>,
    bytes: Vec<u8>,
}

impl server::Handler for Slow {
    type Error = russh::Error;

    async fn auth_password(&mut self, _: &str, _: &str) -> Result<Auth, Self::Error> {
        Ok(Auth::Accept)
    }

    async fn channel_open_session(&mut self, _: Channel<Msg>, reply: ChannelOpenHandle, _: &mut server::Session) -> Result<(), Self::Error> {
        reply.accept().await;
        Ok(())
    }

    async fn data(&mut self, _: ChannelId, data: &[u8], _: &mut server::Session) -> Result<(), Self::Error> {
        tokio::time::sleep(Duration::from_millis(2)).await;
        self.bytes.extend_from_slice(data);
        self.taken.store(self.bytes.len(), Ordering::SeqCst);
        Ok(())
    }

    async fn channel_eof(&mut self, channel: ChannelId, session: &mut server::Session) -> Result<(), Self::Error> {
        session.data(channel, format!("{:x}", md5::compute(&self.bytes)).into_bytes())?;
        session.exit_status_request(channel, 0)?;
        session.close(channel)?;
        self.bytes.clear();
        Ok(())
    }
}

/// Every byte arrives, in order; the count adds up to all of them, and on its way it is never far ahead of what the
/// other side has taken.
#[test]
fn what_is_sent_is_counted_as_it_goes() {
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let taken = Arc::new(AtomicUsize::new(0));
    let bytes: Vec<u8> = (0..3_000_017u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8).collect();
    runtime.block_on(async {
        let key = russh::keys::PrivateKey::from(russh::keys::ssh_key::private::Ed25519Keypair::from_seed(&[7; 32]));
        let config = Arc::new(server::Config { keys: vec![key], window_size: 65536, maximum_packet_size: 32768, ..Default::default() });
        let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let slow = Slow { taken: taken.clone(), bytes: Vec::new() };
        tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            if let Ok(running) = server::run_stream(config, stream, slow).await {
                let _ = running.await;
            }
        });
        let ours = Arc::new(client::Config { preferred: preferred(), ..Default::default() });
        let mut session = client::connect(ours, (Ipv4Addr::LOCALHOST, port), Accept).await.unwrap();
        assert!(session.authenticate_password("root", "any").await.unwrap().success());

        let (sent, ahead, calls) = (Cell::new(0), RefCell::new(0), Cell::new(0));
        let count = |n: usize| {
            sent.set(sent.get() + n);
            calls.set(calls.get() + 1);
            let mut most = ahead.borrow_mut();
            *most = (*most).max(sent.get() - taken.load(Ordering::SeqCst));
        };
        let (code, out) = exec_counted(&session, "take it", Some(&bytes), 60, &|_| false, &count).await.unwrap();
        assert_eq!((code, String::from_utf8(out).unwrap()), (Some(0), format!("{:x}", md5::compute(&bytes))));
        assert_eq!(sent.get(), bytes.len());
        println!("{} counts, never more than {} bytes ahead of the other side", calls.get(), ahead.borrow());
        assert!(calls.get() > 100 && *ahead.borrow() < 400_000, "{} counts, {} bytes ahead", calls.get(), ahead.borrow());

        // the sending without a counter arrives the same
        let (code, out) = exec(&session, "take it", Some(&bytes[..100_001]), 60, &|_| false).await.unwrap();
        assert_eq!((code, String::from_utf8(out).unwrap()), (Some(0), format!("{:x}", md5::compute(&bytes[..100_001]))));
    });
}
