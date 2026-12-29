//! Bounded, stateless primitives for the embedded JavaScript modules. The
//! bridge is passed to the installers, never registered as a host global.
use aes::cipher::{block_padding::Pkcs7, BlockDecryptMut, BlockEncryptMut, KeyIvInit};
use base64::{engine::general_purpose, Engine};
use hmac::{Hmac, Mac};
use md5::Md5;
use rquickjs::{Ctx, Exception, Function, Object, Result, TypedArray};
use sha1::Sha1;
use sha2::{Digest, Sha224, Sha256, Sha384, Sha512};
use subtle::ConstantTimeEq;
use url::{quirks, Url};

// Native work cannot be interrupted mid-call. Bound each operation and copy
// results into QuickJS-owned storage so retained buffers count against its heap.
const MAX_BYTES: usize = 2 * 1024 * 1024;
const MAX_URL: usize = 64 * 1024;
type Bytes<'js> = TypedArray<'js, u8>;

fn copy_bytes(input: &Bytes<'_>) -> Result<Vec<u8>> {
    // SAFETY: no callback into JS until the slice has been copied or discarded.
    match unsafe { input.as_bytes() } {
        Some(bytes) if bytes.len() <= MAX_BYTES => Ok(bytes.to_vec()),
        Some(_) => Err(Exception::throw_range(input.ctx(), "input exceeds 2 MiB")),
        None => Err(Exception::throw_type(input.ctx(), "detached buffer")),
    }
}

fn compress<'js>(
    ctx: Ctx<'js>,
    operation: String,
    input: Bytes<'js>,
    level: i32,
    limit: usize,
) -> Result<Bytes<'js>> {
    use flate2::{read, Compression};
    use std::io::Read;

    let bytes = copy_bytes(&input)?;
    let data = bytes.as_slice();
    let compression = match level {
        -1 => Compression::default(),
        0..=9 => Compression::new(level as u32),
        _ => return Err(Exception::throw_range(&ctx, "invalid compression level")),
    };
    // Keep the Brotli window and quality bounded for synchronous execution.
    let reader: Box<dyn Read + '_> = match operation.as_str() {
        "gzipSync" => Box::new(read::GzEncoder::new(data, compression)),
        "gunzipSync" => Box::new(read::MultiGzDecoder::new(data)),
        "deflateSync" => Box::new(read::ZlibEncoder::new(data, compression)),
        "inflateSync" => Box::new(read::ZlibDecoder::new(data)),
        "deflateRawSync" => Box::new(read::DeflateEncoder::new(data, compression)),
        "inflateRawSync" => Box::new(read::DeflateDecoder::new(data)),
        "brotliCompressSync" => Box::new(brotli::CompressorReader::new(data, 8192, 5, 20)),
        "brotliDecompressSync" => Box::new(brotli::Decompressor::new(data, 8192)),
        _ => return Err(Exception::throw_type(&ctx, "unknown compression operation")),
    };
    let limit = limit.min(MAX_BYTES);
    let mut output = Vec::new();
    reader
        .take(limit as u64 + 1)
        .read_to_end(&mut output)
        .map_err(|_| Exception::throw_message(&ctx, "invalid compressed data"))?;
    if output.len() > limit {
        return Err(Exception::throw_range(
            &ctx,
            "compression output exceeds limit",
        ));
    }
    Bytes::new_copy(ctx, output)
}

