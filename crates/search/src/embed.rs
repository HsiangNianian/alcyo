//! Turning text into vectors with an embedding model behind llama-server's `/v1/embeddings`.

use anyhow::{anyhow, bail, Context, Result};
use serde_json::{json, Value};
use std::time::Duration;

/// Which kind of embedding model it is. Each was trained to read a query and a passage differently, and
/// is far weaker given them bare.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    /// Google's EmbeddingGemma: a task prefix on the query, a title on the passage.
    Gemma,
    /// Qwen3-Embedding: an instruction on the query, the passage as it is.
    Qwen3,
}

impl Family {
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "gemma" | "embeddinggemma" => Some(Family::Gemma),
            "qwen3" | "qwen" => Some(Family::Qwen3),
            _ => None,
        }
    }

    pub fn query(self, q: &str) -> String {
        match self {
            Family::Gemma => format!("task: search result | query: {q}"),
            Family::Qwen3 => format!("Instruct: Given a question about past meetings, retrieve the part of a meeting that answers it\nQuery:{q}"),
        }
    }

    /// A passage, with the meeting's name where the model takes one.
    pub fn passage(self, title: &str, text: &str) -> String {
        match self {
            Family::Gemma => format!("title: {} | text: {text}", if title.trim().is_empty() { "none" } else { title.trim() }),
            Family::Qwen3 => text.to_string(),
        }
    }
}

/// A client for one embedding server. Vectors are cut to `dims` and scaled back to unit length: both models
/// are trained so that the first dimensions carry the most, so a shorter vector stays useful and costs less.
pub struct Embedder {
    url: String,
    pub family: Family,
    pub dims: usize,
    agent: ureq::Agent,
}

/// How many texts go to the server at once.
const BATCH: usize = 16;

/// An agent for a server this app started itself on 127.0.0.1 (the search model's llama-server): straight to it,
/// as for the image model (alcyo_agent::vision). A proxy the environment names would otherwise take every request,
/// 127.0.0.1's too, ureq reading no NO_PROXY, and with one out of reach nothing was ever indexed. No redirect is
/// followed elsewhere.
pub(crate) fn local_agent(timeout: Duration) -> ureq::Agent {
    ureq::AgentBuilder::new().try_proxy_from_env(false).redirects(0).timeout(timeout).build()
}

impl Embedder {
    /// A server named from outside, such as `ALCYO_BOARD_EMBED` (alcyo_agent::semantic): reached as any address,
    /// through the environment's proxy where one is named.
    pub fn new(base: &str, family: Family, dims: usize) -> Self {
        Self::asking(base, family, dims, ureq::AgentBuilder::new().timeout(Duration::from_secs(120)).build())
    }

    /// The server this app started itself ([`local_agent`]).
    pub(crate) fn local(base: &str, family: Family, dims: usize) -> Self {
        Self::asking(base, family, dims, local_agent(Duration::from_secs(120)))
    }

    fn asking(base: &str, family: Family, dims: usize, agent: ureq::Agent) -> Self {
        Self { url: format!("{}/v1/embeddings", base.trim_end_matches('/')), family, dims, agent }
    }

    pub fn embed(&self, texts: &[String]) -> Result<Vec<Vec<f32>>> {
        let mut out = Vec::with_capacity(texts.len());
        for batch in texts.chunks(BATCH) {
            let reply: Value = self.agent.post(&self.url).send_json(json!({ "input": batch })).context("asking the embedding server")?.into_json()?;
            let mut data = reply["data"].as_array().ok_or_else(|| anyhow!("no embeddings in the reply: {reply}"))?.clone();
            data.sort_by_key(|d| d["index"].as_u64().unwrap_or(0));
            if data.len() != batch.len() {
                bail!("asked for {} embeddings, got {}", batch.len(), data.len());
            }
            for d in data {
                let v: Vec<f32> = d["embedding"].as_array().ok_or_else(|| anyhow!("an embedding is missing"))?.iter().map(|x| x.as_f64().unwrap_or(0.0) as f32).collect();
                out.push(cut(&v, self.dims));
            }
        }
        Ok(out)
    }

    pub fn query(&self, q: &str) -> Result<Vec<f32>> {
        Ok(self.embed(&[self.family.query(q)])?.remove(0))
    }
}

/// Anything that turns texts into vectors, one for each, in order: the server above, or a model the app runs
/// itself, as on the iPad, where no server can be started. The search cuts what it gets with [`cut`], so a vector
/// may come at the model's full size.
pub trait Embed {
    fn embed(&mut self, texts: &[String]) -> Result<Vec<Vec<f32>>>;
}

impl Embed for Embedder {
    fn embed(&mut self, texts: &[String]) -> Result<Vec<Vec<f32>>> {
        Embedder::embed(self, texts)
    }
}

