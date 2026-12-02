use std::io::{BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use chrono::Utc;
use ss_crypto::Dek;
use uuid::Uuid;

use crate::{JournalEntry, JournalError};

/// Taille maximale d'une trame chiffrée. Une entrée réelle pèse quelques
/// centaines d'octets ; au-delà, l'en-tête est corrompu ou hostile, et la
/// trame est refusée avant toute allocation (C-05).
pub const TAILLE_MAX_TRAME: u32 = 16 * 1024 * 1024;

/// Journal append-only chiffré.
///
/// Format fichier : chaque entrée = `u32 len (little-endian) ‖ blob chiffré`
/// Le blob est la sérialisation CBOR de `JournalEntry`, chiffrée avec `dek.encrypt()`.
pub struct Journal {
    path: PathBuf,
    dek: Dek,
    next_index: u64,
    /// Époque de la dernière entrée : une entrée plus ancienne est refusée (C-06).
    derniere_epoque: Option<u64>,
}

/// Résultat du parcours des en-têtes d'un fichier de journal.
struct Parcours {
    trames: u64,
    /// Position de la dernière trame complète (en-tête compris).
    derniere: Option<u64>,
}

impl Journal {
    /// Ouvre (ou crée) un fichier de journal.
    ///
    /// Parcourt les en-têtes pour compter les trames, puis déchiffre la
    /// dernière pour connaître son époque. Une fin tronquée (arrêt brutal) est
    /// signalée par `TrameTronquee` : à réparer explicitement par
    /// `Journal::reparer`, jamais ignorée en silence.
    pub fn open(path: impl Into<PathBuf>, dek: Dek) -> Result<Self, JournalError> {
        let path: PathBuf = path.into();
        let mut journal = Self { path, dek, next_index: 0, derniere_epoque: None };
        if journal.path.exists() {
            let parcours = Self::parcourir(&journal.path)?;
            journal.next_index = parcours.trames;
            if let Some(position) = parcours.derniere {
                let entree = journal.lire_trame(position, parcours.trames - 1)?;
                journal.derniere_epoque = Some(entree.epoch);
            }
        }
        Ok(journal)
    }

    /// Coupe une fin de journal tronquée à la dernière trame complète.
    /// Renvoie le nombre d'octets retirés, ou `None` si le journal est sain.
    /// Une longueur hostile n'est pas réparée : c'est une corruption.
    pub fn reparer(path: impl AsRef<Path>) -> Result<Option<u64>, JournalError> {
        let path = path.as_ref();
        if !path.exists() {
            return Ok(None);
        }
        match Self::parcourir(path) {
            Ok(_) => Ok(None),
            Err(JournalError::TrameTronquee { octets_valides, .. }) => {
                let taille = std::fs::metadata(path)?.len();
                let fichier = std::fs::OpenOptions::new().write(true).open(path)?;
                fichier.set_len(octets_valides)?;
                fichier.sync_all()?;
                Ok(Some(taille - octets_valides))
            }
            Err(e) => Err(e),
        }
    }

    /// Ajoute une entrée. Retourne son index séquentiel.
    pub fn append(
        &mut self,
        epoch: u64,
        node_id: Uuid,
        op_type: &str,
        payload: Vec<u8>,
    ) -> Result<u64, JournalError> {
        if let Some(derniere) = self.derniere_epoque {
            if epoch < derniere {
                return Err(JournalError::EpochRegression { derniere, recue: epoch });
            }
        }
        let index = self.next_index;

        let entry = JournalEntry {
            index,
            epoch,
            node_id,
            written_at: Utc::now(),
            op_type: op_type.to_owned(),
            payload,
        };

        // Sérialiser en CBOR
        let mut cbor_buf = Vec::new();
        ciborium::ser::into_writer(&entry, &mut cbor_buf).map_err(|_| JournalError::Cbor)?;

        // Chiffrer avec la DEK
        let blob = self.dek.encrypt(&cbor_buf)?;

        // Écrire : u32 len (LE) ‖ blob
        let file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)?;
        let mut writer = BufWriter::new(file);

        let len = blob.len() as u32;
        writer.write_all(&len.to_le_bytes())?;
        writer.write_all(&blob)?;
        writer.flush()?;

        self.next_index += 1;
        self.derniere_epoque = Some(epoch);
        Ok(index)
    }

    /// Lit et déchiffre la trame qui commence à `position`.
    fn lire_trame(&self, position: u64, index: u64) -> Result<JournalEntry, JournalError> {
        let mut reader = BufReader::new(std::fs::File::open(&self.path)?);
        reader.seek(SeekFrom::Start(position))?;
        let mut len_buf = [0u8; 4];
        reader.read_exact(&mut len_buf).map_err(|_| JournalError::Corrupted { index })?;
        let len = u32::from_le_bytes(len_buf);
        if len > TAILLE_MAX_TRAME {
            return Err(JournalError::Corrupted { index });
        }
        let mut blob = vec![0u8; len as usize];
        reader.read_exact(&mut blob).map_err(|_| JournalError::Corrupted { index })?;
        let clair = self.dek.decrypt(&blob)?;
        ciborium::de::from_reader(clair.as_slice()).map_err(|_| JournalError::Corrupted { index })
    }

    /// Lit toutes les entrées dans l'ordre chronologique.
    pub fn read_all(&self) -> Result<Vec<JournalEntry>, JournalError> {
        self.read_range(0, usize::MAX)
    }

    /// Lit une plage d'entrées à partir de `start_index` avec une limite optionnelle.
    pub fn read_range(&self, start_index: u64, limit: usize) -> Result<Vec<JournalEntry>, JournalError> {
        if !self.path.exists() || limit == 0 {
            return Ok(Vec::new());
        }

        let file = std::fs::File::open(&self.path)?;
        let mut reader = BufReader::new(file);
        let mut entries = Vec::new();
        let mut frame_index: u64 = 0;

        loop {
            if entries.len() >= limit {
                break;
            }

            let mut len_buf = [0u8; 4];
            match reader.read_exact(&mut len_buf) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
                Err(e) => return Err(JournalError::Io(e)),
            }

            let len32 = u32::from_le_bytes(len_buf);
            if len32 > TAILLE_MAX_TRAME {
                return Err(JournalError::Corrupted { index: frame_index });
            }
            let len = len32 as usize;

            if frame_index < start_index {
                reader.seek(SeekFrom::Current(len as i64))?;
                frame_index += 1;
                continue;
            }

            let mut blob = vec![0u8; len];
            // Le fichier a été validé à l'ouverture : une trame incomplète ici
            // est une corruption, pas une fin à ignorer (C-05).
            reader
                .read_exact(&mut blob)
                .map_err(|_| JournalError::Corrupted { index: frame_index })?;

            let plaintext = self.dek.decrypt(&blob)?;

            let entry: JournalEntry = ciborium::de::from_reader(plaintext.as_slice())
                .map_err(|_| JournalError::Corrupted { index: frame_index })?;

            entries.push(entry);
            frame_index += 1;
        }

        Ok(entries)
    }

    /// Nombre d'entrées actuellement enregistrées dans le journal.
    pub fn len(&self) -> u64 {
        self.next_index
    }

    pub fn is_empty(&self) -> bool {
        self.next_index == 0
    }

    /// Parcourt les en-têtes de longueur (4 octets) sans déchiffrer.
    /// Longueur au-delà de `TAILLE_MAX_TRAME` : `Corrupted`. En-tête ou trame
    /// qui dépasse la fin du fichier : `TrameTronquee`, avec la taille de la
    /// partie saine (C-05).
    fn parcourir(path: &Path) -> Result<Parcours, JournalError> {
        let file = std::fs::File::open(path)?;
        let file_len = file.metadata()?.len();
        let mut reader = BufReader::new(file);
        let mut trames: u64 = 0;
        let mut pos: u64 = 0;
        let mut derniere = None;

        while pos < file_len {
            if file_len - pos < 4 {
                return Err(JournalError::TrameTronquee { index: trames, octets_valides: pos });
            }
            let mut len_buf = [0u8; 4];
            reader.read_exact(&mut len_buf)?;
            let len = u32::from_le_bytes(len_buf);
            if len > TAILLE_MAX_TRAME {
                return Err(JournalError::Corrupted { index: trames });
            }
            if pos + 4 + u64::from(len) > file_len {
                return Err(JournalError::TrameTronquee { index: trames, octets_valides: pos });
            }
            reader.seek(SeekFrom::Current(i64::from(len)))?;
            derniere = Some(pos);
            pos += 4 + u64::from(len);
            trames += 1;
        }

        Ok(Parcours { trames, derniere })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ss_crypto::Dek;
    use tempfile::NamedTempFile;
    use uuid::Uuid;

    fn tmp_journal() -> (Journal, NamedTempFile) {
        let f = NamedTempFile::new().unwrap();
        let dek = Dek::generate();
        let j = Journal::open(f.path(), dek).unwrap();
        (j, f)
    }

    #[test]
    fn append_and_read() {
        let (mut j, _f) = tmp_journal();
        let id = Uuid::new_v4();
        let idx = j.append(1, id, "test.op", b"payload".to_vec()).unwrap();
        assert_eq!(idx, 0);
        let entries = j.read_all().unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].op_type, "test.op");
        assert_eq!(entries[0].payload, b"payload");
    }

    #[test]
    fn indices_monotone() {
        let (mut j, _f) = tmp_journal();
        let id = Uuid::new_v4();
        for i in 0..5 {
            let idx = j.append(1, id, "op", vec![i]).unwrap();
            assert_eq!(idx, i as u64);
        }
        assert_eq!(j.len(), 5);
    }

    #[test]
    fn read_range_pagination() {
        let (mut j, _f) = tmp_journal();
        let id = Uuid::new_v4();
        for i in 0..10 {
            j.append(1, id, "op", vec![i as u8]).unwrap();
        }
        let page = j.read_range(3, 4).unwrap();
        assert_eq!(page.len(), 4);
        assert_eq!(page[0].index, 3);
        assert_eq!(page[3].index, 6);
    }

    #[test]
    fn reopen_restores_state() {
        let f = NamedTempFile::new().unwrap();
        let dek = Dek::generate();
        {
            let mut j = Journal::open(f.path(), dek.clone()).unwrap();
            j.append(1, Uuid::new_v4(), "op.a", b"data-a".to_vec()).unwrap();
            j.append(1, Uuid::new_v4(), "op.b", b"data-b".to_vec()).unwrap();
        }
        let mut j2 = Journal::open(f.path(), dek).unwrap();
        let entries = j2.read_all().unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[1].op_type, "op.b");
        // La numérotation reprend après la dernière entrée.
        assert_eq!(j2.append(1, Uuid::new_v4(), "op.c", b"data-c".to_vec()).unwrap(), 2);
    }

    #[test]
    fn wrong_dek_fails() {
        let f = NamedTempFile::new().unwrap();
        let dek1 = Dek::generate();
        let dek2 = Dek::generate();
        {
            let mut j = Journal::open(f.path(), dek1).unwrap();
            j.append(1, Uuid::new_v4(), "op", b"secret".to_vec()).unwrap();
        }
        // L'ouverture déchiffre la dernière trame (époque, C-06) : une mauvaise
        // DEK est refusée dès `open`, sans attendre la lecture.
        assert!(matches!(Journal::open(f.path(), dek2), Err(JournalError::Crypto(_))));
    }

    #[test]
    fn debug_hermeticity() {
        let entry = JournalEntry {
            index: 0,
            epoch: 1,
            node_id: Uuid::new_v4(),
            written_at: Utc::now(),
            op_type: "stock.update".into(),
            payload: vec![1, 2, 3, 4, 5],
        };
        let debug_str = format!("{:?}", entry);
        assert!(debug_str.contains("<5 bytes>"));
        assert!(!debug_str.contains("[1, 2, 3, 4, 5]"));
    }
}