fn random(ctx: Ctx<'_>, size: usize) -> Result<Bytes<'_>> {
    if size > 65536 {
        return Err(Exception::throw_range(&ctx, "random size exceeds 65536"));
    }
    let mut data = vec![0; size];
    getrandom::fill(&mut data)
        .map_err(|_| Exception::throw_message(&ctx, "random source unavailable"))?;
    Bytes::new_copy(ctx, data)
}

fn from_text(ctx: Ctx<'_>, encoding: String, text: String) -> Result<Bytes<'_>> {
    if text.len() > MAX_BYTES {
        return Err(Exception::throw_range(&ctx, "input exceeds 2 MiB"));
    }
    let data = match encoding.as_str() {
        "utf8" => text.into_bytes(),
        "latin1" | "ascii" => text.encode_utf16().map(|unit| unit as u8).collect(),
        "utf16le" => text.encode_utf16().flat_map(u16::to_le_bytes).collect(),
        "hex" => hex::decode(text).map_err(|_| Exception::throw_type(&ctx, "invalid hex"))?,
        "base64" | "base64url" => {
            let normalized = text
                .replace([' ', '\r', '\n', '\t', '\x0c'], "")
                .replace('-', "+")
                .replace('_', "/");
            let engine = if normalized.ends_with('=') {
                general_purpose::STANDARD
            } else {
                general_purpose::STANDARD_NO_PAD
            };
            engine
                .decode(normalized)
                .map_err(|_| Exception::throw_type(&ctx, "invalid base64"))?
        }
        _ => return Err(Exception::throw_type(&ctx, "unsupported encoding")),
    };
    Bytes::new_copy(ctx, data)
}

fn to_text(ctx: Ctx<'_>, encoding: String, input: Bytes<'_>) -> Result<String> {
    let data = copy_bytes(&input)?;
    Ok(match encoding.as_str() {
        "utf8" => String::from_utf8_lossy(&data).into_owned(),
        "utf8-strict" => {
            String::from_utf8(data).map_err(|_| Exception::throw_type(&ctx, "malformed UTF-8"))?
        }
        "ascii" => data.iter().map(|b| char::from(b & 127)).collect(),
        "latin1" => data.into_iter().map(char::from).collect(),
        "utf16le" => {
            let units = data
                .as_chunks::<2>()
                .0
                .iter()
                .copied()
                .map(u16::from_le_bytes);
            char::decode_utf16(units)
                .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
                .collect()
        }
        "hex" => hex::encode(data),
        "base64" => general_purpose::STANDARD.encode(data),
        "base64url" => general_purpose::URL_SAFE_NO_PAD.encode(data),
        _ => return Err(Exception::throw_type(&ctx, "unsupported encoding")),
    })
}

fn digest<'js>(
    ctx: Ctx<'js>,
    name: String,
    input: Bytes<'js>,
    key: Option<Bytes<'js>>,
) -> Result<Bytes<'js>> {
    let data = copy_bytes(&input)?;
    let key = key.as_ref().map(copy_bytes).transpose()?;
    macro_rules! hash {
        ($algorithm:ty) => {
            if let Some(key) = key {
                let mut mac = <Hmac<$algorithm> as Mac>::new_from_slice(&key)
                    .map_err(|_| Exception::throw_type(&ctx, "invalid HMAC key"))?;
                mac.update(&data);
                mac.finalize().into_bytes().to_vec()
            } else {
                <$algorithm>::digest(&data).to_vec()
            }
        };
    }
    let output = match name.as_str() {
        "md5" => hash!(Md5),
        "sha1" => hash!(Sha1),
        "sha224" => hash!(Sha224),
        "sha256" => hash!(Sha256),
        "sha384" => hash!(Sha384),
        "sha512" => hash!(Sha512),
        _ => return Err(Exception::throw_type(&ctx, "unsupported hash algorithm")),
    };
    Bytes::new_copy(ctx, output)
}

fn timing_safe_equal(ctx: Ctx<'_>, left: Bytes<'_>, right: Bytes<'_>) -> Result<bool> {
    let left = copy_bytes(&left)?;
    let right = copy_bytes(&right)?;
    if left.len() != right.len() {
        return Err(Exception::throw_range(&ctx, "byte lengths must match"));
    }
    Ok(left.ct_eq(&right).into())
}

