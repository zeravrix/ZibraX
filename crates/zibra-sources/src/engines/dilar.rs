use crate::extractor::{
    apply_session_headers, fetch_html_resilient, is_cloudflare_challenge, parse_upload_date,
    HostUnavailable,
};
use crate::{MangaPageResult, Source};
use async_trait::async_trait;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use crypto_secretbox::aead::{Aead, KeyInit};
use crypto_secretbox::{Key, Nonce, XSalsa20Poly1305};
use p256::ecdh::diffie_hellman;
use p256::elliptic_curve::sec1::ToEncodedPoint;
use p256::{PublicKey, SecretKey};
use rand_core::OsRng;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use zibra_core::{Chapter, Manga, MangaPage, SourceTag};

pub struct DilarSource {
    client: reqwest::Client,
    base_url: String,
    secret_key: SecretKey,
    client_pub_raw: Vec<u8>,
    client_pub_b64: String,
}

impl DilarSource {
    pub fn new(client: reqwest::Client) -> Self {
        let secret_key = SecretKey::random(&mut OsRng);
        let client_pub_raw = secret_key
            .public_key()
            .to_encoded_point(false)
            .as_bytes()
            .to_vec();
        let client_pub_b64 = URL_SAFE_NO_PAD.encode(&client_pub_raw);
        Self {
            client,
            base_url: "https://dilar.tube".to_string(),
            secret_key,
            client_pub_raw,
            client_pub_b64,
        }
    }

    fn api_headers(&self) -> HashMap<String, String> {
        let mut h = HashMap::new();
        h.insert("Accept".to_string(), "application/json".to_string());
        h.insert("X-DH-Pub".to_string(), self.client_pub_b64.clone());
        h.insert("X-Crypto-Caps".to_string(), "17".to_string());
        h.insert("Referer".to_string(), format!("{}/", self.base_url));
        h
    }

    fn decrypt_envelope(&self, val: Value) -> anyhow::Result<Value> {
        let Some(v) = val.get("v").and_then(|x| x.as_u64()) else {
            return Ok(val);
        };
        let (Some(epk_s), Some(iv_s), Some(ct_s), Some(tag_s), Some(e_num)) = (
            val.get("epk").and_then(|x| x.as_str()),
            val.get("iv").and_then(|x| x.as_str()),
            val.get("ct").and_then(|x| x.as_str()),
            val.get("tag").and_then(|x| x.as_str()),
            val.get("e").and_then(|x| x.as_u64()),
        ) else {
            return Ok(val);
        };

        if v != 17 {
            anyhow::bail!("Dilar encrypted response v{} is not supported yet", v);
        }

        let epk = URL_SAFE_NO_PAD.decode(epk_s.trim_end_matches('='))?;
        let iv = URL_SAFE_NO_PAD.decode(iv_s.trim_end_matches('='))?;
        let ct = URL_SAFE_NO_PAD.decode(ct_s.trim_end_matches('='))?;
        let tag = URL_SAFE_NO_PAD.decode(tag_s.trim_end_matches('='))?;

        let peer_pk = PublicKey::from_sec1_bytes(&epk)?;
        let shared = diffie_hellman(self.secret_key.to_nonzero_scalar(), peer_pk.as_affine());

        let mut salt_key = Vec::with_capacity(epk.len() + self.client_pub_raw.len());
        salt_key.extend_from_slice(&epk);
        salt_key.extend_from_slice(&self.client_pub_raw);
        let mut salt_msg = Vec::with_capacity(2 + iv.len());
        salt_msg.extend_from_slice(&(iv.len() as u16).to_be_bytes());
        salt_msg.extend_from_slice(&iv);
        let salt = hmac_sha256(&salt_key, &salt_msg);

        let e_str = e_num.to_string();
        let mut blob = Vec::new();
        for part in [
            b"dilar.response.ecies.v17".as_slice(),
            b"17".as_slice(),
            e_str.as_bytes(),
            epk.as_slice(),
            iv.as_slice(),
        ] {
            blob.extend_from_slice(&(part.len() as u16).to_be_bytes());
            blob.extend_from_slice(part);
        }
        let digest_b64 = URL_SAFE_NO_PAD.encode(Sha256::digest(&blob));
        let info = format!("dilar.response.ecies.v17|{e_num}|{digest_b64}");

        let okm = hkdf_sha256(&salt, shared.raw_secret_bytes().as_slice(), info.as_bytes(), 56);
        let cipher = XSalsa20Poly1305::new(Key::from_slice(&okm[..32]));
        let mut sealed = Vec::with_capacity(tag.len() + ct.len());
        sealed.extend_from_slice(&tag);
        sealed.extend_from_slice(&ct);
        let plaintext = cipher
            .decrypt(Nonce::from_slice(&okm[32..56]), sealed.as_slice())
            .map_err(|_| anyhow::anyhow!("Failed to decrypt Dilar chapter payload"))?;
        Ok(serde_json::from_slice::<Value>(&plaintext)?)
    }

