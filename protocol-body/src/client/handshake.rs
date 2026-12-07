use crate::auth::{
    encrypt_rsa_pkcs1_v15, join_mojang_session, minecraft_sha1_hexdigest, parse_spki_rsa_public_key,
};
use crate::codec::{read_mc_string, read_mc_varint, write_mc_string, write_mc_varint, AesCfb8Cipher};
use crate::legacy_1710::{encode_custom_payload_1710, handle_fml_hs_packet};
use crate::mock_mc_server::{read_framed_mc_packet_enc, write_framed_mc_packet_enc};
use crate::physics::PhysicsBodyState;
use crate::schema::ProtocolSchema;
use anyhow::Result;
use tokio::net::TcpStream;

use super::inbound::{decode_play_packet, McInbound};
use super::{apply_teleport_packet, offline_player_uuid, parse_host_port, ProtocolBotConfig};

pub struct ConnectedSession {
    pub stream: TcpStream,
    pub comp_thresh: Option<usize>,
    pub enc_cipher: Option<AesCfb8Cipher>,
    pub dec_cipher: Option<AesCfb8Cipher>,
    pub physics: PhysicsBodyState,
    pub early_inbound: Vec<McInbound>,
}

pub fn build_client_information_1211() -> Vec<u8> {
    let mut body = Vec::with_capacity(32);
    write_mc_string(&mut body, "en_us");
    body.push(8); // view distance
    write_mc_varint(&mut body, 0); // ChatVisibility.FULL
    body.push(1); // chatColors
    body.push(0x7F); // modelCustomisation (all parts visible)
    write_mc_varint(&mut body, 1); // HumanoidArm.RIGHT
    body.push(0); // textFilteringEnabled
    body.push(1); // allowsListing
    body
}

