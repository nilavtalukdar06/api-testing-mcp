use std::error::Error as _;
use std::fmt;
use std::io::Write;
use std::time::{Duration, Instant};

use flate2::write::{DeflateDecoder, GzDecoder, ZlibDecoder};
use reqwest::header::{CONTENT_ENCODING, HeaderMap, HeaderName, HeaderValue};
use reqwest::redirect::Policy;
use reqwest::{Client, Response};

#[derive(Debug)]
pub struct NetworkError {
    pub name: &'static str,
    pub detail: String,
}

impl NetworkError {
    pub fn new(name: &'static str, detail: impl Into<String>) -> Self {
        NetworkError {
            name,
            detail: detail.into(),
        }
    }

    pub fn unusable(detail: impl Into<String>) -> Self {
        NetworkError::new("ValueError", detail)
    }

    pub fn is_connect(&self) -> bool {
        self.name == "ConnectError"
    }
}

impl fmt::Display for NetworkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.name, self.detail)
    }
}

impl From<reqwest::Error> for NetworkError {
    fn from(error: reqwest::Error) -> Self {
        let name = match () {
            () if error.is_connect() && error.is_timeout() => "ConnectTimeout",
            () if error.is_timeout() => "ReadTimeout",
            () if error.is_connect() => "ConnectError",
            () if error.is_redirect() => "TooManyRedirects",
            () if error.is_builder() => "InvalidURL",
            () => "",
        };
        if name.ends_with("Timeout") {
            return NetworkError::new(name, "timed out");
        }

        let error = error.without_url();
        let mut detail = error.to_string();
        let mut io_error = None;
        let mut source = error.source();
        while let Some(cause) = source {
            detail = cause.to_string();
            io_error = cause
                .downcast_ref::<std::io::Error>()
                .and_then(|io| io.raw_os_error());
            source = cause.source();
        }
        if let Some(number) = io_error {
            detail = detail.replace(&format!(" (os error {number})"), "");
            detail = format!("[Errno {number}] {detail}");
        }
        let name = match name {
            "" if io_error.is_some() => "ReadError",
            "" => "RemoteProtocolError",
            name => name,
        };
        NetworkError::new(name, detail)
    }
}

pub fn client(timeout: Duration, redirects: usize) -> Result<Client, NetworkError> {
    let policy = if redirects == 0 {
        Policy::none()
    } else {
        Policy::limited(redirects)
    };
    Ok(Client::builder()
        .http1_only()
        .redirect(policy)
        .connect_timeout(timeout)
        .read_timeout(timeout)
        .build()?)
}

pub fn header_map<'a>(
    headers: impl IntoIterator<Item = (&'a str, &'a str)>,
) -> Result<HeaderMap, NetworkError> {
    let mut map = HeaderMap::new();
    for (name, value) in headers {
        let illegal = |what: &str| {
            NetworkError::new(
                "LocalProtocolError",
                format!("Illegal header {what}: {name:?}"),
            )
        };
        let header = HeaderName::from_bytes(name.as_bytes()).map_err(|_| illegal("name"))?;
        if value.trim() != value {
            return Err(illegal("value for"));
        }
        let value = HeaderValue::from_str(value).map_err(|_| illegal("value for"))?;
        map.append(header, value);
    }
    map.entry("accept-encoding")
        .or_insert(HeaderValue::from_static("gzip, deflate"));
    Ok(map)
}

pub async fn read_body(
    mut response: Response,
    limit: usize,
    deadline: Option<Instant>,
) -> Result<(Vec<u8>, bool), NetworkError> {
    let encodings = response.headers().get_all(CONTENT_ENCODING);
    let mut decoders: Vec<Decoder> = encodings
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .filter_map(Decoder::for_encoding)
        .collect();
    decoders.reverse();

    let mut body = Vec::new();
    let mut is_empty = true;
    while let Some(chunk) = response.chunk().await? {
        is_empty &= chunk.is_empty();
        let mut chunk = chunk.to_vec();
        for decoder in &mut decoders {
            chunk = decoder.feed(chunk)?;
        }
        body.append(&mut chunk);
        if body.len() > limit || deadline.is_some_and(|deadline| Instant::now() > deadline) {
            body.truncate(limit);
            return Ok((body, true));
        }
    }
    if is_empty {
        return Ok((body, false));
    }
    let mut rest = Vec::new();
    for decoder in &mut decoders {
        rest = decoder.feed(rest)?;
        rest.append(&mut decoder.finish()?);
    }
    body.append(&mut rest);
    let truncated = body.len() > limit;
    body.truncate(limit);
    Ok((body, truncated))
}