    async fn api_get(&self, url: &str) -> anyhow::Result<Value> {
        let mut req = apply_session_headers(self.client.get(url), url, false);
        for (k, v) in self.api_headers() {
            req = req.header(k, v);
        }
        let resp = req.send().await?;
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        if !status.is_success() {
            if is_cloudflare_challenge(status.as_u16(), &text) {
                return Err(anyhow::Error::new(HostUnavailable(format!(
                    "Cloudflare challenge on Dilar (HTTP {})",
                    status
                ))));
            }
            anyhow::bail!("Dilar returned HTTP {} at {}", status, url);
        }
        self.decrypt_envelope(serde_json::from_str::<Value>(&text)?)
    }

    async fn api_post(&self, url: &str, body_json: &str) -> anyhow::Result<Value> {
        let mut req = apply_session_headers(self.client.post(url), url, false)
            .header("Content-Type", "application/json")
            .body(body_json.to_string());
        for (k, v) in self.api_headers() {
            req = req.header(k, v);
        }
        let resp = req.send().await?;
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        if !status.is_success() {
            if is_cloudflare_challenge(status.as_u16(), &text) {
                return Err(anyhow::Error::new(HostUnavailable(format!(
                    "Cloudflare challenge on Dilar (HTTP {})",
                    status
                ))));
            }
            anyhow::bail!("Dilar POST returned HTTP {} at {}", status, url);
        }
        self.decrypt_envelope(serde_json::from_str::<Value>(&text)?)
    }

    fn parse_series(&self, raw: &Value) -> Option<Manga> {
        if raw
            .get("seriesType")
            .and_then(|s| s.get("title"))
            .and_then(|t| t.as_str())
            == Some("رواية")
        {
            return None;
        }
        let id = raw.get("id")?.to_string().trim_matches('"').to_string();
        let title = raw
            .get("title")
            .or_else(|| raw.get("name"))
            .and_then(|v| v.as_str())
            .unwrap_or("Untitled")
            .to_string();
        let cover = raw
            .get("cover")
            .and_then(|c| c.as_str())
            .map(|c| {
                let stem = c.rsplit_once('.').map(|(s, _)| s).unwrap_or(c);
                format!("{}/uploads/manga/cover/{}/large_{}.webp", self.base_url, id, stem)
            });
        let summary = raw
            .get("summary")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string();
        let genres: Vec<String> = raw
            .get("categories")
            .and_then(|c| c.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|g| g.get("name").and_then(|n| n.as_str()).map(String::from))
                    .collect()
            })
            .unwrap_or_default();

        let full_id = format!("{}/series/{}/{}", self.base_url, id, title.replace('/', "-"));
        let mut m = Manga::new(full_id, title, "DILAR");
        m.cover_url = cover;
        m.description = summary;
        m.genres = genres;
        m.is_manhwa = true;
        m.enrich_manhwa_tags();
        Some(m)
    }
}

#[async_trait]
impl Source for DilarSource {
    fn id(&self) -> &str { "DILAR" }
    fn name(&self) -> &str { "Dilar" }
    fn language(&self) -> &str { "ar" }
    fn base_url(&self) -> &str { &self.base_url }
    fn priority_rank(&self) -> u32 { 7 }
    fn tags(&self) -> &[SourceTag] {
        &[
            SourceTag::Arabic,
            SourceTag::Manhwa,
            SourceTag::Webtoon,
            SourceTag::OfficialApi,
            SourceTag::EcdhEncrypted,
            SourceTag::VerifiedWorking,
        ]
    }

    async fn popular(&self, _page: u32) -> anyhow::Result<MangaPageResult> {
        let root = self.api_get(&format!("{}/api/rankings", self.base_url)).await?;
        let items: Vec<Manga> = root
            .get("topSeries")
            .and_then(|v| v.as_array())
            .map(|arr| arr.iter().filter_map(|v| self.parse_series(v)).collect())
            .unwrap_or_default();
        Ok(MangaPageResult {
            has_next_page: false,
            items,
        })
    }

    async fn latest(&self, page: u32) -> anyhow::Result<MangaPageResult> {
        let p = page.max(1);
        let root = self
            .api_get(&format!("{}/api/series?page={}", self.base_url, p))
            .await?;
        let items: Vec<Manga> = root
            .get("series")
            .and_then(|v| v.as_array())
            .map(|arr| arr.iter().filter_map(|v| self.parse_series(v)).collect())
            .unwrap_or_default();
        let cur = root.get("currentPage").and_then(|v| v.as_u64()).unwrap_or(p as u64);
        let tot = root.get("totalPages").and_then(|v| v.as_u64()).unwrap_or(cur);
        Ok(MangaPageResult {
            has_next_page: cur < tot,
            items,
        })
    }

