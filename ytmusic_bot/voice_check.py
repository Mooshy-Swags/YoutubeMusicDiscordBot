"""Startup checks for the system/Python libraries Discord voice needs."""

import shutil


def check_voice_environment():
    """Print actionable diagnostics for missing voice dependencies.

    Returns True when everything needed for audio playback is available.
    """
    ok = True

    for tool in ("ffmpeg", "ffprobe"):
        if shutil.which(tool) is None:
            ok = False
            print(
                f"[voice] {tool} not found on PATH — audio playback needs "
                "FFmpeg installed on the host (Debian/Ubuntu: "
                "sudo apt install ffmpeg; Fedora: sudo dnf install ffmpeg; "
                "Arch: sudo pacman -S ffmpeg)"
            )

    try:
        import nacl  # noqa: F401
    except Exception as exc:
        ok = False
        print(
            f"[voice] PyNaCl could not be imported ({exc}); run ./run.sh "
            "or install it with: pip install PyNaCl"
        )

    try:
        import davey  # noqa: F401
    except Exception as exc:
        ok = False
        print(
            f"[voice] davey could not be imported ({exc}); run ./run.sh "
            "or install it with: pip install davey"
        )

    try:
        import discord.opus as opus

        encoder = opus.Encoder()
        close = getattr(encoder, "close", None)
        if callable(close):
            close()
    except Exception as exc:
        ok = False
        print(
            f"[voice] libopus could not be loaded ({exc}) — install the "
            "system Opus library (Debian/Ubuntu: sudo apt install libopus0; "
            "Fedora: sudo dnf install opus; Arch: sudo pacman -S opus)"
        )

    if ok:
        print("[voice] audio dependencies OK (ffmpeg, ffprobe, PyNaCl, davey, libopus)")
    return ok
