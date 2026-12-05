"""Desktop subtitles workflow coordination."""
from __future__ import annotations

from ..view_contracts import DesktopView

import json
from pathlib import Path

from ..assets import AssetRef, create_asset
from ..credentials import get_secret
from ..glossary import load_glossary, save_glossary, validate_glossary
from ..tts_adapters import get_tts_engine
from ..subtitles import transcribe_to_srt, translate_srt


class SubtitleController:
    def __init__(self, view: DesktopView):
        self.view = view

    def on_load_glossary(self, *_):
        view = self.view
        try:
            terms = load_glossary(view.translate_niche.currentText())
            view.translate_glossary.setPlainText(json.dumps(terms, ensure_ascii=False, indent=2))
        except Exception as exc:
            view.alert(exc)

    def on_save_glossary(self):
        view = self.view
        try:
            terms = validate_glossary(json.loads(view.translate_glossary.toPlainText()))
            view.log("Đã lưu: " + str(save_glossary(view.translate_niche.currentText(), terms)))
        except Exception as exc:
            view.alert(exc)

    def on_transcribe(self):
        view = self.view
        source = Path(view.stt_file.text())
        if not source.is_file():
            return view.alert("Hãy chọn video nguồn có thật.")
        target = source.with_suffix(".zh.srt")
        model = view.stt_model.currentText()
        def done(path: Path):
            view.log(f"SRT: {path}")
            view.translate_src.setText(str(path))
            view.translate_dest.setText(str(path.with_suffix(".vi.srt")))
        view.job("Nhận dạng tiếng Trung", lambda report: transcribe_to_srt(source, target, model_name=model, progress=report),
                 done, resource="asr", clip=source)

    def on_translate(self):
        view = self.view
        source = Path(view.translate_src.text())
        target = Path(view.translate_dest.text())
        if not view.translate_dest.text().strip() or target.suffix.lower() != ".srt":
            return view.alert("Cần chọn file SRT đích.")
        model = view.translate_model.text().strip()
        confirmed = view.translate_confirm.isChecked()
        try:
            secret = get_secret("gemini")
            if not secret:
                raise ValueError("Chưa lưu Gemini API key ở tab Cài đặt.")
            if source.resolve() == target.resolve():
                raise ValueError("Phải dùng file SRT đích khác file nguồn.")
            terms = validate_glossary(json.loads(view.translate_glossary.toPlainText()))
            context = view.translate_context.toPlainText()
            review = view.translate_review.isChecked()
        except Exception as exc:
            return view.alert(exc)
        clip = view.editor_workspace.generated_file_target()
        version = view.editor_workspace.next_asset_version(clip, "subtitle")
        def done(result: AssetRef | Path):
            path = result.path if isinstance(result, AssetRef) else result
            view.log(f"Đã dịch: {path}")
            view.editor_workspace.attach_generated_file(clip, result, "subtitle")
        view.job("Dịch phụ đề Gemini", lambda report: create_asset(target,
                 lambda staged: translate_srt(source, staged, view.store,
                     api_key=secret, model_name=model, confirmed_free_tier=confirmed,
                     glossary=terms, context=context, review=review), version=version), done, clip=clip[0] if clip else None)

    def on_voice(self):
        view = self.view
        text = view.voice_text.toPlainText()
        target = Path(view.voice_dest.text())
        if not view.voice_dest.text().strip() or target.suffix.lower() != ".wav":
            return view.alert("Cần chọn file WAV đích.")
        try:
            engine = get_tts_engine(view.voice_engine.currentData(),
                                   piper_exe=Path(view.piper_exe.text()),
                                   piper_model=Path(view.piper_model.text()))
        except Exception as exc:
            return view.alert(exc)
        clip = view.editor_workspace.generated_file_target()
        version = view.editor_workspace.next_asset_version(clip, "voice")
        def done(result: AssetRef | Path):
            path = result.path if isinstance(result, AssetRef) else result
            view.log(f"WAV: {path}")
            view.editor_workspace.attach_generated_file(clip, result, "voice")
        view.job("Giọng đọc Việt", lambda report: create_asset(
            target, lambda staged: engine.synthesize(text, staged), version=version), done, clip=clip[0] if clip else None)