    async fn search(&self, page: u32, query: &str) -> anyhow::Result<MangaPageResult> {
        let body = serde_json::json!({
            "query": query.trim(),
            "page": page.max(1),
        })
        .to_string();
        let root = self
            .api_post(&format!("{}/api/search/filter", self.base_url), &body)
            .await?;
        let items: Vec<Manga> = root
            .get("rows")
            .and_then(|v| v.as_array())
            .map(|arr| arr.iter().filter_map(|v| self.parse_series(v)).collect())
            .unwrap_or_default();
        Ok(MangaPageResult {
            has_next_page: items.len() >= 20,
            items,
        })
    }

    async fn details(&self, manga: &Manga) -> anyhow::Result<Manga> {
        let series_id = manga
            .id
            .split("/series/")
            .nth(1)
            .and_then(|s| s.split('/').next())
            .unwrap_or(&manga.id);
        let root = self
            .api_get(&format!("{}/api/series/{}", self.base_url, series_id))
            .await?;
        Ok(self.parse_series(&root).unwrap_or_else(|| manga.clone()))
    }

    async fn chapters(&self, manga: &Manga) -> anyhow::Result<Vec<Chapter>> {
        let series_id = manga
            .id
            .split("/series/")
            .nth(1)
            .and_then(|s| s.split('/').next())
            .unwrap_or(&manga.id);
        let root = self
            .api_get(&format!("{}/api/series/{}/chapters", self.base_url, series_id))
            .await?;
        let mut list = Vec::new();
        if let Some(ch_arr) = root.get("chapters").and_then(|v| v.as_array()) {
            for ch in ch_arr {
                let ch_num_str = ch
                    .get("chapter")
                    .map(|v| v.to_string().trim_matches('"').to_string())
                    .unwrap_or_else(|| "0".to_string());
                let title_opt = ch.get("title").and_then(|t| t.as_str()).unwrap_or("");
                if let Some(rels) = ch.get("releases").and_then(|r| r.as_array()) {
                    for rel in rels {
                        let Some(rel_id) = rel.get("id").map(|v| v.to_string().trim_matches('"').to_string()) else {
                            continue;
                        };
                        let label = if title_opt.is_empty() {
                            format!("Chapter {}", ch_num_str)
                        } else {
                            format!("Ch. {} - {}", ch_num_str, title_opt)
                        };
                        let full_id = format!("{}/series/{}/{}#{}", self.base_url, series_id, ch_num_str, rel_id);
                        let num = ch_num_str.trim_end_matches(".00").parse::<f32>().ok();
                        let mut chapter = Chapter::new(full_id, manga.id.clone(), label, num, "DILAR");
                        chapter.upload_date = rel
                            .get("created_at")
                            .or_else(|| rel.get("updated_at"))
                            .or_else(|| ch.get("created_at"))
                            .or_else(|| ch.get("updated_at"))
                            .and_then(|v| v.as_str())
                            .and_then(parse_upload_date);
                        list.push(chapter);
                    }
                }
            }
        }
        Ok(list)
    }

    async fn pages(&self, chapter: &Chapter) -> anyhow::Result<Vec<MangaPage>> {
        let release_id = chapter
            .id
            .split('#')
            .nth(1)
            .and_then(|s| s.split('/').next())
            .unwrap_or(&chapter.id);
        let chapter_api = format!("{}/api/chapters/{}", self.base_url, release_id);
        let root = self.api_get(&chapter_api).await?;

        if let Some(storage_key) = root.get("storage_key").and_then(|s| s.as_str()) {
            let page_arr = root
                .get("pages")
                .and_then(|p| p.as_array())
                .filter(|a| !a.is_empty())
                .or_else(|| root.get("webp_pages").and_then(|p| p.as_array()));
            if let Some(arr) = page_arr {
                let mut pages = Vec::new();
                for (idx, item) in arr.iter().enumerate() {
                    let rel_opt = item
                        .get("url")
                        .and_then(|u| u.as_str())
                        .or_else(|| item.as_str());
                    if let Some(rel_path) = rel_opt {
                        let img_url = if rel_path.starts_with("http://") || rel_path.starts_with("https://") {
                            rel_path.to_string()
                        } else {
                            format!("{}/uploads/releases/{}/hq/{}", self.base_url, storage_key, rel_path)
                        };
                        pages.push(
                            MangaPage::new(idx, img_url, Some(format!("{}/", self.base_url)))
                                .with_headers(self.api_headers()),
                        );
                    }
                }
                if !pages.is_empty() {
                    return Ok(pages);
                }
            }
        }

        if root.get("free_pass_required").and_then(|v| v.as_bool()) == Some(true) {
            return Err(anyhow::Error::new(HostUnavailable(
                "Dilar requires passing the Cloudflare Turnstile check in Z Browser to unlock chapter pages"
                    .to_string(),
            )));
        }

        let clean_url = chapter.id.split('#').next().unwrap_or(&chapter.id);
        let _ = fetch_html_resilient(&self.client, clean_url, Some(&format!("{}/", self.base_url))).await?;
        anyhow::bail!("Dilar returned no readable chapter images (storage_key missing)")
    }
}

