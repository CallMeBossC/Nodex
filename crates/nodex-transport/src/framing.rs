use anyhow::{anyhow, Context, Result};
use nodex_protocol::{StreamKind, MAX_CONTROL_FRAME_BYTES};
use quinn::{RecvStream, SendStream};
use serde::{de::DeserializeOwned, Serialize};

pub async fn write_stream_kind(send: &mut SendStream, kind: StreamKind) -> Result<()> {
    send.write_all(&[kind as u8])
        .await
        .context("write stream kind byte")
}

pub async fn read_stream_kind(recv: &mut RecvStream) -> Result<StreamKind> {
    let mut b = [0u8; 1];
    recv.read_exact(&mut b)
        .await
        .context("read stream kind byte")?;
    StreamKind::try_from(b[0]).map_err(|_| anyhow!("unknown stream kind: {}", b[0]))
}

pub async fn write_framed<T: Serialize>(send: &mut SendStream, msg: &T) -> Result<()> {
    let bytes = bincode::serialize(msg).context("serialize framed message")?;
    if bytes.len() > MAX_CONTROL_FRAME_BYTES {
        return Err(anyhow!("framed message too large: {} bytes", bytes.len()));
    }
    let len = (bytes.len() as u32).to_be_bytes();
    send.write_all(&len).await.context("write frame length")?;
    send.write_all(&bytes)
        .await
        .context("write frame payload")?;
    Ok(())
}

pub async fn read_framed<T: DeserializeOwned>(recv: &mut RecvStream) -> Result<T> {
    let mut len_buf = [0u8; 4];
    recv.read_exact(&mut len_buf)
        .await
        .context("read frame length")?;
    let len = u32::from_be_bytes(len_buf) as usize;
    if len > MAX_CONTROL_FRAME_BYTES {
        return Err(anyhow!("incoming frame exceeds limit: {len} bytes"));
    }
    let mut payload = vec![0u8; len];
    recv.read_exact(&mut payload)
        .await
        .context("read frame payload")?;
    bincode::deserialize(&payload).context("deserialize framed message")
}
