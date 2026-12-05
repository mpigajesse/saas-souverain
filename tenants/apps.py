from django.apps import AppConfig


class TenantsConfig(AppConfig):
    name = 'tenants'

    def ready(self):
        from config import verifications  # noqa: F401 — enregistre les vérifications
