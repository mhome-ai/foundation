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

// The native runtime decides whether the authenticated LAN route is ready.
// Only exact private reads may enter the remote channel. Never pass the
// projected LAN address to ICE, QUIC or the signaling callback.
impl FileGrant {
    pub fn is_content_read(&self) -> bool {
        self.content_read_path().is_ok()
    }

    fn content_read_path(&self) -> Result<String> {
        // Origin-relative grants are usable only on a pinned private channel.
        // Never resolve them against the WebView or DNS.
        if self.url.starts_with('/') {
            ensure!(
                self.method.is_none() && !self.storage_prefix && allowed_path(&self.url),
                "Invalid private read path"
            );
            return Ok(self.url.clone());
        }
        let url = reqwest::Url::parse(&self.url)?;
        ensure!(
            self.method.is_none()
                && !self.storage_prefix
                && url.scheme() == "https"
                && url.username().is_empty()
                && url.password().is_none()
                && url.query().is_none()
                && url.fragment().is_none()
                && allowed_path(url.path()),
            "Invalid private read"
        );
        Ok(url.path().to_owned())
    }

    pub(super) fn into_direct(self, target: ContentTarget) -> Result<DirectReadGrant> {
        let path = self.content_read_path()?;
        ensure!(self.headers.len() <= 1, "Unexpected private read headers");
        let lease = self
            .headers
            .into_iter()
            .next()
            .map(|(name, value)| {
                ensure!(
                    name.eq_ignore_ascii_case("authorization"),
                    "Invalid read header"
                );
                Ok::<_, anyhow::Error>(
                    value
                        .strip_prefix("Bearer ")
                        .context("Invalid read authorization")?
                        .to_owned(),
                )
            })
            .transpose()?;
        Ok(DirectReadGrant {
            target,
            path,
            lease,
            host_public_key: self.host_public_key,
            expires_at_unix_ms: self.expires_at_unix_ms,
        })
    }
}

impl FileGateway {
    /// Call only off LAN. The callback uses the native authenticated App
    /// connection for this exact Space and returns a full Facade envelope.
    pub async fn register_remote_many<F, Fut>(
        &self,
        owner: &FileOwner,
        space: &str,
        grants: Vec<FileGrant>,
        call: F,
    ) -> Result<Vec<String>>
    where
        F: Fn(&'static str, String) -> Fut,
        Fut: std::future::Future<Output = Option<String>>,
    {
        self.register_remote_with_config(
            owner,
            space,
            grants,
            call,
            &crate::direct_content::transport_config(),
        )
        .await
    }

    pub(crate) async fn register_remote_with_config<F, Fut>(
        &self,
        owner: &FileOwner,
        space: &str,
        grants: Vec<FileGrant>,
        call: F,
        config: &crate::p2p_transport::P2pTransportConfig,
    ) -> Result<Vec<String>>
    where
        F: Fn(&'static str, String) -> Fut,
        Fut: std::future::Future<Output = Option<String>>,
    {
        use crate::direct_content::{ContentBinding, ReadRoute, CONNECT_TARGET, GET_TARGET};
        use crate::p2p_transport::{P2pDiagnosticCode, P2pError};
        use serde_json::{json, Value};

        ensure!(
            !space.is_empty() && !owner.is_retired(),
            "Inactive content owner"
        );
        ensure!(
            (1..=32).contains(&grants.len()) && grants.iter().all(FileGrant::is_content_read),
            "Invalid remote read batch"
        );
        let request = |target: &'static str, input: Value| {
            let response = call(
                target,
                json!({"control":{"mode":"direct","responseDetail":"full"},"input":input})
                    .to_string(),
            );
            async move {
                let mut envelope: Value = serde_json::from_str(&response.await?).ok()?;
                (envelope["status"] == "success").then(|| envelope["data"].take())
            }
        };
        // Reuse the authenticated connection without another cloud round trip.
        let active = owner.0.channel.lock().expect("content channel").clone();
        if let Some(channel) = active {
            if channel.is_ready() {
                ensure!(channel.target().space_id == space, "Content Space changed");
                let grants = grants
                    .into_iter()
                    .map(|g| g.into_direct(channel.target().clone()))
                    .collect::<Result<Vec<_>>>()?;
                return self.register_direct_many(owner, &channel, grants);
            }
            if channel.ticket_lifetime().is_cancelled() {
                owner.reset_content_channel(&channel);
            }
        }
        let binding: ContentBinding = tokio::select! {
            biased;
            _ = owner.0.cancel.cancelled() => anyhow::bail!("File owner retired"),
            data = request(GET_TARGET, json!({})) => serde_json::from_value(data.context("Host binding unavailable")?)?,
        };
        ensure!(
            binding.target.space_id == space
                && grants
                    .iter()
                    .all(|g| g.host_public_key == binding.host_public_key),
            "Host binding mismatch"
        );
        let grants = grants
            .into_iter()
            .map(|g| g.into_direct(binding.target.clone()))
            .collect::<Result<Vec<_>>>()?;
        let channel = owner.content_channel(binding.target, binding.host_public_key)?;
        let route = channel
            .select_read_route(None, config, |offer| async {
                let rejected = || {
                    P2pError::new(
                        P2pDiagnosticCode::SignalingUnavailable,
                        "Host content negotiation failed",
                    )
                };
                let input = serde_json::to_value(offer).map_err(|_| rejected())?;
                let data = request(CONNECT_TARGET, input).await.ok_or_else(rejected)?;
                serde_json::from_value(data).map_err(|_| rejected())
            })
            .await;
        if !matches!(route, Ok(ReadRoute::P2p)) {
            // A later explicit open can negotiate again. Never replay this read.
            owner.reset_content_channel(&channel);
            anyhow::bail!("No direct Host connection");
        }
        self.register_direct_many(owner, &channel, grants)
    }

    pub(super) fn direct_ticket(&self, owner: &FileOwner, id: &str) -> Option<ContentChannel> {
        let tickets = self.state.tickets.lock().expect("file tickets");
        let ticket = tickets.get(id).filter(|slot| slot.owner_id == owner.0.id)?;
        match &ticket.current_grant().endpoint {
            Endpoint::Direct { channel, .. } => Some(channel.clone()),
            _ => None,
        }
    }
}
