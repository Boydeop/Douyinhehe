use crate::{Scratch, measure_memory, seconds};
use anyhow::{Result, ensure};
use douyin_storage::Store;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs,
    path::Path,
    time::{Instant, UNIX_EPOCH},
};
use walkdir::WalkDir;

pub fn discover_history(root: &Path) -> Result<usize> {
    let mut snapshot = BTreeMap::new();
    for entry in WalkDir::new(root) {
        let entry = entry?;
        if entry.path().extension().is_some_and(|ext| ext == "mp4") && entry.path().is_file() {
            let metadata = entry.metadata()?;
            snapshot.insert(
                fs::canonicalize(entry.path())?,
                (
                    metadata.len(),
                    metadata.modified()?.duration_since(UNIX_EPOCH)?.as_nanos(),
                ),
            );
        }
    }
    std::hint::black_box(&snapshot);
    Ok(snapshot.len())
}

pub fn seed_store(store: &Store, count: usize) -> Result<()> {
    let mut connection = store.connect()?;
    let transaction = connection.transaction()?;
    {
        let mut sources = transaction.prepare("INSERT INTO sources(url,creator,evidence,commercial,derivative,platforms,created_at) VALUES(?1,'','',1,1,'youtube','2026')")?;
        let mut jobs = transaction.prepare("INSERT INTO render_jobs(job_key,status,payload,created_at,updated_at) VALUES(?1,?2,'{}','2026','2026')")?;
        for index in 0..count {
            sources.execute([format!("local://source-{index}")])?;
            jobs.execute([
                format!("job-{index}"),
                if index < count * 95 / 100 {
                    "done".into()
                } else {
                    "pending".into()
                },
            ])?;
        }
    }
    transaction.commit()?;
    Ok(())
}

pub fn workload(scratch: &Scratch, count: usize, repeats: usize) -> Result<Value> {
    let history = scratch.work.join("downloads");
    for index in 0..count {
        let folder = history.join(format!("creator-{}", index / 100));
        fs::create_dir_all(&folder)?;
        fs::write(folder.join(format!("old-{index}.mp4")), [])?;
    }
    let session = history.join("F2-current");
    fs::create_dir_all(&session)?;
    fs::write(session.join("new.mp4"), vec![b'x'; 2048])?;
    let mut output = json!({});
    for mode in ["history", "session-results"] {
        let mut samples = Vec::new();
        for _ in 0..repeats {
            let start = Instant::now();
            let examined = if mode == "history" {
                discover_history(&history)? + discover_history(&history)?
            } else {
                let result = scratch.work.join("f2-result.json");
                douyin_f2_worker::write_results(&session, &result)?;
                let result: Value = serde_json::from_slice(&fs::read(result)?)?;
                result["files"]
                    .as_array()
                    .ok_or_else(|| anyhow::anyhow!("Invalid native F2 manifest"))?
                    .len()
            };
            ensure!(
                examined
                    == if mode == "history" {
                        (count + 1) * 2
                    } else {
                        1
                    },
                "Unexpected discovery workload count"
            );
            samples.push(json!({"examined_files":examined,"seconds":seconds(start,6)}));
        }
        output[mode] = json!(samples);
    }
    let store = Store::open(scratch.work.join("sources.db"))?;
    seed_store(&store, count)?;
    for mode in ["all", "page"] {
        let ((rows, payload), peak, elapsed) = measure_memory(|| {
            let rows = store.sources(false, if mode == "all" { None } else { Some(51) }, 0)?;
            let payload = if mode == "all" {
                Some(
                    rows.iter()
                        .map(|row| {
                            format!(
                                "#{} · {} · {}",
                                row["id"],
                                row["niche"].as_str().unwrap_or(""),
                                row["url"].as_str().unwrap_or("")
                            )
                        })
                        .collect::<Vec<_>>()
                        .join("\n"),
                )
            } else {
                None
            };
            Ok((rows, payload))
        })?;
        output[format!("sources_{mode}")] =
            json!({"seconds":elapsed,"peak_bytes":peak,"rows":rows.len()});
        std::hint::black_box(payload);
    }
    for queries in [100, 1] {
        let start = Instant::now();
        for _ in 0..queries {
            std::hint::black_box(store.render_counts()?);
        }
        output[format!("counts_{queries}_queries")] = json!({"seconds":seconds(start,6)});
    }
    let start = Instant::now();
    for _ in 0..100 {
        std::hint::black_box(store.pending_render_count()?);
    }
    output["pending_100_queries"] = json!({"seconds":seconds(start,6)});
    Ok(output)
}

pub fn run(output: Option<&Path>) -> Result<()> {
    let scratch = Scratch::create(output, "history")?;
    let results = workload(&scratch, 10_000, 3)?;
    scratch.finish(results, json!({"discovery":"two full canonical-path+stat snapshots versus native F2 session manifest", "database":"10000 native Store sources/jobs; all versus 51 rows, 100/1 grouped counts and 100 pending counts"}))?;
    Ok(())
}