enum Decoder {
    Gzip(GzDecoder<Vec<u8>>),
    Deflate,
    Zlib(ZlibDecoder<Vec<u8>>),
    RawDeflate(DeflateDecoder<Vec<u8>>),
}

impl Decoder {
    fn for_encoding(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "gzip" => Some(Decoder::Gzip(GzDecoder::new(Vec::new()))),
            "deflate" => Some(Decoder::Deflate),
            _ => None,
        }
    }

    fn feed(&mut self, data: Vec<u8>) -> Result<Vec<u8>, NetworkError> {
        if data.is_empty() {
            return Ok(data);
        }
        if matches!(self, Decoder::Deflate) {
            *self = if data[0] & 0x0f == 8 {
                Decoder::Zlib(ZlibDecoder::new(Vec::new()))
            } else {
                Decoder::RawDeflate(DeflateDecoder::new(Vec::new()))
            };
        }
        let written = match self {
            Decoder::Gzip(decoder) => decoder.write_all(&data).and_then(|()| decoder.flush()),
            Decoder::Zlib(decoder) => decoder.write_all(&data).and_then(|()| decoder.flush()),
            Decoder::RawDeflate(decoder) => decoder.write_all(&data).and_then(|()| decoder.flush()),
            Decoder::Deflate => Ok(()),
        };
        written.map_err(|error| NetworkError::new("DecodingError", error.to_string()))?;
        Ok(self.take())
    }

    fn finish(&mut self) -> Result<Vec<u8>, NetworkError> {
        let _ = match self {
            Decoder::Gzip(decoder) if decoder.header().is_none() => {
                return Err(NetworkError::new("DecodingError", "invalid gzip header"));
            }
            Decoder::Gzip(decoder) => decoder.try_finish(),
            Decoder::Zlib(decoder) => decoder.try_finish(),
            Decoder::RawDeflate(decoder) => decoder.try_finish(),
            Decoder::Deflate => Ok(()),
        };
        Ok(self.take())
    }

    fn take(&mut self) -> Vec<u8> {
        match self {
            Decoder::Gzip(decoder) => std::mem::take(decoder.get_mut()),
            Decoder::Zlib(decoder) => std::mem::take(decoder.get_mut()),
            Decoder::RawDeflate(decoder) => std::mem::take(decoder.get_mut()),
            Decoder::Deflate => Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::Compression;
    use flate2::write::{DeflateEncoder, GzEncoder, ZlibEncoder};

    fn decode(encoding: &str, data: &[u8]) -> Vec<u8> {
        let mut decoder = Decoder::for_encoding(encoding).unwrap();
        let mut body = Vec::new();
        for chunk in data.chunks(7) {
            body.append(&mut decoder.feed(chunk.to_vec()).unwrap());
        }
        body.append(&mut decoder.finish().unwrap());
        body
    }

    #[test]
    fn compressed_bodies_are_read_in_pieces() {
        let text = b"hello hello hello, a longer text to compress".repeat(20);
        let mut gzip = GzEncoder::new(Vec::new(), Compression::default());
        gzip.write_all(&text).unwrap();
        assert_eq!(decode("gzip", &gzip.finish().unwrap()), text);
        let mut zlib = ZlibEncoder::new(Vec::new(), Compression::default());
        zlib.write_all(&text).unwrap();
        assert_eq!(decode("deflate", &zlib.finish().unwrap()), text);
        let mut raw = DeflateEncoder::new(Vec::new(), Compression::default());
        raw.write_all(&text).unwrap();
        assert_eq!(decode("Deflate", &raw.finish().unwrap()), text);
    }
}
