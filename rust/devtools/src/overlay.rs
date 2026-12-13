use crate::{Scratch, measure_memory, seconds};
use anyhow::{Result, ensure};
use douyin_integrations::{
    CancelToken, HttpRequest, HttpResponse, HttpTransport, PostizClient, postiz::clear_schema_cache,
};
use douyin_storage::Store;
use serde_json::{Value, json};
use std::{
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

/// The real Postiz client/cache/concurrent loader calls this offline transport.
/// Latency is controlled; call/overlap counts are observations of actual calls.
#[derive(Default)]
pub struct SchemaTransport {
    pub calls: AtomicUsize,
    pub active: AtomicUsize,
    pub peak: AtomicUsize,
    pub delay: Duration,
}
impl SchemaTransport {
    pub fn new(delay: Duration) -> Self {
        Self {
            delay,
            ..Self::default()
        }
    }
}
impl HttpTransport for SchemaTransport {
    fn send(&self, request: HttpRequest) -> douyin_integrations::Result<HttpResponse> {
        let value = if request.url.ends_with("/integrations") {
            json!(
                (0..20)
                    .map(|index| json!({"id":index.to_string()}))
                    .collect::<Vec<_>>()
            )
        } else {
            self.calls.fetch_add(1, Ordering::Relaxed);
            let active = self.active.fetch_add(1, Ordering::AcqRel) + 1;
            self.peak.fetch_max(active, Ordering::Relaxed);
            thread::sleep(self.delay);
            self.active.fetch_sub(1, Ordering::AcqRel);
            json!({"output":{"settings":{"properties":{"title":{"type":"string"}}}}})
        };
        Ok(HttpResponse {
            status: 200,
            body: serde_json::to_vec(&value)?,
        })
    }
}

pub fn schema_concurrency(repeats: usize) -> Result<Value> {
    let mut results = json!({});
    for concurrency in [1, 4] {
        let mut samples = Vec::new();
        for _ in 0..repeats {
            clear_schema_cache();
            let transport = Arc::new(SchemaTransport::new(Duration::from_millis(10)));
            let client = PostizClient::with_transport(
                "synthetic-benchmark",
                "https://benchmark.invalid",
                transport.clone(),
            )?;
            let start = Instant::now();
            let rows = client.load_channel_schemas(false, concurrency, &CancelToken::new())?;
            ensure!(
                rows.len() == 20 && rows.iter().all(|row| row["schema"].is_object()),
                "Schema workload failed to retrieve all 20 settings"
            );
            let calls = transport.calls.load(Ordering::Relaxed);
            let peak = transport.peak.load(Ordering::Relaxed);
            ensure!(
                calls == 20 && peak <= concurrency && peak > 0,
                "Schema workload counters are invalid"
            );
            samples.push(json!({"seconds":seconds(start,6),"calls":calls,"peak":peak}));
        }
        results[format!("schemas_{concurrency}")] = json!(samples);
    }
    clear_schema_cache();
    Ok(results)
}

pub fn seed_products(store: &Store, count: usize) -> Result<()> {
    let mut connection = store.connect()?;
    let transaction = connection.transaction()?;
    {
        let mut insert = transaction.prepare("INSERT INTO products(name,niche,affiliate_url,campaign,created_at) VALUES(?1,'niche',?2,'campaign','2026')")?;
        for index in 0..count {
            insert.execute([
                format!("Product {index} {}", "description ".repeat(10)),
                format!("https://shop.test/{}", "x".repeat(100)),
            ])?;
        }
    }
    transaction.commit()?;
    Ok(())
}

pub fn product_queries(store: &Store) -> Result<Value> {
    let mut results = json!({});
    for mode in ["all", "page"] {
        let ((rows, payload), peak, elapsed) = measure_memory(|| {
            let rows = store.products(if mode == "all" { -1 } else { 51 }, 0)?;
            let payload = if mode == "all" {
                Some(
                    rows.iter()
                        .map(serde_json::to_string)
                        .collect::<std::result::Result<Vec<_>, _>>()?
                        .join("\n"),
                )
            } else {
                None
            };
            Ok((rows, payload))
        })?;
        results[format!("products_{mode}")] =
            json!({"seconds":elapsed,"peak_bytes":peak,"rows":rows.len()});
        std::hint::black_box(payload);
    }
    Ok(results)
}

pub fn run(output: Option<&Path>) -> Result<()> {
    let scratch = Scratch::create(output, "overlay")?;
    let mut results = schema_concurrency(3)?;
    let store = Store::open(scratch.work.join("products.db"))?;
    seed_products(&store, 10_000)?;
    results
        .as_object_mut()
        .unwrap()
        .extend(product_queries(&store)?.as_object().unwrap().clone());
    // Actual media cache APIs are opt-in and supplied by the native media owner.
    let text = "MUA NGAY SẢN PHẨM ƯU ĐÃI HÔM NAY, XEM MÔ TẢ TRONG TRANG KÊNH TRƯỚC KHI ĐẶT HÀNG. ";
    for mode in ["cold", "reuse_fonts", "reuse_layout"] {
        douyin_media::overlay::benchmark_cache_clear_fonts();
        douyin_media::overlay::benchmark_cache_clear_layout()?;
        let start = Instant::now();
        let mut misses = 0;
        for _ in 0..50 {
            if mode == "cold" {
                douyin_media::overlay::benchmark_cache_clear_fonts();
            }
            if mode != "reuse_layout" {
                douyin_media::overlay::benchmark_cache_clear_layout()?;
            }
            let before = douyin_media::overlay::benchmark_font_loads();
            std::hint::black_box(douyin_media::overlay::layout_cta(
                text, 720, 1280, 90, "bottom",
            )?);
            misses += douyin_media::overlay::benchmark_font_loads() - before;
        }
        results[format!("layout_{mode}")] = json!({"seconds":seconds(start,6),"font_loads":misses});
    }
    let mut receipts = douyin_desktop::benchmark_support::benchmark_receipts(&scratch.work)?;
    let mut receipt_method = receipts
        .as_object_mut()
        .unwrap()
        .remove("method")
        .ok_or_else(|| anyhow::anyhow!("Native receipt benchmark omitted method metadata"))?;
    for mode in ["sync", "async"] {
        receipt_method[format!("{mode}_egui_frames")] = receipts[format!("receipts_{mode}")]
            .as_object_mut()
            .unwrap()
            .remove("egui_frames")
            .ok_or_else(|| anyhow::anyhow!("Native receipt benchmark omitted frame count"))?;
    }
    results
        .as_object_mut()
        .unwrap()
        .extend(receipts.as_object().unwrap().clone());
    scratch.finish(results, json!({"schemas":"20 real native Postiz schema requests per sample, offline transport with 10 ms controlled latency", "products":"10000 native Store rows; all rows serialized as JSON strings versus 51-row page", "layout":"50 actual CTA layouts; actual native FreeType face-load counter and real cache resets", "receipts":receipt_method}))?;
    Ok(())
}
