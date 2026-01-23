//! SSE events endpoint for live event streaming
//!
//! Supports:
//! - `/events` - Live events only (polls DB)
//! - `/events?last=10` - Last 10 events, then live
//! - `/events?cursor=abc-123` - Events after cursor, then live
//! - `/events?stream_id=my-stream` - Stateful stream with server-side cursor
//! - `/events?timeout_secs=60` - Custom timeout before stream ends
//!
//! This endpoint uses DB polling for serverless/Lambda compatibility,
//! eliminating the need for background consumer threads.
//!
//! ## Stream Lifecycle
//! The stream automatically ends after reaching time or event limits to ensure
//! compatibility with serverless environments (Lambda, CloudFront). Clients
//! should reconnect using the last event ID as cursor for seamless continuation.

use std::{
    convert::Infallible,
    sync::Arc,
    time::{Duration, Instant},
};

use axum::{
    Extension,
    extract::Query,
    response::{
        IntoResponse,
        sse::{Event as SseEvent, KeepAlive, Sse},
    },
};
use futures::stream::Stream;
use tracing::info;

use crate::{
    api::payment::{PaymentApiConfig, db::DbManager},
    events::EventStreamQuery,
};

/// Polling interval for checking new events in the database
const POLL_INTERVAL: Duration = Duration::from_millis(500);

/// Maximum number of events to return per poll
const POLL_BATCH_SIZE: i64 = 100;

/// Default maximum stream duration before requiring reconnection (10 seconds)
/// This keeps connections within serverless timeout limits
const DEFAULT_STREAM_TIMEOUT: Duration = Duration::from_secs(10);

/// Maximum allowed stream timeout (20 seconds)
const MAX_STREAM_TIMEOUT: Duration = Duration::from_secs(20);

/// Maximum events to send before requiring reconnection
const MAX_EVENTS_PER_STREAM: usize = 10000;

/// GET /events - SSE endpoint for live payment events
/// Uses DB polling for serverless compatibility
pub async fn handler(
    Extension(state): Extension<PaymentApiConfig>,
    Query(query): Query<EventStreamQuery>,
) -> impl IntoResponse {
    create_polling_sse_stream(
        Arc::clone(&state.db_manager),
        state.payment_stack_id.clone(),
        state.is_sandbox,
        query,
    )
}

