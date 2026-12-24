use super::*;
use crate::direct_content::{allowed_path, ContentChannel, ContentTarget, REQUEST_HEADERS};
use crate::p2p_transport::P2P_SERVER_NAME;
use futures_util::stream::try_unfold;

/// Exact, Host-issued read authority. The pinned Host is supplied independently
/// by the native connection manager, never selected by the URL or the WebView.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DirectReadGrant {
    pub target: ContentTarget,
    pub host_public_key: PublicKey,
    pub path: String,
    pub expires_at_unix_ms: u64,
    pub lease: Option<String>,
}

impl FileOwner {
    /// Call on the active account/Space owner. A different target, failed
    /// attempt or network epoch requires an explicit reset by the runtime.
    /// A late grant can never evict or retarget a live channel.
    pub fn content_channel(
        &self,
        target: ContentTarget,
        trusted_host_key: PublicKey,
    ) -> Result<ContentChannel> {
        let mut slot = self.0.channel.lock().expect("content channel");
        ensure!(!self.is_retired(), "File owner retired");
        if let Some(channel) = slot.as_ref() {
            ensure!(
                channel.matches(&self.0.id, &target, &trusted_host_key),
                "Content channel mismatch"
            );
            return Ok(channel.clone());
        }
        let channel = ContentChannel::new(
            self.0.id.clone(),
            self.0.cancel.child_token(),
            target,
            trusted_host_key,
        )?;
        *slot = Some(channel.clone());
        Ok(channel)
    }

    /// Only the matching network epoch can retire its channel. Retiring the
    /// parent owner (logout / Space switch) also cancels every read.
    pub fn reset_content_channel(&self, expected: &ContentChannel) {
        let mut slot = self.0.channel.lock().expect("content channel");
        if slot
            .as_ref()
            .is_some_and(|active| active.same_channel(expected))
        {
            expected.retire();
            *slot = None;
        }
    }
}

impl DirectReadGrant {
    fn prepare(self, owner: &FileOwner, channel: &ContentChannel) -> Result<TicketGrant> {
        ensure!(
            channel.matches(&owner.0.id, &self.target, &self.host_public_key) && channel.is_ready(),
            "Content channel mismatch"
        );
        ensure!(allowed_path(&self.path), "Invalid content path");
        let mut headers = http::HeaderMap::new();
        ensure!(
            self.path.starts_with(core_api::ARTIFACT_PROXY_PATH_PREFIX) == self.lease.is_some(),
            "Invalid content authorization"
        );
        if let Some(lease) = self.lease {
            ensure!(
                !lease.is_empty()
                    && lease.len() <= 2048
                    && lease.bytes().all(|b| b.is_ascii_graphic()),
                "Invalid lease"
            );
            let mut bearer = HeaderValue::from_str(&format!("Bearer {lease}"))?;
            bearer.set_sensitive(true);
            headers.insert(http::header::AUTHORIZATION, bearer);
        }
        Ok(TicketGrant {
            endpoint: Endpoint::Direct {
                channel: channel.clone(),
                path: self.path,
            },
            host_public_key: self.host_public_key,
            headers,
            expires: self.expires_at_unix_ms,
            prefix: false,
            method: None,
        })
    }
}

impl FileGateway {
    /// Admit the entire batch or expose no tickets. Resource failures during
    /// transfer remain independent. A single read uses a one-element batch.
    pub fn register_direct_many(
        &self,
        owner: &FileOwner,
        channel: &ContentChannel,
        grants: Vec<DirectReadGrant>,
    ) -> Result<Vec<String>> {
        ensure!((1..=32).contains(&grants.len()), "Invalid file batch");
        let prepared = grants
            .into_iter()
            .map(|g| g.prepare(owner, channel))
            .collect::<Result<Vec<_>>>()?;
        self.register_prepared(owner, prepared)
    }

    pub fn renew_direct(
        &self,
        owner: &FileOwner,
        url: &str,
        channel: &ContentChannel,
        grant: DirectReadGrant,
    ) -> Result<()> {
        let id = self.ticket_id(owner, url)?;
        let next = grant.prepare(owner, channel)?;
        self.renew_prepared(owner, id, next)
    }
}

pub(super) async fn fetch(
    channel: &ContentChannel,
    path: &str,
    grant: &TicketGrant,
    request: Request,
) -> Result<Response> {
    ensure!(
        request.uri().query().is_none(),
        "File ticket cannot change query"
    );
    let mut builder = http::Request::builder()
        .method(request.method())
        .uri(format!("https://{P2P_SERVER_NAME}{path}"));
    for name in REQUEST_HEADERS {
        // Never accept authorization from the WebView.
        let source = if *name == "authorization" {
            &grant.headers
        } else {
            request.headers()
        };
        if let Some(value) = source.get(*name) {
            builder = builder.header(*name, value)
        }
    }
    let upstream = channel.client()?.request(builder.body(())?).await?;
    let mut response = Response::builder().status(upstream.status());
    *response.headers_mut().expect("valid status") = upstream.headers().clone();
    let input = try_unfold(upstream, |mut upstream| async move {
        let chunk = tokio::time::timeout(std::time::Duration::from_secs(60), upstream.next_chunk())
            .await
            .map_err(|_| std::io::Error::from(std::io::ErrorKind::TimedOut))?
            .map_err(std::io::Error::other)?;
        Ok::<_, std::io::Error>(chunk.map(|b| (b, upstream)))
    });
    Ok(response.body(Body::from_stream(input))?)
}
