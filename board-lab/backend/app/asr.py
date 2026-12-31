"""Local CPU int8 faster-whisper ASR + adaptive energy VAD + semantic turn coalescing."""

from __future__ import annotations

import os
import subprocess
import tempfile
import threading
import wave
from collections import deque

import numpy as np

SAMPLE_RATE = 16000
DEFAULT_MODEL_NAME = os.environ.get("BOARD_LAB_WHISPER_MODEL", "small")


def coalesce_segments(
    segments: list[tuple[str, float, float]],
    max_sec: float = 18.0,
    pause_sec: float = 1.4,
    max_chars: int = 280,
) -> list[tuple[str, float, float]]:
    """Merge tiny 2-5s Whisper chunks into natural conversational turns before calling the LLM."""
    if not segments:
        return []
    merged: list[tuple[str, float, float]] = []
    buf_texts: list[str] = []
    buf_start = segments[0][1]
    buf_end = segments[0][2]

    def flush() -> None:
        nonlocal buf_texts, buf_start, buf_end
        if buf_texts:
            joined = " ".join(buf_texts).strip()
            if joined:
                merged.append((joined, buf_start, buf_end))
        buf_texts = []

    for text, start, end in segments:
        t = text.strip()
        if not t:
            continue
        if not buf_texts:
            buf_start = start
            buf_end = end
            buf_texts.append(t)
            continue

        cur_len = sum(len(x) for x in buf_texts) + len(buf_texts)
        gap = start - buf_end
        dur = end - buf_start
        prev_ended = buf_texts[-1].endswith((".", "?", "!", "。", "？", "！"))

        if gap >= pause_sec and cur_len >= 60:
            flush()
            buf_start = start
        elif dur >= max_sec and prev_ended:
            flush()
            buf_start = start
        elif cur_len + len(t) > max_chars and (prev_ended or cur_len >= 160):
            flush()
            buf_start = start

        buf_texts.append(t)
        buf_end = max(buf_end, end)

    flush()
    return merged


class LocalASR:
    def __init__(self, model_name: str = DEFAULT_MODEL_NAME) -> None:
        self.model_name = model_name
        self._model = None
        self._lock = threading.Lock()
        self.loading = False
        self.last_error: str | None = None

    @property
    def loaded(self) -> bool:
        return self._model is not None

    def ensure_loaded(self) -> None:
        if self._model is not None:
            return
        with self._lock:
            if self._model is not None:
                return
            self.loading = True
            self.last_error = None
            try:
                from faster_whisper import WhisperModel

                # Keep GPU VRAM strictly reserved for Ollama Qwen3.5:4b
                self._model = WhisperModel(
                    self.model_name,
                    device="cpu",
                    compute_type="int8",
                    cpu_threads=4,
                )
            except Exception as exc:
                self.last_error = str(exc)
                raise
            finally:
                self.loading = False

    def transcribe_pcm16(self, pcm_bytes: bytes, language: str = "auto") -> str:
        if not pcm_bytes:
            return ""
        self.ensure_loaded()
        audio = np.frombuffer(pcm_bytes, dtype=np.int16).astype(np.float32) / 32768.0
        if audio.size < SAMPLE_RATE * 0.35:
            return ""
        lang = None if language in ("auto", "", None) else language
        with self._lock:
            segments, _ = self._model.transcribe(  # type: ignore[union-attr]
                audio,
                language=lang,
                beam_size=1,
                vad_filter=True,
                condition_on_previous_text=False,
            )
            parts = [seg.text.strip() for seg in segments if seg.text.strip()]
        return " ".join(parts).strip()

    def transcribe_audio_file(self, src_path: str, language: str = "auto") -> list[tuple[str, float, float]]:
        """Decode arbitrary audio via ffmpeg to 16kHz mono PCM, returning coalesced conversational turns."""
        self.ensure_loaded()
        with tempfile.NamedTemporaryFile(suffix=".wav", delete=False) as tmp:
            wav_path = tmp.name
        try:
            subprocess.run(
                [
                    "ffmpeg",
                    "-y",
                    "-hide_banner",
                    "-loglevel",
                    "error",
                    "-i",
                    src_path,
                    "-ac",
                    "1",
                    "-ar",
                    str(SAMPLE_RATE),
                    "-sample_fmt",
                    "s16",
                    wav_path,
                ],
                check=True,
            )
            with wave.open(wav_path, "rb") as wf:
                pcm = wf.readframes(wf.getnframes())
            audio = np.frombuffer(pcm, dtype=np.int16).astype(np.float32) / 32768.0
            lang = None if language in ("auto", "", None) else language
            with self._lock:
                segments, _ = self._model.transcribe(  # type: ignore[union-attr]
                    audio,
                    language=lang,
                    beam_size=2,
                    vad_filter=True,
                    condition_on_previous_text=False,
                )
                raw_segs = [(s.text.strip(), s.start, s.end) for s in segments if s.text.strip()]
            return coalesce_segments(raw_segs)
        finally:
            try:
                os.remove(wav_path)
            except OSError:
                pass


class StreamEndpointDetector:
    """Adaptive RMS energy VAD with pre-roll buffer, 1.1s silence hangover, and 14s cap."""

    def __init__(
        self,
        sample_rate: int = SAMPLE_RATE,
        silence_ms: int = 1100,
        max_utterance_s: float = 14.0,
        min_speech_ms: int = 450,
    ) -> None:
        self.sample_rate = sample_rate
        self.silence_samples = int(sample_rate * silence_ms / 1000)
        self.max_samples = int(sample_rate * max_utterance_s)
        self.min_speech_samples = int(sample_rate * min_speech_ms / 1000)
        self._pre_roll: deque[bytes] = deque(maxlen=6)
        self._active = bytearray()
        self._in_speech = False
        self._silence_run = 0
        self._noise_floor = 0.008

    @property
    def in_speech(self) -> bool:
        return self._in_speech

    def feed(self, pcm_chunk: bytes) -> bytes | None:
        if not pcm_chunk:
            return None
        samples = np.frombuffer(pcm_chunk, dtype=np.int16).astype(np.float32) / 32768.0
        if samples.size == 0:
            return None
        rms = float(np.sqrt(np.mean(samples * samples)))
        threshold = max(0.014, self._noise_floor * 2.8)
        is_voiced = rms >= threshold

        if not self._in_speech:
            self._noise_floor = 0.96 * self._noise_floor + 0.04 * min(rms, 0.05)
            self._pre_roll.append(pcm_chunk)
            if is_voiced:
                self._in_speech = True
                self._silence_run = 0
                for pre in self._pre_roll:
                    self._active.extend(pre)
                self._pre_roll.clear()
            return None

        self._active.extend(pcm_chunk)
        if is_voiced:
            self._silence_run = 0
        else:
            self._silence_run += samples.size

        total_samples = len(self._active) // 2
        if self._silence_run >= self.silence_samples or total_samples >= self.max_samples:
            out = bytes(self._active)
            self._active.clear()
            self._in_speech = False
            self._silence_run = 0
            if total_samples >= self.min_speech_samples:
                return out
        return None

    def flush(self) -> bytes | None:
        if not self._active:
            return None
        total_samples = len(self._active) // 2
        out = bytes(self._active)
        self._active.clear()
        self._in_speech = False
        self._silence_run = 0
        return out if total_samples >= self.min_speech_samples else None
