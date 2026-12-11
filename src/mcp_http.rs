use reqwest::{
    blocking::{Client, Response},
    header::{HeaderValue, ACCEPT, CONTENT_TYPE},
    redirect::Policy,
};
use serde_json::{json, Value};
use std::{
    io::{BufRead, BufReader},
    sync::mpsc::{self, Receiver, Sender, SyncSender},
    thread,
    time::Duration,
};

pub fn connect(port: u16) -> (Sender<Value>, Receiver<Value>) {
    connect_url(format!("http://127.0.0.1:{port}/mcp"))
}

pub fn connect_url(url: String) -> (Sender<Value>, Receiver<Value>) {
    let (requests, input) = mpsc::channel();
    let (output, responses) = mpsc::sync_channel(16);
    thread::spawn(move || run(url, input, output));
    (requests, responses)
}

fn run(url: String, requests: Receiver<Value>, responses: SyncSender<Value>) {
    let mut connection = Client::builder()
        .no_proxy()
        .redirect(Policy::none())
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(600))
        .build()
        .map(|client| Connection {
            client,
            url,
            session: None,
            protocol: None,
        });
    let mut notification_error = None;
    for request in requests {
        let result = match &mut connection {
            Ok(connection) => {
                if let Some(error) = notification_error.take() {
                    Err(error)
                } else {
                    connection.exchange(&request)
                }
            }
            Err(error) => Err(error.to_string()),
        };
        let response = match result {
            Ok(Some(response)) => response,
            Ok(None) => continue,
            Err(error) if request.get("id").is_some() => json!({
                "jsonrpc":"2.0", "id":request["id"],
                "error":{"code":-32000,"message":error},
            }),
            Err(error) => {
                notification_error = Some(error);
                continue;
            }
        };
        if responses.send(response).is_err() {
            break;
        }
    }
    if let Ok(connection) = connection {
        if let Some(session) = connection.session {
            let request = connection
                .client
                .delete(connection.url)
                .header("Mcp-Session-Id", session)
                .timeout(Duration::from_secs(5));
            let _ = match connection.protocol {
                Some(protocol) => request.header("MCP-Protocol-Version", protocol),
                None => request,
            }
            .send();
        }
    }
}

struct Connection {
    client: Client,
    url: String,
    session: Option<HeaderValue>,
    protocol: Option<String>,
}

impl Connection {
    fn post(&self, message: &Value) -> Result<Response, String> {
        let mut request = self
            .client
            .post(&self.url)
            .header(ACCEPT, "application/json, text/event-stream")
            .json(message);
        if let Some(session) = &self.session {
            request = request.header("Mcp-Session-Id", session);
        }
        if let Some(protocol) = &self.protocol {
            request = request.header("MCP-Protocol-Version", protocol);
        }
        let response = request.send().map_err(|error| error.to_string())?;
        if response.status().is_success() {
            Ok(response)
        } else {
            Err(format!(
                "WanGP returned HTTP {} from {}.",
                response.status(),
                self.url
            ))
        }
    }

    fn exchange(&mut self, request: &Value) -> Result<Option<Value>, String> {
        let response = self.post(request)?;
        if request["method"] == "initialize" {
            self.session = response.headers().get("Mcp-Session-Id").cloned();
        }
        let Some(id) = request
            .get("id")
            .filter(|_| request.get("method").is_some())
        else {
            return Ok(None);
        };
        let stream = response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .is_some_and(|value| value.starts_with("text/event-stream"));
        let message: Value = if stream {
            read_events(BufReader::new(response), |message| {
                if let Some(method) = message.get("method").and_then(Value::as_str) {
                    if let Some(id) = message.get("id") {
                        let reply = if method == "ping" {
                            json!({"jsonrpc":"2.0","id":id,"result":{}})
                        } else {
                            json!({"jsonrpc":"2.0","id":id,"error":{"code":-32601,"message":"Method not supported"}})
                        };
                        self.post(&reply)?;
                    }
                    return Ok(false);
                }
                Ok(message.get("id") == Some(id))
            })?
        } else {
            response
                .json()
                .map_err(|error| format!("WanGP returned invalid MCP JSON. {error}"))?
        };
        if message.get("id") != Some(id) {
            return Err("WanGP returned a different MCP request ID.".into());
        }
        if request["method"] == "initialize" {
            self.protocol = message
                .pointer("/result/protocolVersion")
                .and_then(Value::as_str)
                .map(str::to_owned);
        }
        Ok(Some(message))
    }
}

fn read_events(
    reader: impl BufRead,
    mut matches: impl FnMut(&Value) -> Result<bool, String>,
) -> Result<Value, String> {
    let mut data = String::new();
    for line in reader.lines() {
        let line = line.map_err(|error| error.to_string())?;
        if let Some(value) = line.strip_prefix("data:") {
            data.push_str(value.strip_prefix(' ').unwrap_or(value));
            data.push('\n');
        } else if line.is_empty() && !data.is_empty() {
            let event: Value = serde_json::from_str(&data)
                .map_err(|error| format!("WanGP returned an invalid MCP event. {error}"))?;
            data.clear();
            for message in event
                .as_array()
                .map_or(std::slice::from_ref(&event), Vec::as_slice)
            {
                if matches(message)? {
                    return Ok(message.clone());
                }
            }
        }
    }
    Err("The WanGP event stream closed before returning the MCP response.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_matching_reply_from_multiline_sse() {
        let stream = b": connected\r\ndata: {\"method\":\"ping\",\"id\":99}\r\n\r\ndata: {\"id\":4,\r\ndata: \"result\":{}}\r\n\r\n";
        let mut seen = Vec::new();
        let reply = read_events(&stream[..], |message| {
            seen.push(message["id"].clone());
            Ok(message["id"] == 4)
        })
        .unwrap();
        assert_eq!(seen, vec![json!(99), json!(4)]);
        assert_eq!(reply["result"], json!({}));
    }
}