fn hmac_sha256(key: &[u8], data: &[u8]) -> [u8; 32] {
    let mut k_block = [0u8; 64];
    if key.len() > 64 {
        k_block[..32].copy_from_slice(&Sha256::digest(key));
    } else {
        k_block[..key.len()].copy_from_slice(key);
    }
    let mut ipad = [0x36u8; 64];
    let mut opad = [0x5cu8; 64];
    for i in 0..64 {
        ipad[i] ^= k_block[i];
        opad[i] ^= k_block[i];
    }
    let mut inner = Sha256::new();
    inner.update(ipad);
    inner.update(data);
    let inner_hash = inner.finalize();

    let mut outer = Sha256::new();
    outer.update(opad);
    outer.update(inner_hash);
    outer.finalize().into()
}

fn hkdf_sha256(salt: &[u8], ikm: &[u8], info: &[u8], len: usize) -> Vec<u8> {
    let prk = hmac_sha256(salt, ikm);
    let mut okm = Vec::with_capacity(len);
    let mut prev: Vec<u8> = Vec::new();
    let mut counter = 1u8;
    while okm.len() < len {
        let mut msg = Vec::with_capacity(prev.len() + info.len() + 1);
        msg.extend_from_slice(&prev);
        msg.extend_from_slice(info);
        msg.push(counter);
        let block = hmac_sha256(&prk, &msg);
        prev = block.to_vec();
        let take = (len - okm.len()).min(32);
        okm.extend_from_slice(&block[..take]);
        counter += 1;
    }
    okm
}

#[cfg(test)]
mod tests {
    use super::*;
    use crypto_secretbox::aead::Aead;

    #[test]
    fn decrypts_v17_ecdh_xsalsa20poly1305_envelope() {
        let client_src = DilarSource::new(reqwest::Client::new());
        let server_sk = SecretKey::random(&mut OsRng);
        let epk = server_sk.public_key().to_encoded_point(false).as_bytes().to_vec();
        let iv = b"123456789012".to_vec();
        let e_num = 1u64;

        let client_pk = PublicKey::from_sec1_bytes(&client_src.client_pub_raw).unwrap();
        let shared = diffie_hellman(server_sk.to_nonzero_scalar(), client_pk.as_affine());

        let mut salt_key = Vec::new();
        salt_key.extend_from_slice(&epk);
        salt_key.extend_from_slice(&client_src.client_pub_raw);
        let mut salt_msg = Vec::new();
        salt_msg.extend_from_slice(&(iv.len() as u16).to_be_bytes());
        salt_msg.extend_from_slice(&iv);
        let salt = hmac_sha256(&salt_key, &salt_msg);

        let mut blob = Vec::new();
        for part in [
            b"dilar.response.ecies.v17".as_slice(),
            b"17".as_slice(),
            b"1".as_slice(),
            epk.as_slice(),
            iv.as_slice(),
        ] {
            blob.extend_from_slice(&(part.len() as u16).to_be_bytes());
            blob.extend_from_slice(part);
        }
        let digest_b64 = URL_SAFE_NO_PAD.encode(Sha256::digest(&blob));
        let info = format!("dilar.response.ecies.v17|1|{digest_b64}");
        let okm = hkdf_sha256(&salt, shared.raw_secret_bytes().as_slice(), info.as_bytes(), 56);

        let cipher = XSalsa20Poly1305::new(Key::from_slice(&okm[..32]));
        let sealed = cipher
            .encrypt(Nonce::from_slice(&okm[32..56]), br#"{"storage_key":"sk","pages":[{"url":"1.webp"}]}"#.as_slice())
            .unwrap();
        let (tag, ct) = sealed.split_at(16);

        let env = serde_json::json!({
            "v": 17,
            "e": e_num,
            "epk": URL_SAFE_NO_PAD.encode(&epk),
            "iv": URL_SAFE_NO_PAD.encode(&iv),
            "ct": URL_SAFE_NO_PAD.encode(ct),
            "tag": URL_SAFE_NO_PAD.encode(tag),
        });
        let dec = client_src.decrypt_envelope(env).expect("must decrypt v17");
        assert_eq!(dec["storage_key"], "sk");
        assert_eq!(dec["pages"][0]["url"], "1.webp");
    }
}
