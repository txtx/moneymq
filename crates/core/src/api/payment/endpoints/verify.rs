use std::sync::Arc;

use axum::{
    Extension,
    http::StatusCode,
    response::{IntoResponse, Json},
};
use cloudevents::AttributesReader;
use moneymq_types::{
    ActorsConfigExt,
    x402::{FacilitatorErrorReason, Network, VerifyRequest, VerifyResponse},
};
use solana_client::nonblocking::rpc_client::RpcClient;
use solana_commitment_config::CommitmentConfig;
use tracing::{debug, error, info, warn};

use crate::{
    api::payment::{
        PaymentApiConfig,
        endpoints::{
            channels::{
                BasketItem, ChannelEvent, PaymentDetails, PaymentFailedData, PaymentVerifiedData,
                TransactionNotification, create_completion_event,
            },
            serialize_to_base64,
        },
        networks,
    },
    events::{
        CloudEventEnvelope, PaymentFlow, PaymentVerificationFailedData,
        PaymentVerificationSucceededData, create_payment_verification_failed_event,
        create_payment_verification_succeeded_event,
    },
};

/// POST /verify endpoint - verify a payment payload
pub async fn handler(
    Extension(state): Extension<PaymentApiConfig>,
    Json(request): Json<VerifyRequest>,
) -> impl IntoResponse {
    debug!("Verify endpoint called");

    debug!(
        "Verify endpoint: PaymentApiConfig loaded, payment_stack_id={}",
        state.payment_stack_id
    );

    debug!(
        "Received verify request for network: {:?}",
        request.payment_requirements.network
    );

    // Verify network matches
    let Some(network_config) =
        state
            .facilitator_config
            .networks
            .iter()
            .find_map(|(_, network_config)| {
                network_config
                    .network()
                    .eq(&request.payment_requirements.network)
                    .then_some(network_config)
            })
    else {
        debug!(
            "Invalid network in verify request: {:?}",
            request.payment_requirements.network
        );
        return (
            StatusCode::BAD_REQUEST,
            Json(VerifyResponse::Invalid {
                reason: FacilitatorErrorReason::InvalidNetwork,
                payer: None,
            }),
        );
    };

    // Verify payment payload network matches requirements
    if request.payment_payload.network != request.payment_requirements.network {
        debug!(
            "Payment payload network does not match requirements: {:?} != {:?}",
            request.payment_payload.network, request.payment_requirements.network
        );
        return (
            StatusCode::BAD_REQUEST,
            Json(VerifyResponse::Invalid {
                reason: FacilitatorErrorReason::InvalidNetwork,
                payer: None,
            }),
        );
    }

    // Delegate to network-specific verification
    let (status, response) = match network_config.network() {
        Network::Solana => {
            let rpc_client = Arc::new(RpcClient::new_with_commitment(
                network_config.rpc_url().to_string(),
                CommitmentConfig::confirmed(),
            ));
            match networks::solana::verify_solana_payment(
                &request,
                &rpc_client,
                &state.kora_config,
                &state.signer_pool,
            )
            .await
            {
                Ok(response) => (StatusCode::OK, response),
                Err(e) => {
                    error!("Verification failed: {}", e);
                    (
                        StatusCode::BAD_REQUEST,
                        VerifyResponse::Invalid {
                            reason: FacilitatorErrorReason::FreeForm(e.to_string()),
                            payer: None,
                        },
                    )
                }
            }
        }
    };

    // Ping hook actors on successful verification (fire-and-forget)
    if matches!(&response, VerifyResponse::Valid { .. }) {
        let hooks = state.actors.hooks();
        for hook_actor in hooks {
            if let Some(hook_role) = hook_actor.hook_role() {
                if let Some(ping_url) = &hook_role.ping {
                    let ping_url = ping_url.clone();
                    let actor_id = hook_actor.id.clone();
                    tokio::spawn(async move {
                        let client = reqwest::Client::new();
                        match client.get(&ping_url).send().await {
                            Ok(resp) => {
                                info!(
                                    actor_id = %actor_id,
                                    ping_url = %ping_url,
                                    status = %resp.status(),
                                    "Hook actor pinged successfully"
                                );
                            }
                            Err(e) => {
                                warn!(
                                    actor_id = %actor_id,
                                    ping_url = %ping_url,
                                    error = %e,
                                    "Failed to ping hook actor"
                                );
                            }
                        }
                    });
                }
            }
        }
    }

    let verify_request_base64 = serialize_to_base64(&request);
    let verify_response_base64 = serialize_to_base64(&response);
    let payment_requirement_base64 = serialize_to_base64(&request.payment_requirements);

    match state.db_manager.insert_transaction(
        &request,
        &response,
        payment_requirement_base64,
        verify_request_base64,
        verify_response_base64,
        &state.payment_stack_id,
        state.is_sandbox,
    ) {
        Ok(_) => {
            debug!("Transaction inserted successfully into database");
        }
        Err(e) => {
            error!("Failed to log transaction to database: {}", e);
        }
    };

    // Extract product_id and transaction_id from payment requirements extra metadata
    let product_id = request
        .payment_requirements
        .extra
        .as_ref()
        .and_then(|extra| extra.get("product"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());

    // Get transaction ID from extra context (generated by middleware)
    let transaction_id = request
        .payment_requirements
        .extra
        .as_ref()
        .and_then(|extra| extra.get("transactionId"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());

    // Debug: log extra context to see what keys are present
    if let Some(ref extra) = request.payment_requirements.extra {
        info!(
            "Verify extra context keys: {:?}",
            extra.as_object().map(|o| o.keys().collect::<Vec<_>>())
        );
        info!("Verify transaction_id extracted: {:?}", transaction_id);
    } else {
        warn!("Verify: No extra context in payment requirements");
    }

    // Persist CloudEvent directly to DB for SSE replay
    // We no longer use in-memory broadcast - events are delivered via DB polling
    let event = match &response {
        VerifyResponse::Valid { payer } => {
            let event_data = PaymentVerificationSucceededData {
                payer: payer.to_string(),
                amount: request.payment_requirements.max_amount_required.0.clone(),
                network: format!("{:?}", request.payment_requirements.network),
                product_id: product_id.clone(),
                payment_flow: PaymentFlow::X402,
            };
            create_payment_verification_succeeded_event(event_data)
        }
        VerifyResponse::Invalid { reason, payer } => {
            let event_data = PaymentVerificationFailedData {
                payer: payer.as_ref().map(|p| p.to_string()),
                amount: request.payment_requirements.max_amount_required.0.clone(),
                network: format!("{:?}", request.payment_requirements.network),
                reason: format!("{:?}", reason),
                product_id: product_id.clone(),
                payment_flow: PaymentFlow::X402,
            };
            create_payment_verification_failed_event(event_data)
        }
    };

    if let Some(envelope) = CloudEventEnvelope::from_sdk_event(&event) {
        if let Ok(json_str) = serde_json::to_string(&envelope) {
            let event_time = event
                .time()
                .cloned()
                .unwrap_or_else(chrono::Utc::now);
            if let Err(e) = state.db_manager.insert_cloud_event(
                envelope.id.clone(),
                envelope.ty.clone(),
                envelope.source.clone(),
                event_time,
                json_str,
                &state.payment_stack_id,
                state.is_sandbox,
            ) {
                error!("Failed to persist verification CloudEvent to DB: {}", e);
            } else {
                info!(
                    event_id = %envelope.id,
                    event_type = %envelope.ty,
                    "Verification CloudEvent persisted to DB"
                );
            }
        }
    }

    // Publish to channel (new channel-based event system)
    if let (Some(channel_manager), Some(tx_id)) = (&state.channel_manager, &transaction_id) {
        // Extract network name
        let network = format!("{:?}", request.payment_requirements.network).to_lowercase();
        let amount_str = request.payment_requirements.max_amount_required.0.clone();
        let currency = "USDC".to_string(); // TODO: extract from payment requirements

        match &response {
            VerifyResponse::Valid { payer } => {
                // Extract basket from extra.product (stored as JSON string array)
                // and features from extra.features
                let features_value = request
                    .payment_requirements
                    .extra
                    .as_ref()
                    .and_then(|extra| extra.get("features"))
                    .cloned()
                    .unwrap_or(serde_json::Value::Object(serde_json::Map::new()));

                let basket: Vec<BasketItem> = request
                    .payment_requirements
                    .extra
                    .as_ref()
                    .and_then(|extra| extra.get("product"))
                    .and_then(|v| v.as_str())
                    .and_then(|s| serde_json::from_str::<Vec<serde_json::Value>>(s).ok())
                    .map(|items| {
                        items
                            .iter()
                            .filter_map(|item| {
                                let product_id = item.get("productId")?.as_str()?.to_string();
                                let experiment_id = item
                                    .get("experimentId")
                                    .and_then(|v| v.as_str())
                                    .filter(|s| !s.is_empty())
                                    .map(|s| s.to_string());
                                let quantity =
                                    item.get("quantity").and_then(|v| v.as_u64()).unwrap_or(1)
                                        as u32;

                                Some(BasketItem {
                                    product_id,
                                    experiment_id,
                                    features: features_value.clone(),
                                    quantity,
                                })
                            })
                            .collect()
                    })
                    .unwrap_or_default();

                // Build payment details
                let payment = PaymentDetails {
                    payer: payer.to_string(),
                    transaction_id: tx_id.clone(),
                    amount: amount_str.clone(),
                    currency: currency.clone(),
                    network: network.clone(),
                };

                // Notify transaction stream FIRST so receivers can set up actors
                let notification = TransactionNotification {
                    id: tx_id.clone(),
                    channel_id: tx_id.clone(),
                    basket,
                    payment: Some(payment),
                    metadata: request.payment_requirements.extra.clone(),
                };
                channel_manager.notify_transaction(notification);

                // Then publish payment:verified to the transaction's channel
                let channel_event = ChannelEvent::payment_verified(PaymentVerifiedData {
                    payer: payer.to_string(),
                    amount: amount_str.clone(),
                    network: network.clone(),
                    product_id: product_id.clone(),
                });
                channel_manager.publish(tx_id, channel_event);

                // Free-tier: if amount is 0, call actors' /free endpoints
                // and store their responses as attachments directly (skip settle)
                info!(
                    "===> {:?}",
                    request.payment_requirements.max_amount_required
                );

                if request.payment_requirements.max_amount_required.0 == "0" {
                    info!("Free-tier codepath");

                    let hooks = state.actors.hooks();
                    let client = reqwest::Client::new();

                    for hook_actor in hooks {
                        if let Some(hook_role) = hook_actor.hook_role() {
                            if let Some(ping_url) = &hook_role.ping {
                                let free_url = ping_url.replace("/ping", "/free");
                                let actor_id = hook_actor.id.clone();

                                match client
                                    .post(&free_url)
                                    .json(&serde_json::json!({
                                        "transaction_id": tx_id,
                                        "product": product_id,
                                        "payer": payer.to_string(),
                                    }))
                                    .send()
                                    .await
                                {
                                    Ok(resp) if resp.status().is_success() => {
                                        if let Ok(data) = resp.json::<serde_json::Value>().await {
                                            // Store under each configured attachment key
                                            let attachment_keys: Vec<String> = hook_role
                                                .event
                                                .post_settlement
                                                .as_ref()
                                                .map(|h| {
                                                    h.attachments
                                                        .iter()
                                                        .map(|a| a.key.clone())
                                                        .collect()
                                                })
                                                .unwrap_or_else(|| vec![actor_id.clone()]);

                                            for key in attachment_keys {
                                                channel_manager.store_attachment(
                                                    tx_id,
                                                    actor_id.clone(),
                                                    key,
                                                    data.clone(),
                                                );
                                            }

                                            info!(
                                                actor_id = %actor_id,
                                                free_url = %free_url,
                                                "Free-tier: stored attachment from actor"
                                            );
                                        }
                                    }
                                    Ok(resp) => {
                                        warn!(
                                            actor_id = %actor_id,
                                            free_url = %free_url,
                                            status = %resp.status(),
                                            "Free-tier: actor /free returned error"
                                        );
                                    }
                                    Err(e) => {
                                        warn!(
                                            actor_id = %actor_id,
                                            free_url = %free_url,
                                            error = %e,
                                            "Free-tier: failed to reach actor /free"
                                        );
                                    }
                                }
                            }
                        }
                    }

                    // Check if all required attachments are now present
                    if channel_manager.has_all_required_attachments(tx_id) {
                        let completion_event = create_completion_event(channel_manager, tx_id);
                        channel_manager.publish(tx_id, completion_event);
                    }
                }
            }
            VerifyResponse::Invalid { reason, payer } => {
                let channel_event = ChannelEvent::payment_failed(PaymentFailedData {
                    payer: payer.as_ref().map(|p| p.to_string()),
                    amount: amount_str.clone(),
                    network: network.clone(),
                    reason: Some(format!("{:?}", reason)),
                    product_id: product_id.clone(),
                });
                channel_manager.publish(tx_id, channel_event);
            }
        }
    }

    (status, Json(response))
}