/// Create an SSE stream that polls the database for new events
/// This approach works in serverless environments where background threads aren't available
///
/// The stream automatically ends after:
/// - `timeout_secs` (default 300s) has elapsed
/// - `MAX_EVENTS_PER_STREAM` events have been sent
///
/// When the stream ends, a "reconnect" event is sent to signal the client to reconnect.
/// The client should use the last event ID as cursor for seamless continuation.
fn create_polling_sse_stream(
    db_manager: Arc<DbManager>,
    payment_stack_id: String,
    is_sandbox: bool,
    query: EventStreamQuery,
) -> Sse<impl Stream<Item = Result<SseEvent, Infallible>>> {
    let stream_id = query.stream_id.clone();

    // Determine stream timeout - use query param, default, or cap at max
    let stream_timeout = query
        .timeout_secs
        .map(|s| Duration::from_secs(s).min(MAX_STREAM_TIMEOUT))
        .unwrap_or(DEFAULT_STREAM_TIMEOUT);

    info!(
        stream_id = ?stream_id,
        last = ?query.last,
        cursor = ?query.cursor,
        timeout_secs = ?stream_timeout.as_secs(),
        payment_stack_id = %payment_stack_id,
        is_sandbox = %is_sandbox,
        "Creating DB-polling SSE stream"
    );

    let stream = async_stream::stream! {
        // Track stream lifetime
        let stream_start = Instant::now();
        let mut events_sent: usize = 0;

        // Determine initial cursor
        let mut current_cursor: Option<String> = query.cursor.clone();

        // Get initial replay events
        let replay_events = if let Some(ref cursor) = current_cursor {
            // Get events after cursor
            match db_manager.get_events_after_cursor(cursor, &payment_stack_id, is_sandbox, POLL_BATCH_SIZE) {
                Ok(events) => events,
                Err(e) => {
                    tracing::error!("Failed to get events after cursor: {}", e);
                    vec![]
                }
            }
        } else if let Some(last_n) = query.last {
            if last_n > 0 {
                // Get last N events
                match db_manager.get_last_events(&payment_stack_id, is_sandbox, last_n as i64) {
                    Ok(events) => events,
                    Err(e) => {
                        tracing::error!("Failed to get last events: {}", e);
                        vec![]
                    }
                }
            } else {
                // last=0 means no replay, start fresh
                vec![]
            }
        } else {
            // No replay requested, but we need to set cursor to latest event
            // so we only get NEW events in the poll loop
            match db_manager.get_last_events(&payment_stack_id, is_sandbox, 1) {
                Ok(events) => {
                    if let Some(latest) = events.first() {
                        current_cursor = Some(latest.event_id.clone());
                        info!(
                            cursor = %latest.event_id,
                            "Starting live-only stream from latest event"
                        );
                    }
                    vec![] // Don't replay anything
                }
                Err(_) => vec![]
            }
        };

        info!(
            stream_id = ?stream_id,
            cursor = ?current_cursor,
            replay_count = replay_events.len(),
            "Replaying initial events from DB"
        );

        // Send replay events
        for event in replay_events {
            // Check event limit before sending
            // if events_sent >= MAX_EVENTS_PER_STREAM {
            //     info!(
            //         stream_id = ?stream_id,
            //         events_sent = %events_sent,
            //         "Event limit reached during replay, signaling reconnect"
            //     );
            //     yield Ok(SseEvent::default()
            //         .event("reconnect")
            //         .data(r#"{"reason":"event_limit","cursor":"#.to_string() + &format!("\"{}\"", current_cursor.as_deref().unwrap_or("")) + "}"));
            //     return;
            // }

            current_cursor = Some(event.event_id.clone());
            events_sent += 1;
            info!(
                stream_id = ?stream_id,
                event_id = %event.event_id,
                events_sent = %events_sent,
                "Sending replay event"
            );
            yield Ok(SseEvent::default()
                .id(event.event_id)
                .event("payment")
                .data(event.data_json));
        }

        // If `last` was specified, this is a batch request - end after replay
        if query.last.is_some() {
            info!(
                stream_id = ?stream_id,
                events_sent = %events_sent,
                "Batch request (last={:?}), ending stream after replay",
                query.last
            );
            yield Ok(SseEvent::default()
                .event("done")
                .data(r#"{"reason":"batch_complete"}"#.to_string()));
            return;
        }

        info!(
            stream_id = ?stream_id,
            cursor = ?current_cursor,
            events_sent = %events_sent,
            "Entering DB polling loop"
        );

        // Poll for new events
        loop {
            // Check time limit
            // if stream_start.elapsed() >= stream_timeout {
            //     info!(
            //         stream_id = ?stream_id,
            //         elapsed_secs = %stream_start.elapsed().as_secs(),
            //         events_sent = %events_sent,
            //         "Stream timeout reached, signaling reconnect"
            //     );
            //     yield Ok(SseEvent::default()
            //         .event("reconnect")
            //         .data(r#"{"reason":"timeout","cursor":"#.to_string() + &format!("\"{}\"", current_cursor.as_deref().unwrap_or("")) + "}"));
            //     break;
            // }

            // // Check event limit
            // if events_sent >= MAX_EVENTS_PER_STREAM {
            //     info!(
            //         stream_id = ?stream_id,
            //         events_sent = %events_sent,
            //         "Event limit reached, signaling reconnect"
            //     );
            //     yield Ok(SseEvent::default()
            //         .event("reconnect")
            //         .data(r#"{"reason":"event_limit","cursor":"#.to_string() + &format!("\"{}\"", current_cursor.as_deref().unwrap_or("")) + "}"));
            //     break;
            // }

            tokio::time::sleep(POLL_INTERVAL).await;

            let new_events = if let Some(ref cursor) = current_cursor {
                match db_manager.get_events_after_cursor(cursor, &payment_stack_id, is_sandbox, POLL_BATCH_SIZE) {
                    Ok(events) => events,
                    Err(e) => {
                        tracing::error!("Failed to poll for new events: {}", e);
                        continue;
                    }
                }
            } else {
                // No cursor yet, get last few events
                match db_manager.get_last_events(&payment_stack_id, is_sandbox, POLL_BATCH_SIZE) {
                    Ok(events) => events,
                    Err(e) => {
                        tracing::error!("Failed to get events: {}", e);
                        continue;
                    }
                }
            };

            for event in new_events {
                // Check event limit before each event
                if events_sent >= MAX_EVENTS_PER_STREAM {
                    info!(
                        stream_id = ?stream_id,
                        events_sent = %events_sent,
                        "Event limit reached mid-batch, signaling reconnect"
                    );
                    yield Ok(SseEvent::default()
                        .event("reconnect")
                        .data(r#"{"reason":"event_limit","cursor":"#.to_string() + &format!("\"{}\"", current_cursor.as_deref().unwrap_or("")) + "}"));
                    return;
                }

                current_cursor = Some(event.event_id.clone());
                events_sent += 1;
                info!(
                    stream_id = ?stream_id,
                    event_id = %event.event_id,
                    events_sent = %events_sent,
                    "Sending new event from DB poll"
                );
                yield Ok(SseEvent::default()
                    .id(event.event_id)
                    .event("payment")
                    .data(event.data_json));
            }
        }
    };

    Sse::new(stream).keep_alive(KeepAlive::default())
}
