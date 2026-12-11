"""Original Store scenarios, recorded against disposable databases only.

Normalization is restricted to generated UUIDs and wall-clock fields. Business
payloads, ordering, statuses, attempt counts, errors and lease decisions remain.
"""
import json
from pathlib import Path
import tempfile

from douyinhehe.core import Store, LicenseGrant


def scenario(seed):
    with tempfile.TemporaryDirectory(prefix="store-oracle-") as directory:
        store = Store(Path(directory) / "state.db")
        results = {}
        grant = LicenseGrant(f"local://视频-{seed}", "private", "proof", True, True, "youtube")
        source = store.save_source(grant, "Nhà bếp", 88)
        store.register_download_source(grant, "Gia dụng")
        store.save_source(grant)
        store.update_download(grant.original_url, Path("ROOT/video.mp4"))
        results["sources"] = store.sources(downloaded_only=True, limit=51)
        product = store.save_product("  Giá treo ", " Kitchen ", "https://shop.test/item?ref=1", " C ")
        store.record_results(product, 100 + seed, 5, 25000)
        results["products"] = store.products()
        store.cache_set("key", "一")
        store.cache_set("key", "hai")
        results["cache"] = [store.cache_get("missing"), store.cache_get("key")]
        store.record_publication(source, "youtube", "2030", "provider", "accepted")
        results["publications"] = store.publications()
        jobs = [("one", {"file":"ROOT/a.mp4","creator":"private","evidence":"proof","expires_on":"2030-01-01"}), ("two", {})]
        results["enqueue"] = store.enqueue_renders(jobs + jobs[:1])
        first = store.claim_next_render()
        identifier, owner = first["id"], first["owner_token"]
        results["first_claim"] = first
        results["heartbeats"] = [store.heartbeat_render(identifier,owner), store.heartbeat_render(identifier,"wrong")]
        try:
            store.finish_render(identifier, "", "", owner_token="wrong")
        except RuntimeError as error:
            results["lost_render"] = str(error)
        store.bind_render_assets(identifier,owner,{"bound": True})
        store.finish_render(identifier,"","bad",owner_token=owner)
        results["retry"] = [store.retry_render(identifier), store.retry_render(identifier)]
        next_claim = store.claim_next_render()
        with store._connect() as connection:
            connection.execute("UPDATE render_jobs SET lease_expires=0 WHERE id=?",(identifier,))
        results["expired_heartbeat"] = store.heartbeat_render(identifier,next_claim["owner_token"])
        results["recovered"] = store.recover_interrupted_renders()
        current = store.claim_next_render()
        store.release_render(identifier,current["owner_token"])
        store.scrub_private_metadata()
        results["queue"] = store.render_jobs()
        for row in results["queue"]:
            row["payload"] = json.loads(row["payload"])
        results["counts"] = store.render_counts()
        results["pending"] = store.pending_render_count()
        submission, created = store.begin_submission("request", {"caption":"Nguồn"})
        identifier, owner = submission["id"], submission["owner_token"]
        results["submission_created"] = created
        results["submission_again"] = store.begin_submission("request",{})[1]
        try:
            store.update_submission(identifier,"not_sent",{})
        except RuntimeError as error:
            results["live_submission"] = str(error)
        results["submission_heartbeat"] = store.heartbeat_submission(identifier,owner)
        store.update_submission(identifier,"unknown",{"media":{"id":"m"}},"timeout",owner_token=owner)
        results["reopened_again"] = Store(store.path).begin_submission("request",{})[1]
        store.update_submission(identifier,"not_sent",{})
        resent, results["resent"] = store.begin_submission("request",{})
        store.update_submission(identifier,"accepted",{"provider_ids":["p"]},owner_token=resent["owner_token"])
        results["receipts"] = store.submissions(status="accepted",submission_id=identifier[:8])
        for row in results["receipts"]:
            row["id"] = "SUBMISSION"
            row["request_json"] = json.loads(row["request_json"])
            row["receipt_json"] = json.loads(row["receipt_json"])
        results["literal_search"] = store.submissions(submission_id="%")

        def normalize(value):
            if isinstance(value, list) or isinstance(value, tuple):
                return [normalize(item) for item in value]
            if isinstance(value, dict):
                return {key: ("TIME" if key in ("created_at","updated_at") else
                              "OWNER" if key == "owner_token" and field else
                              "LIVE" if key == "lease_expires" and field else normalize(field))
                        for key, field in value.items()}
            return value
        return normalize(results)


if __name__ == "__main__":
    import sys
    output = {str(seed): scenario(seed) for seed in range(10)}
    target = Path(sys.argv[1])
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_text(json.dumps(output, ensure_ascii=False, indent=2),encoding="utf-8")