pub async fn perform_mc_handshake(config: &ProtocolBotConfig, schema: &ProtocolSchema) -> Result<ConnectedSession> {
    let mut mc_stream = TcpStream::connect(&config.mc_addr).await?;
    let mut comp_thresh: Option<usize> = None;
    let mut enc_cipher: Option<AesCfb8Cipher> = None;
    let mut dec_cipher: Option<AesCfb8Cipher> = None;

    let (hs_host, hs_port) = parse_host_port(&config.mc_addr);
    let mut hs_body = Vec::new();
    write_mc_varint(&mut hs_body, schema.protocol_version);
    write_mc_string(&mut hs_body, &hs_host);
    hs_body.extend_from_slice(&hs_port.to_be_bytes());
    write_mc_varint(&mut hs_body, 2);
    write_framed_mc_packet_enc(
        &mut mc_stream,
        schema.c2s_id("handshake"),
        &hs_body,
        comp_thresh,
        &mut enc_cipher,
    )
    .await?;

    let mut ls_body = Vec::new();
    write_mc_string(&mut ls_body, &config.bot_name);
    let uuid = offline_player_uuid(&config.bot_name);
    if schema.has_configuration_state || schema.protocol_version >= 759 {
        ls_body.extend_from_slice(uuid.as_bytes());
    }
    write_framed_mc_packet_enc(
        &mut mc_stream,
        schema.c2s_id("login_start"),
        &ls_body,
        comp_thresh,
        &mut enc_cipher,
    )
    .await?;

    let mut physics = PhysicsBodyState::default();
    let mut early_inbound = Vec::new();
    let mut in_play = false;

    loop {
        let (pid, body) =
            read_framed_mc_packet_enc(&mut mc_stream, comp_thresh, &mut dec_cipher).await?;
        if !in_play {
            if pid == schema.s2c_id("login_disconnect") {
                let mut off = 0usize;
                let reason = read_mc_string(&body, &mut off).unwrap_or_else(|_| "disconnected".into());
                anyhow::bail!("login rejected by server: {reason}");
            } else if pid == schema.s2c_id("encryption_request") {
                let mut off = 0usize;
                let server_id = read_mc_string(&body, &mut off)?;
                let key_len = read_mc_varint(&body, &mut off).unwrap_or(0).max(0) as usize;
                let pub_key_der = body.get(off..off + key_len).unwrap_or(&[]).to_vec();
                off += key_len;
                let tok_len = read_mc_varint(&body, &mut off).unwrap_or(0).max(0) as usize;
                let verify_token = body.get(off..off + tok_len).unwrap_or(&[]).to_vec();
                off += tok_len;
                let should_auth = if off < body.len() { body[off] != 0 } else { true };

                let shared_secret = *uuid::Uuid::new_v4().as_bytes();
                if should_auth {
                    if let Some(ref token) = config.access_token {
                        let session_url = std::env::var("MYRIAD_SESSION_URL")
                            .unwrap_or_else(|_| "https://sessionserver.mojang.com".to_string());
                        let hash = minecraft_sha1_hexdigest(&server_id, &shared_secret, &pub_key_der);
                        join_mojang_session(&session_url, token, &uuid.simple().to_string(), &hash).await?;
                    }
                }

                let (modulus, exponent) = parse_spki_rsa_public_key(&pub_key_der)?;
                let enc_secret = encrypt_rsa_pkcs1_v15(&modulus, &exponent, &shared_secret, b"myr-sec")?;
                let enc_token = encrypt_rsa_pkcs1_v15(&modulus, &exponent, &verify_token, b"myr-tok")?;

                let mut resp_body = Vec::new();
                write_mc_varint(&mut resp_body, enc_secret.len() as i32);
                resp_body.extend_from_slice(&enc_secret);
                write_mc_varint(&mut resp_body, enc_token.len() as i32);
                resp_body.extend_from_slice(&enc_token);

                write_framed_mc_packet_enc(&mut mc_stream, 0x01, &resp_body, comp_thresh, &mut enc_cipher)
                    .await?;
                enc_cipher = Some(AesCfb8Cipher::new(&shared_secret)?);
                dec_cipher = Some(AesCfb8Cipher::new(&shared_secret)?);
            } else if pid == schema.s2c_id("set_compression") {
                let mut off = 0usize;
                let thresh = read_mc_varint(&body, &mut off)?;
                if thresh >= 0 {
                    comp_thresh = Some(thresh as usize);
                }
            } else if pid == schema.s2c_id("login_success") {
                if schema.has_configuration_state {
                    write_framed_mc_packet_enc(
                        &mut mc_stream,
                        schema.c2s_id("login_acknowledged"),
                        &[],
                        comp_thresh,
                        &mut enc_cipher,
                    )
                    .await?;
                    let cinfo = build_client_information_1211();
                    write_framed_mc_packet_enc(&mut mc_stream, 0x00, &cinfo, comp_thresh, &mut enc_cipher)
                        .await?;
                    loop {
                        let (cpid, cbody) = read_framed_mc_packet_enc(
                            &mut mc_stream,
                            comp_thresh,
                            &mut dec_cipher,
                        )
                        .await?;
                        if cpid == 0x0E {
                            write_framed_mc_packet_enc(
                                &mut mc_stream,
                                0x07,
                                &[0x00],
                                comp_thresh,
                                &mut enc_cipher,
                            )
                            .await?;
                        } else if cpid == 0x04 {
                            write_framed_mc_packet_enc(
                                &mut mc_stream,
                                0x04,
                                &cbody,
                                comp_thresh,
                                &mut enc_cipher,
                            )
                            .await?;
                        } else if cpid == 0x05 {
                            write_framed_mc_packet_enc(
                                &mut mc_stream,
                                0x05,
                                &cbody,
                                comp_thresh,
                                &mut enc_cipher,
                            )
                            .await?;
                        } else if cpid == schema.s2c_id("config_finish") {
                            write_framed_mc_packet_enc(
                                &mut mc_stream,
                                schema.c2s_id("config_finish"),
                                &[],
                                comp_thresh,
                                &mut enc_cipher,
                            )
                            .await?;
                            break;
                        }
                    }
                    let cinfo_play = build_client_information_1211();
                    let _ = write_framed_mc_packet_enc(
                        &mut mc_stream,
                        0x0A,
                        &cinfo_play,
                        comp_thresh,
                        &mut enc_cipher,
                    )
                    .await;
                }
                in_play = true;
            }
        } else if pid == schema.s2c_id("keep_alive") {
            write_framed_mc_packet_enc(
                &mut mc_stream,
                schema.c2s_id("keep_alive"),
                &body,
                comp_thresh,
                &mut enc_cipher,
            )
            .await?;
        } else if schema.has_configuration_state && pid == 0x0C {
            write_framed_mc_packet_enc(
                &mut mc_stream,
                0x08,
                &20.0f32.to_be_bytes(),
                comp_thresh,
                &mut enc_cipher,
            )
            .await?;
        } else if !schema.has_configuration_state && schema.protocol_version == 5 && pid == 0x3F {
            let mut off = 0usize;
            if let Ok(channel) = read_mc_string(&body, &mut off) {
                if channel == "FML|HS" && off + 2 <= body.len() {
                    let plen = i16::from_be_bytes([body[off], body[off + 1]]).max(0) as usize;
                    off += 2;
                    let payload = body.get(off..off + plen).unwrap_or(&[]);
                    for (reply_ch, reply_data) in handle_fml_hs_packet(payload) {
                        let pkt = encode_custom_payload_1710(&reply_ch, &reply_data);
                        let _ = write_framed_mc_packet_enc(
                            &mut mc_stream,
                            0x17,
                            &pkt,
                            comp_thresh,
                            &mut enc_cipher,
                        )
                        .await;
                    }
                }
            }
        } else if pid == schema.s2c_id("player_position_look") && body.len() >= 24 {
            apply_teleport_packet(&mut physics, schema, &body);
            if schema.has_configuration_state && body.len() > 33 {
                let mut toff = 33usize;
                if let Ok(tid) = read_mc_varint(&body, &mut toff) {
                    let mut ab = Vec::new();
                    write_mc_varint(&mut ab, tid);
                    write_framed_mc_packet_enc(&mut mc_stream, 0x00, &ab, comp_thresh, &mut enc_cipher)
                        .await?;
                }
            }
            break;
        } else {
            for evt in decode_play_packet(pid, &body, schema, &config.bot_name) {
                early_inbound.push(evt);
            }
        }
    }

    Ok(ConnectedSession {
        stream: mc_stream,
        comp_thresh,
        enc_cipher,
        dec_cipher,
        physics,
        early_inbound,
    })
}
