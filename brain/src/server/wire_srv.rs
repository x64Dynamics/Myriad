use crate::engine::BrainEngine;
use anyhow::Result;
use myriad_wire::codec::{read_async_frame, write_async_frame};
use myriad_wire::WireMessage;
use std::net::SocketAddr;
use std::sync::Arc;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;

pub async fn run_wire_server(
    engine: Arc<BrainEngine>,
    bind_addr: &str,
) -> Result<(SocketAddr, tokio::task::JoinHandle<()>)> {
    let listener = TcpListener::bind(bind_addr).await?;
    let local_addr = listener.local_addr()?;
    let eng = Arc::clone(&engine);
    let handle = tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let e = Arc::clone(&eng);
            tokio::spawn(async move {
                let _ = handle_wire_client(e, stream).await;
            });
        }
    });
    Ok((local_addr, handle))
}

async fn handle_wire_client(engine: Arc<BrainEngine>, stream: TcpStream) -> Result<()> {
    let (mut rd, mut wr) = stream.into_split();

    let (op, pay) = read_async_frame(&mut rd).await?;
    let WireMessage::Hello {
        bot_id,
        bot_name,
        body_kind,
        mc_version,
        loader,
        role_preset,
        ..
    } = WireMessage::decode_payload(op, &pay)?
    else {
        anyhow::bail!("first frame on wire must be Hello");
    };

    let (safety_profile, kinematics) = {
        let s = engine.safety.read();
        (s.profile.as_str().to_string(), s.kinematics.clone())
    };
    let welcome = WireMessage::Welcome {
        session_id: uuid::Uuid::new_v4().to_string(),
        autonomy_profile: safety_profile,
        kinematics,
    };
    write_async_frame(&mut wr, welcome.opcode(), &welcome.encode_payload()).await?;

    let (tx, mut rx) = mpsc::unbounded_channel::<WireMessage>();
    engine.register_bot(
        bot_id,
        bot_name.clone(),
        body_kind,
        mc_version,
        loader,
        role_preset,
        tx,
    );

    let write_task = tokio::spawn(async move {
        while let Some(msg) = rx.recv().await {
            if write_async_frame(&mut wr, msg.opcode(), &msg.encode_payload()).await.is_err() {
                break;
            }
        }
    });

    while let Ok((opcode, payload)) = read_async_frame(&mut rd).await {
        if let Ok(msg) = WireMessage::decode_payload(opcode, &payload) {
            match msg {
                WireMessage::ChatInbound { sender, message, sender_pos, dimension, .. } => {
                    if !engine.should_ignore_inbound_wire_chat(&sender, &message) {
                        let eng = Arc::clone(&engine);
                        tokio::spawn(async move {
                            let _ = eng.process_command(&sender, &message, sender_pos, &dimension).await;
                        });
                    }
                }
                other => {
                    if let Some(replies) = engine.handle_wire_message(&bot_name, other) {
                        if let Some(sender) = engine.bot_senders.get(&bot_name) {
                            for r in replies {
                                let _ = sender.send(r);
                            }
                        }
                    }
                }
            }
        }
    }

    engine.unregister_bot(&bot_name);
    write_task.abort();
    Ok(())
}
