#[cfg(all(feature = "sqlite", not(feature = "postgres")))]
diesel::table! {
    facilitated_transactions (id) {
        id -> Int4,
        created_at -> TimestamptzSqlite,
        updated_at -> TimestamptzSqlite,
        product -> Nullable<Text>,
        customer_id -> Nullable<Int4>,
        amount -> Text,
        currency -> Nullable<Text>,
        status -> Nullable<Text>,
        signature -> Nullable<Text>,
        x402_payment_requirement -> Text,
        x402_verify_request -> Nullable<Text>,
        x402_verify_response -> Nullable<Text>,
        x402_settle_request -> Nullable<Text>,
        x402_settle_response -> Nullable<Text>,
        payment_hash -> Nullable<Text>,
        payment_stack_id -> Text,
        is_sandbox -> Bool,
    }
}

#[cfg(feature = "postgres")]
diesel::table! {
    facilitated_transactions (id) {
        id -> Int4,
        created_at -> Timestamptz,
        updated_at -> Timestamptz,
        product -> Nullable<Text>,
        customer_id -> Nullable<Int4>,
        amount -> Text,
        currency -> Nullable<Text>,
        status -> Nullable<Text>,
        signature -> Nullable<Text>,
        x402_payment_requirement -> Text,
        x402_verify_request -> Nullable<Text>,
        x402_verify_response -> Nullable<Text>,
        x402_settle_request -> Nullable<Text>,
        x402_settle_response -> Nullable<Text>,
        payment_hash -> Nullable<Text>,
        payment_stack_id -> Text,
        is_sandbox -> Bool,
    }
}

#[cfg(all(feature = "sqlite", not(feature = "postgres")))]
diesel::table! {
    transaction_customers (id) {
        id -> Int4,
        created_at -> TimestamptzSqlite,
        updated_at -> TimestamptzSqlite,
        label -> Nullable<Text>,
        address -> Text,
    }
}

#[cfg(feature = "postgres")]
diesel::table! {
    transaction_customers (id) {
        id -> Int4,
        created_at -> Timestamptz,
        updated_at -> Timestamptz,
        label -> Nullable<Text>,
        address -> Text,
    }
}

#[cfg(all(feature = "sqlite", not(feature = "postgres")))]
diesel::table! {
    cloud_events (id) {
        id -> Int4,
        event_id -> Text,
        event_type -> Text,
        event_source -> Text,
        event_time -> TimestamptzSqlite,
        data_json -> Text,
        payment_stack_id -> Text,
        is_sandbox -> Bool,
        created_at -> TimestamptzSqlite,
    }
}

#[cfg(feature = "postgres")]
diesel::table! {
    cloud_events (id) {
        id -> Int4,
        event_id -> Text,
        event_type -> Text,
        event_source -> Text,
        event_time -> Timestamptz,
        data_json -> Text,
        payment_stack_id -> Text,
        is_sandbox -> Bool,
        created_at -> Timestamptz,
    }
}

#[cfg(all(feature = "sqlite", not(feature = "postgres")))]
diesel::table! {
    event_streams (id) {
        id -> Int4,
        stream_id -> Text,
        payment_stack_id -> Text,
        is_sandbox -> Bool,
        last_event_id -> Nullable<Text>,
        last_event_time -> Nullable<TimestamptzSqlite>,
        created_at -> TimestamptzSqlite,
        updated_at -> TimestamptzSqlite,
    }
}

#[cfg(feature = "postgres")]
diesel::table! {
    event_streams (id) {
        id -> Int4,
        stream_id -> Text,
        payment_stack_id -> Text,
        is_sandbox -> Bool,
        last_event_id -> Nullable<Text>,
        last_event_time -> Nullable<Timestamptz>,
        created_at -> Timestamptz,
        updated_at -> Timestamptz,
    }
}

diesel::joinable!(facilitated_transactions -> transaction_customers (customer_id));

diesel::allow_tables_to_appear_in_same_query!(
    facilitated_transactions,
    transaction_customers,
    cloud_events,
    event_streams,
);
