from threading import Lock

from shared.utils.plugins import WAN2GPPlugin

from .checkpoints import download


_download_lock = Lock()


class StudioModelDownloads(WAN2GPPlugin):
    def setup_ui(self):
        self.register_deepy_toolbox(
            "Check and download registered WanGP model checkpoints without generation."
        )
        self.register_deepy_action(self.inventory, uses_gpu=False)
        self.register_deepy_action(self.download_model, uses_gpu=False, scripts=False)

    def inventory(self, ctx):
        """Return checkpoint availability for every registered WanGP model."""
        return {"statuses": {
            item["model_type"]: item["available"]
            for item in ctx.session.list_model_availability()
        }}

    def download_model(self, ctx, model_type: str):
        """Install the checkpoint files for one exact WanGP model ID."""
        if not _download_lock.acquire(blocking=False):
            raise ValueError("A Studio model download is already running.")
        try:
            before = ctx.session.get_model_availability(model_type)
            if not before["available"]:
                if ctx.cancelled():
                    raise ValueError("Model download cancelled.")
                ctx.progress(text=f"Downloading weights for {model_type}", force=True)
                download(ctx.session._ensure_runtime().module, model_type)
            available = ctx.session.get_model_availability(model_type)["available"]
            if not available:
                raise ValueError(f"WanGP still reports missing weights for {model_type}.")
            return {"model_type": model_type, "available": True, "already_local": before["available"]}
        finally:
            _download_lock.release()
