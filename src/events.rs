//! Live events to the browser over Server-Sent Events.

use crate::AppState;
use axum::{
    extract::State,
    response::sse::{Event, KeepAlive, Sse},
};
use futures_util::stream::{self, Stream};
use serde::Serialize;
use std::{convert::Infallible, sync::Arc, time::Duration};
use tokio::sync::broadcast;

#[derive(Clone)]
pub struct Events(broadcast::Sender<Arc<str>>);

impl Events {
    pub fn new() -> Self {
        Self(broadcast::channel(256).0)
    }

    /// Send `{ "type": kind, "data": data }` to every open page.
    pub fn publish<T: Serialize + ?Sized>(&self, kind: &str, data: &T) {
        let s = serde_json::json!({ "type": kind, "data": data }).to_string();
        let _ = self.0.send(s.into());
    }
}

pub async fn sse(State(app): State<AppState>) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let rx = app.events.0.subscribe();
    let s = stream::unfold(rx, |mut rx| async move {
        loop {
            match rx.recv().await {
                Ok(msg) => return Some((Ok(Event::default().data(&*msg)), rx)),
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(broadcast::error::RecvError::Closed) => return None,
            }
        }
    });
    Sse::new(s).keep_alive(KeepAlive::new().interval(Duration::from_secs(20)))
}