/// A closure is one too, so the app can hand over a model of a crate this one does not know.
impl<F: FnMut(&[String]) -> Result<Vec<Vec<f32>>>> Embed for F {
    fn embed(&mut self, texts: &[String]) -> Result<Vec<Vec<f32>>> {
        self(texts)
    }
}

/// The first `dims` values at unit length.
pub fn cut(v: &[f32], dims: usize) -> Vec<f32> {
    let v = &v[..dims.min(v.len())];
    let norm = v.iter().map(|x| x * x).sum::<f32>().sqrt().max(1e-12);
    v.iter().map(|x| x / norm).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cut_vector_is_unit_length() {
        let v = cut(&[3.0, 4.0, 12.0], 2);
        assert_eq!(v.len(), 2);
        assert!((v[0] - 0.6).abs() < 1e-6 && (v[1] - 0.8).abs() < 1e-6);
    }

    /// A server on 127.0.0.1 giving `replies` (status, headers, body) in turn, one to each request, then no more,
    /// and counting the requests.
    fn answering(replies: &'static [(&'static str, &'static str, &'static str)]) -> (String, std::sync::Arc<std::sync::atomic::AtomicUsize>) {
        use std::io::{BufRead, BufReader, Read, Write};
        use std::sync::atomic::Ordering;
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let count = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let seen = count.clone();
        std::thread::spawn(move || {
            // The replies counted first: once they are all given, no request is waited for any more.
            for ((status, headers, body), stream) in replies.iter().zip(listener.incoming()) {
                let Ok(mut stream) = stream else { return };
                seen.fetch_add(1, Ordering::SeqCst);
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut length = 0;
                let mut line = String::new();
                while reader.read_line(&mut line).is_ok_and(|n| n > 0) && line != "\r\n" {
                    if let Some(n) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                        length = n.trim().parse().unwrap_or(0);
                    }
                    line.clear();
                }
                let _ = reader.read_exact(&mut vec![0u8; length]);
                let _ = write!(stream, "HTTP/1.1 {status}\r\n{headers}Content-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
            }
        });
        (base, count)
    }

    const OK: &str = "200 OK";
    const JSON: &str = "Content-Type: application/json\r\n";
    const VECTOR: &str = r#"{"data":[{"index":0,"embedding":[3.0,4.0]}]}"#;

    /// The search model's own server is asked straight, though the environment names a proxy that answers nothing
    /// and leaves 127.0.0.1 out in NO_PROXY, which ureq does not read. That environment is given to a copy of this
    /// test in a process of its own, so no other test's is changed.
    #[test]
    fn the_search_models_own_server_is_asked_past_a_proxy() {
        const NAME: &str = "embed::tests::the_search_models_own_server_is_asked_past_a_proxy";
        if std::env::var_os("ALCYO_SEARCH_PROXY_TEST").is_none() {
            // Bound and let go: nothing listens there.
            let proxy = format!("http://{}", std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap());
            let mut copy = std::process::Command::new(std::env::current_exe().unwrap());
            copy.args([NAME, "--exact", "--test-threads=1"]).env("ALCYO_SEARCH_PROXY_TEST", "1").env("NO_PROXY", "127.0.0.1,localhost");
            for name in ["ALL_PROXY", "all_proxy", "HTTPS_PROXY", "https_proxy", "HTTP_PROXY", "http_proxy"] {
                copy.env(name, &proxy);
            }
            let out = copy.output().unwrap();
            let said = String::from_utf8_lossy(&out.stdout);
            assert!(out.status.success() && said.contains("1 passed"), "{said}");
            return;
        }
        let (base, _) = answering(&[(OK, JSON, VECTOR), (OK, "", "")]);
        let v = Embedder::local(&base, Family::Gemma, 2).embed(&["x".to_string()]).expect("the vectors, straight from the server");
        assert!((v[0][0] - 0.6).abs() < 1e-6);
        let health = local_agent(Duration::from_secs(2)).get(&format!("{base}/health")).call();
        assert!(health.is_ok_and(|r| r.status() == 200), "its health, straight from it");
    }

    /// Sent on from its own server, to the same server, the request is not followed: followed, it would come back
    /// with the vectors, asked twice.
    #[test]
    fn the_search_models_own_server_leads_nowhere_else() {
        let (base, count) = answering(&[("307 Temporary Redirect", "Location: /again\r\n", ""), (OK, JSON, VECTOR)]);
        assert!(Embedder::local(&base, Family::Gemma, 2).embed(&["x".to_string()]).is_err(), "the redirect, not its vectors");
        assert_eq!(count.load(std::sync::atomic::Ordering::SeqCst), 1, "asked once");
    }

    #[test]
    fn each_family_reads_queries_its_own_way() {
        assert!(Family::Gemma.query("x").starts_with("task: search result"));
        assert_eq!(Family::Gemma.passage("", "t"), "title: none | text: t");
        assert!(Family::Qwen3.query("x").ends_with("Query:x"));
        assert_eq!(Family::Qwen3.passage("Title", "t"), "t");
    }
}
