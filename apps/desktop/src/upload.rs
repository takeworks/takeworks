//! Files sent as the body of a request. They go to the disk as they arrive, never into memory as a whole.

use std::path::Path;

use axum::{
    body::{Body, BodyDataStream},
    http::{HeaderMap, Request, StatusCode, header, request::Parts},
};
use futures_util::StreamExt;
use serde::Deserialize;
use tokio::io::AsyncWriteExt;

use crate::commands::{Refusal, bad_request, refuse};

/// What came with a file, in the address.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct About {
    /// What the user calls it.
    pub name: String,
    pub mode: String,
    pub project: Option<String>,
    pub aspect: Option<String>,
}

/// A file on its way in.
pub struct Upload {
    pub about: About,
    size: Option<u64>,
    body: BodyDataStream,
}

impl Upload {
    pub fn of(request: Request<Body>) -> Result<Self, Refusal> {
        let (head, body) = request.into_parts();
        Ok(Self { about: about(&head)?, size: size_of(&head.headers), body: body.into_data_stream() })
    }

    /// The end of its name, in small letters.
    pub fn extension(&self) -> String {
        self.about.name.rsplit_once('.').map(|(_, extension)| extension.to_lowercase()).unwrap_or_default()
    }

    /// The name of the file without folders.
    pub fn file_name(&self) -> &str {
        self.about.name.rsplit(['/', '\\']).next().unwrap_or_default()
    }

    /// Stores it. It has to be smaller than `limit`, or the user reads `too_large`.
    pub async fn save(&mut self, target: &Path, limit: u64, too_large: &str) -> Result<(), Refusal> {
        let size = self.size.filter(|size| (1..=limit).contains(size));
        let size = size.ok_or_else(|| Refusal(StatusCode::BAD_REQUEST, too_large.to_owned()))?;
        let mut file = tokio::fs::File::create(target).await.map_err(broken)?;
        let received = write(&mut self.body, &mut file).await?;
        if received == size { Ok(()) } else { Err(refuse("The upload stopped halfway")) }
    }

    /// Reads what is still on its way. Closing early cuts the connection, and the message never arrives.
    pub async fn drain(&mut self) {
        while let Some(Ok(_)) = self.body.next().await {}
    }
}

fn about(head: &Parts) -> Result<About, Refusal> {
    Ok(axum::extract::Query::<About>::try_from_uri(&head.uri).map_err(|_| bad_request())?.0)
}

/// How large the sender says it is.
pub fn size_of(headers: &HeaderMap) -> Option<u64> {
    headers.get(header::CONTENT_LENGTH)?.to_str().ok()?.parse().ok()
}

/// Writes a body into a file and counts it.
pub async fn write(body: &mut BodyDataStream, file: &mut tokio::fs::File) -> Result<u64, Refusal> {
    let mut received = 0;
    while let Some(part) = body.next().await {
        let part = part.map_err(|_| refuse("The upload stopped halfway"))?;
        received += part.len() as u64;
        file.write_all(&part).await.map_err(broken)?;
    }
    file.flush().await.map_err(broken)?;
    Ok(received)
}

pub fn broken(e: std::io::Error) -> Refusal {
    takeworks_library::Error::Io(e).into()
}