// CryptoJS's default passphrase format uses OpenSSL's legacy EVP_BytesToKey
// (MD5, one iteration), an eight-byte salt and AES-256-CBC with PKCS#7 padding.
fn aes_passphrase<'js>(
    ctx: Ctx<'js>,
    decrypt: bool,
    input: Bytes<'js>,
    password: Bytes<'js>,
    salt: Bytes<'js>,
) -> Result<Bytes<'js>> {
    let data = copy_bytes(&input)?;
    let password = copy_bytes(&password)?;
    let salt = copy_bytes(&salt)?;
    if salt.len() != 8 {
        return Err(Exception::throw_type(&ctx, "expected 8-byte salt"));
    }
    let mut material = [0u8; 48];
    let mut hash = Md5::new();
    for block in material.as_chunks_mut::<16>().0 {
        hash.update(&password);
        hash.update(&salt);
        block.copy_from_slice(&hash.finalize_reset());
        hash.update(*block);
    }
    let (key, iv) = material.split_at(32);
    let invalid = || Exception::throw_type(&ctx, "invalid AES data");
    let result = if decrypt {
        cbc::Decryptor::<aes::Aes256>::new_from_slices(key, iv)
            .map_err(|_| invalid())?
            .decrypt_padded_vec_mut::<Pkcs7>(&data)
            .map_err(|_| invalid())?
    } else {
        cbc::Encryptor::<aes::Aes256>::new_from_slices(key, iv)
            .map_err(|_| invalid())?
            .encrypt_padded_vec_mut::<Pkcs7>(&data)
    };
    Bytes::new_copy(ctx, result)
}

fn url_parts<'js>(
    ctx: Ctx<'js>,
    href: String,
    field: String,
    value: String,
) -> Result<Object<'js>> {
    let invalid = || Exception::throw_type(&ctx, "invalid URL");
    if href.len() > MAX_URL || value.len() > MAX_URL {
        return Err(Exception::throw_range(&ctx, "URL exceeds 64 KiB"));
    }
    let mut url = Url::parse(&href).map_err(|_| invalid())?;
    match field.as_str() {
        "" => (),
        "join" => url = url.join(&value).map_err(|_| invalid())?,
        "protocol" => quirks::set_protocol(&mut url, &value).map_err(|_| invalid())?,
        "username" => quirks::set_username(&mut url, &value).map_err(|_| invalid())?,
        "password" => quirks::set_password(&mut url, &value).map_err(|_| invalid())?,
        "host" => quirks::set_host(&mut url, &value).map_err(|_| invalid())?,
        "hostname" => quirks::set_hostname(&mut url, &value).map_err(|_| invalid())?,
        "port" => quirks::set_port(&mut url, &value).map_err(|_| invalid())?,
        "pathname" => quirks::set_pathname(&mut url, &value),
        "search" => quirks::set_search(&mut url, &value),
        "hash" => quirks::set_hash(&mut url, &value),
        _ => return Err(invalid()),
    }
    if url.as_str().len() > MAX_URL {
        return Err(Exception::throw_range(&ctx, "URL exceeds 64 KiB"));
    }
    let result = Object::new_proto(ctx, None)?;
    result.set("href", url.as_str())?;
    result.set("origin", quirks::origin(&url))?;
    result.set("protocol", quirks::protocol(&url))?;
    result.set("username", quirks::username(&url))?;
    result.set("password", quirks::password(&url))?;
    result.set("host", quirks::host(&url))?;
    result.set("hostname", quirks::hostname(&url))?;
    result.set("port", quirks::port(&url))?;
    result.set("pathname", quirks::pathname(&url))?;
    result.set("search", quirks::search(&url))?;
    result.set("hash", quirks::hash(&url))?;
    Ok(result)
}

pub(super) fn install(ctx: &Ctx<'_>) -> Result<()> {
    let host = Object::new(ctx.clone())?;
    host.set("fromText", Function::new(ctx.clone(), from_text)?)?;
    host.set("toText", Function::new(ctx.clone(), to_text)?)?;
    host.set("random", Function::new(ctx.clone(), random)?)?;
    host.set("compress", Function::new(ctx.clone(), compress)?)?;
    host.set("digest", Function::new(ctx.clone(), digest)?)?;
    host.set(
        "timingSafeEqual",
        Function::new(ctx.clone(), timing_safe_equal)?,
    )?;
    host.set("aes", Function::new(ctx.clone(), aes_passphrase)?)?;
    host.set("url", Function::new(ctx.clone(), url_parts)?)?;
    let install: Function = crate::eval_named(
        ctx,
        include_str!("builtin-modules.js"),
        "builtin-modules.js",
    )?;
    let crypto: Function = crate::eval_named(ctx, include_str!("crypto.js"), "crypto.js")?;
    let urls: Function = crate::eval_named(ctx, include_str!("url.js"), "url.js")?;
    let lodash: Object = crate::eval_named(ctx, include_str!("lodash.js"), "lodash.js")?;
    install.call((host, crypto, urls, lodash))
}
