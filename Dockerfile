# Django 6.0 exige Python >= 3.12 : rester sur 3.11 rend l'image inconstructible
# (pip ne trouve alors aucune distribution pour Django==6.0.6).
FROM python:3.13-slim

ENV PYTHONDONTWRITEBYTECODE=1
ENV PYTHONUNBUFFERED=1

WORKDIR /app

# Installation des dépendances système nécessaires
RUN apt-get update && apt-get install -y --no-install-recommends \
    build-essential \
    libpq-dev \
    && rm -rf /var/lib/apt/lists/*

COPY requirements.txt .
RUN pip install --no-cache-dir -r requirements.txt

COPY . .

# Fichiers statiques de /admin/, servis par WhiteNoise (S5).
RUN SECRET_KEY=collectstatic DB_NAME=x DB_USER=x DB_PASSWORD=x \
    python manage.py collectstatic --noinput

EXPOSE 8000

# Serveur de production (S5) : `runserver` est un serveur de développement,
# mono-processus et non durci. gthread : un téléchargement d'archive d'image
# (plusieurs minutes) occupe un fil, pas le worker entier.
CMD ["gunicorn", "config.wsgi:application", "--bind", "0.0.0.0:8000", \
     "--workers", "3", "--worker-class", "gthread", "--threads", "4", \
     "--timeout", "120", "--access-logfile", "-"]
